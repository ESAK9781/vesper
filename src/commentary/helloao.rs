//! Public-domain commentaries from the HelloAO Free Use Bible API.
//!
//! - `https://bible.helloao.org/api/available_commentaries.json`
//! - `https://bible.helloao.org/api/c/{commentary}/{BOOK}/{chapter}.json`
//!
//! Responses are cached on disk under `cache/commentary/helloao/`.

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    ChapterCommentary, CommentaryCache, CommentaryProvider, CommentarySection, MAX_VERSE,
    collapse_whitespace, http_get_string, normalize_book_id, split_paragraphs,
};

pub const HELLOAO_API_BASE: &str = "https://bible.helloao.org/api";
const AVAILABLE_CACHE_KEY: &str = "helloao/available_commentaries.json";

/// A commentary the app knows about out of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinCommentary {
    pub id: &'static str,
    pub short_name: &'static str,
    pub full_name: &'static str,
    /// Commentaries that comment on passages (e.g. "1-5") but key each note by
    /// its first verse only. Their ranges are inferred from the next note.
    pub sectioned: bool,
}

/// Built-in defaults (all public domain).
pub const BUILTIN_COMMENTARIES: &[BuiltinCommentary] = &[
    BuiltinCommentary {
        id: "matthew-henry",
        short_name: "Matthew Henry",
        full_name: "Matthew Henry's Commentary on the Whole Bible",
        sectioned: true,
    },
    BuiltinCommentary {
        id: "adam-clarke",
        short_name: "Adam Clarke",
        full_name: "Adam Clarke's Commentary on the Bible",
        sectioned: false,
    },
    BuiltinCommentary {
        id: "jamieson-fausset-brown",
        short_name: "Jamieson-Fausset-Brown",
        full_name: "Jamieson-Fausset-Brown Bible Commentary",
        sectioned: false,
    },
    BuiltinCommentary {
        id: "john-gill",
        short_name: "John Gill",
        full_name: "John Gill's Exposition of the Bible",
        sectioned: false,
    },
    BuiltinCommentary {
        id: "john-calvin",
        short_name: "John Calvin",
        full_name: "John Calvin's Commentaries",
        sectioned: false,
    },
    BuiltinCommentary {
        id: "catena",
        short_name: "Catena Aurea (Aquinas)",
        full_name: "Thomas Aquinas \u{2014} Catena Aurea",
        sectioned: false,
    },
];

pub fn builtin_commentary(id: &str) -> Option<&'static BuiltinCommentary> {
    BUILTIN_COMMENTARIES.iter().find(|b| b.id == id)
}

/// Entry from `available_commentaries.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloAoCommentaryInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub english_name: Option<String>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub license_url: Option<String>,
    #[serde(default)]
    pub number_of_books: Option<u32>,
    #[serde(default)]
    pub total_number_of_chapters: Option<u32>,
}

impl HelloAoCommentaryInfo {
    pub fn display_name(&self) -> &str {
        self.english_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or(&self.name)
    }
}

#[derive(Deserialize)]
struct AvailableCommentaries {
    #[serde(default)]
    commentaries: Vec<HelloAoCommentaryInfo>,
}

pub fn available_commentaries_url() -> String {
    format!("{HELLOAO_API_BASE}/available_commentaries.json")
}

pub fn chapter_url(commentary_id: &str, book_id: &str, chapter: u16) -> String {
    format!(
        "{HELLOAO_API_BASE}/c/{commentary_id}/{}/{chapter}.json",
        normalize_book_id(book_id)
    )
}

pub fn parse_available_commentaries(raw: &str) -> Result<Vec<HelloAoCommentaryInfo>> {
    let parsed: AvailableCommentaries =
        serde_json::from_str(raw).context("parsing available_commentaries.json")?;
    Ok(parsed.commentaries)
}

/// Fetches (or reads from cache) the list of HelloAO commentaries.
pub fn fetch_available_commentaries(
    agent: &crate::platform::http::Agent,
    cache: &CommentaryCache,
) -> Result<Vec<HelloAoCommentaryInfo>> {
    if let Some(raw) = cache.get(AVAILABLE_CACHE_KEY)
        && let Ok(list) = parse_available_commentaries(&raw)
    {
        return Ok(list);
    }
    let raw = http_get_string(agent, &available_commentaries_url())?;
    let list = parse_available_commentaries(&raw)?;
    let _ = cache.put(AVAILABLE_CACHE_KEY, &raw);
    Ok(list)
}

/// Attribution line for a HelloAO-served commentary.
pub fn attribution_for(name: &str) -> String {
    format!("{name} \u{2014} Public domain. Provided by the HelloAO Free Use Bible API (bible.helloao.org).")
}

/// Extracts text from a HelloAO content value: a string, an array of strings /
/// objects, or an object with `text` / `content`.
fn collect_text(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.extend(split_paragraphs(s)),
        Value::Array(items) => items.iter().for_each(|v| collect_text(v, out)),
        Value::Object(map) => {
            if let Some(t) = map.get("text") {
                collect_text(t, out);
            } else if let Some(c) = map.get("content") {
                collect_text(c, out);
            } else if let Some(h) = map.get("heading") {
                collect_text(h, out);
            }
        }
        _ => {}
    }
}

/// Parses a HelloAO chapter commentary response.
///
/// `infer_ranges`: when true, a verse note keyed by verse `n` that is followed
/// by a note on verse `m > n + 1` is taken to cover `n..=m-1` (the last note
/// extends to `numberOfVerses` when known). Use for passage-based commentaries
/// such as Matthew Henry.
pub fn parse_chapter_json(
    raw: &str,
    source_id: &str,
    fallback_name: &str,
    infer_ranges: bool,
) -> Result<ChapterCommentary> {
    let root: Value = serde_json::from_str(raw).context("parsing HelloAO chapter JSON")?;
    let chapter_obj = root
        .get("chapter")
        .ok_or_else(|| anyhow!("HelloAO chapter JSON has no 'chapter' object"))?;

    let name = root
        .pointer("/commentary/englishName")
        .or_else(|| root.pointer("/commentary/name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fallback_name.to_string());
    let display_name = if fallback_name.is_empty() {
        name.clone()
    } else {
        fallback_name.to_string()
    };

    let book_id = root
        .pointer("/book/id")
        .and_then(Value::as_str)
        .map(normalize_book_id)
        .unwrap_or_default();
    let chapter = chapter_obj
        .get("number")
        .and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or(0);
    let number_of_verses = root
        .get("numberOfVerses")
        .and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok());

    let mut sections = Vec::new();

    if let Some(intro) = chapter_obj.get("introduction") {
        let mut paragraphs = Vec::new();
        collect_text(intro, &mut paragraphs);
        if !paragraphs.is_empty() {
            sections.push(CommentarySection {
                heading: Some("Introduction".into()),
                verse_start: None,
                verse_end: None,
                paragraphs,
            });
        }
    }

    let mut pending_heading: Option<String> = None;
    if let Some(items) = chapter_obj.get("content").and_then(Value::as_array) {
        for item in items {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            let mut paragraphs = Vec::new();
            if let Some(content) = item.get("content") {
                collect_text(content, &mut paragraphs);
            }
            match kind {
                "heading" => {
                    let text = collapse_whitespace(&paragraphs.join(" "));
                    if !text.is_empty() {
                        pending_heading = Some(text);
                    }
                }
                "verse" => {
                    let number = item
                        .get("number")
                        .and_then(Value::as_u64)
                        .and_then(|n| u16::try_from(n).ok())
                        .filter(|n| *n >= 1 && *n <= MAX_VERSE);
                    if paragraphs.is_empty() {
                        continue;
                    }
                    sections.push(CommentarySection {
                        heading: pending_heading.take(),
                        verse_start: number,
                        verse_end: number,
                        paragraphs,
                    });
                }
                _ => {
                    if paragraphs.is_empty() {
                        continue;
                    }
                    sections.push(CommentarySection {
                        heading: pending_heading.take(),
                        verse_start: None,
                        verse_end: None,
                        paragraphs,
                    });
                }
            }
        }
    }

    if infer_ranges {
        let starts: Vec<(usize, u16)> = sections
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.verse_start.map(|v| (i, v)))
            .collect();
        for (k, &(idx, start)) in starts.iter().enumerate() {
            let end = match starts.get(k + 1) {
                Some(&(_, next)) if next > start + 1 => Some(next - 1),
                Some(_) => None,
                None => number_of_verses.filter(|n| *n > start),
            };
            if let Some(end) = end {
                sections[idx].verse_end = Some(end);
            }
        }
    }

    // Label verse notes without a heading so the UI has something to show.
    for s in sections.iter_mut() {
        if s.heading.is_none() {
            s.heading = s.verse_range().map(|(a, b)| {
                if a == b {
                    format!("Verse {a}")
                } else {
                    format!("Verses {a}\u{2013}{b}")
                }
            });
        }
    }

    Ok(ChapterCommentary {
        source_id: source_id.to_string(),
        source_name: display_name.clone(),
        attribution: attribution_for(&display_name),
        source_url: None,
        book_id,
        chapter,
        sections,
    })
}

/// Provider for one HelloAO commentary.
pub struct HelloAoProvider {
    agent: crate::platform::http::Agent,
    cache: CommentaryCache,
    commentary_id: String,
    name: String,
}

impl HelloAoProvider {
    pub fn new(agent: crate::platform::http::Agent, cache: CommentaryCache, commentary_id: &str, name: &str) -> Self {
        Self {
            agent,
            cache,
            commentary_id: commentary_id.to_string(),
            name: name.to_string(),
        }
    }

    pub fn cache_key(&self, book_id: &str, chapter: u16) -> String {
        format!(
            "helloao/{}/{}/{}.json",
            self.commentary_id,
            normalize_book_id(book_id),
            chapter
        )
    }

    fn infer_ranges(&self) -> bool {
        builtin_commentary(&self.commentary_id).is_some_and(|b| b.sectioned)
    }

    pub fn parse(&self, raw: &str, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        let mut c = parse_chapter_json(raw, &self.commentary_id, &self.name, self.infer_ranges())?;
        if c.book_id.is_empty() {
            c.book_id = normalize_book_id(book_id);
        }
        if c.chapter == 0 {
            c.chapter = chapter;
        }
        c.source_url = Some(chapter_url(&self.commentary_id, book_id, chapter));
        Ok(c)
    }

    pub fn cached(&self, book_id: &str, chapter: u16) -> Option<ChapterCommentary> {
        let raw = self.cache.get(&self.cache_key(book_id, chapter))?;
        self.parse(&raw, book_id, chapter).ok()
    }
}

impl CommentaryProvider for HelloAoProvider {
    fn fetch_chapter(&self, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        if let Some(c) = self.cached(book_id, chapter) {
            return Ok(c);
        }
        let url = chapter_url(&self.commentary_id, book_id, chapter);
        let raw = http_get_string(&self.agent, &url)?;
        let parsed = self.parse(&raw, book_id, chapter)?;
        let _ = self.cache.put(&self.cache_key(book_id, chapter), &raw);
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVAILABLE: &str = r#"{"commentaries":[
        {"id":"adam-clarke","name":"Adam Clarke's Commentary and critical notes on the Bible",
         "website":"https://en.wikisource.org/","licenseUrl":"https://www.crosswire.org/",
         "englishName":"Adam Clarke's Commentary","language":"eng","textDirection":"ltr",
         "numberOfBooks":66,"totalNumberOfChapters":1189,"availableFormats":["json"]},
        {"id":"catena","name":"Catena Aurea","language":"eng"}
    ]}"#;

    const MATTHEW_HENRY_JHN1: &str = r#"{
        "commentary":{"id":"matthew-henry","name":"Matthew Henry Bible Commentary","englishName":"Matthew Henry Bible Commentary","language":"eng"},
        "book":{"id":"JHN","commentaryId":"matthew-henry","name":"John"},
        "chapter":{"number":1,
          "introduction":"The scope and design of this chapter is to confirm our faith.\n\nSecond intro paragraph.",
          "content":[
            {"type":"verse","number":1,"content":["The eternal Word.","More on the Word."]},
            {"type":"verse","number":6,"content":["John the Baptist."]},
            {"type":"heading","content":["A heading"]},
            {"type":"verse","number":15,"content":["Witness &amp; testimony."]},
            {"type":"verse","number":16,"content":[]}
          ]},
        "numberOfVerses":51
    }"#;

    #[test]
    fn urls() {
        assert_eq!(
            available_commentaries_url(),
            "https://bible.helloao.org/api/available_commentaries.json"
        );
        assert_eq!(
            chapter_url("matthew-henry", "jhn", 3),
            "https://bible.helloao.org/api/c/matthew-henry/JHN/3.json"
        );
    }

    #[test]
    fn builtins_present() {
        for id in [
            "matthew-henry",
            "adam-clarke",
            "jamieson-fausset-brown",
            "john-gill",
            "john-calvin",
            "catena",
        ] {
            assert!(builtin_commentary(id).is_some(), "{id}");
        }
        assert!(builtin_commentary("catena").unwrap().full_name.contains("Aquinas"));
        assert!(builtin_commentary("nope").is_none());
    }

    #[test]
    fn parses_available_commentaries() {
        let list = parse_available_commentaries(AVAILABLE).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "adam-clarke");
        assert_eq!(list[0].display_name(), "Adam Clarke's Commentary");
        assert_eq!(list[0].number_of_books, Some(66));
        assert_eq!(list[1].display_name(), "Catena Aurea");
        assert!(parse_available_commentaries("\"x\"").is_err());
    }

    #[test]
    fn parses_chapter_without_inference() {
        let c = parse_chapter_json(MATTHEW_HENRY_JHN1, "matthew-henry", "Matthew Henry", false).unwrap();
        assert_eq!(c.source_id, "matthew-henry");
        assert_eq!(c.source_name, "Matthew Henry");
        assert!(c.attribution.contains("Public domain"));
        assert_eq!(c.book_id, "JHN");
        assert_eq!(c.chapter, 1);
        // intro + 3 non-empty verse notes
        assert_eq!(c.sections.len(), 4);
        assert_eq!(c.sections[0].heading.as_deref(), Some("Introduction"));
        assert_eq!(c.sections[0].paragraphs.len(), 2);
        assert_eq!(c.sections[1].paragraphs, vec!["The eternal Word.", "More on the Word."]);
        assert_eq!(c.sections[1].heading.as_deref(), Some("Verse 1"));
        assert_eq!(c.sections[3].heading.as_deref(), Some("A heading"));
        assert_eq!(c.sections[3].verse_range(), Some((15, 15)));
        // verse 3 has no direct note -> falls back to the intro
        let hits = c.for_verse(3);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].heading.as_deref(), Some("Introduction"));
    }

    #[test]
    fn parses_chapter_with_range_inference() {
        let c = parse_chapter_json(MATTHEW_HENRY_JHN1, "matthew-henry", "", true).unwrap();
        assert_eq!(c.source_name, "Matthew Henry Bible Commentary");
        assert_eq!(c.sections[1].verse_range(), Some((1, 5)));
        assert_eq!(c.sections[1].heading.as_deref(), Some("Verses 1\u{2013}5"));
        assert_eq!(c.sections[2].verse_range(), Some((6, 14)));
        assert_eq!(c.sections[3].verse_range(), Some((15, 51)));
        assert_eq!(c.for_verse(3)[0].verse_range(), Some((1, 5)));
        assert_eq!(c.for_verse_range(5, 6).len(), 2);
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_chapter_json("{}", "x", "X", false).is_err());
        assert!(parse_chapter_json("nope", "x", "X", false).is_err());
    }

    #[test]
    fn provider_reads_from_cache() {
        let root = std::env::temp_dir().join(format!(
            "bible-app-helloao-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache = CommentaryCache::new(&root);
        cache
            .put("helloao/matthew-henry/JHN/1.json", MATTHEW_HENRY_JHN1)
            .unwrap();
        let p = HelloAoProvider::new(super::super::http_agent(), cache.clone(), "matthew-henry", "Matthew Henry");
        let c = p.fetch_chapter("jhn", 1).unwrap();
        assert_eq!(c.sections[1].verse_range(), Some((1, 5)), "MH ranges inferred");
        assert_eq!(
            c.source_url.as_deref(),
            Some("https://bible.helloao.org/api/c/matthew-henry/JHN/1.json")
        );

        cache.put(AVAILABLE_CACHE_KEY, AVAILABLE).unwrap();
        let list = fetch_available_commentaries(&super::super::http_agent(), &cache).unwrap();
        assert_eq!(list.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Live network checks. Run manually with `cargo test -- --ignored live_`.
#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore = "requires network access to bible.helloao.org"]
    fn live_helloao_builtins() {
        let agent = super::super::http_agent();
        let raw = http_get_string(&agent, &available_commentaries_url()).unwrap();
        let available = parse_available_commentaries(&raw).unwrap();
        for b in BUILTIN_COMMENTARIES {
            assert!(available.iter().any(|a| a.id == b.id), "{} not offered", b.id);
        }
        for id in ["matthew-henry", "john-gill", "catena"] {
            let raw = http_get_string(&agent, &chapter_url(id, "JHN", 1)).unwrap();
            let c = parse_chapter_json(&raw, id, "", builtin_commentary(id).unwrap().sectioned).unwrap();
            assert_eq!(c.book_id, "JHN");
            assert!(!c.for_verse(14).is_empty(), "{id}");
        }
    }
}
