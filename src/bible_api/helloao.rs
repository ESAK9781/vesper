//! HelloAO Free Use Bible API client (`https://bible.helloao.org/api/`) and
//! pure, network-free parsers for its JSON documents.
//!
//! The same client also serves a repo-hosted mirror (`data/corpus/`), because
//! the mirror uses the exact same path layout as the API. A base URL may be an
//! `http(s)://` URL, a `file://` URL, or a plain local directory path.

use std::path::PathBuf;
use crate::platform::{fs, http::Agent};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use super::catalog::{CatalogEntry, Extent};
use crate::models::{Book, Chapter, Testament, TranslationInfo, Verse};

/// Public HelloAO API root.
pub const HELLOAO_API_BASE_URL: &str = "https://bible.helloao.org/api";

// --------------------------------------------------------------------------
// Canon helpers
// --------------------------------------------------------------------------

/// Canonical Protestant order of the 66 books (USFM ids) followed by the
/// most common deuterocanonical books, used for sorting and testament mapping.
pub const CANON: &[(&str, &str)] = &[
    ("GEN", "Gen"),
    ("EXO", "Exod"),
    ("LEV", "Lev"),
    ("NUM", "Num"),
    ("DEU", "Deut"),
    ("JOS", "Josh"),
    ("JDG", "Judg"),
    ("RUT", "Ruth"),
    ("1SA", "1 Sam"),
    ("2SA", "2 Sam"),
    ("1KI", "1 Kgs"),
    ("2KI", "2 Kgs"),
    ("1CH", "1 Chr"),
    ("2CH", "2 Chr"),
    ("EZR", "Ezra"),
    ("NEH", "Neh"),
    ("EST", "Esth"),
    ("JOB", "Job"),
    ("PSA", "Ps"),
    ("PRO", "Prov"),
    ("ECC", "Eccl"),
    ("SNG", "Song"),
    ("ISA", "Isa"),
    ("JER", "Jer"),
    ("LAM", "Lam"),
    ("EZK", "Ezek"),
    ("DAN", "Dan"),
    ("HOS", "Hos"),
    ("JOL", "Joel"),
    ("AMO", "Amos"),
    ("OBA", "Obad"),
    ("JON", "Jonah"),
    ("MIC", "Mic"),
    ("NAM", "Nah"),
    ("HAB", "Hab"),
    ("ZEP", "Zeph"),
    ("HAG", "Hag"),
    ("ZEC", "Zech"),
    ("MAL", "Mal"),
    // Deuterocanon / Apocrypha (Old Testament section in Catholic canons).
    ("TOB", "Tob"),
    ("JDT", "Jdt"),
    ("ESG", "Add Esth"),
    ("WIS", "Wis"),
    ("SIR", "Sir"),
    ("BAR", "Bar"),
    ("1MA", "1 Macc"),
    ("2MA", "2 Macc"),
    // New Testament.
    ("MAT", "Matt"),
    ("MRK", "Mark"),
    ("LUK", "Luke"),
    ("JHN", "John"),
    ("ACT", "Acts"),
    ("ROM", "Rom"),
    ("1CO", "1 Cor"),
    ("2CO", "2 Cor"),
    ("GAL", "Gal"),
    ("EPH", "Eph"),
    ("PHP", "Phil"),
    ("COL", "Col"),
    ("1TH", "1 Thess"),
    ("2TH", "2 Thess"),
    ("1TI", "1 Tim"),
    ("2TI", "2 Tim"),
    ("TIT", "Titus"),
    ("PHM", "Phlm"),
    ("HEB", "Heb"),
    ("JAS", "Jas"),
    ("1PE", "1 Pet"),
    ("2PE", "2 Pet"),
    ("1JN", "1 John"),
    ("2JN", "2 John"),
    ("3JN", "3 John"),
    ("JUD", "Jude"),
    ("REV", "Rev"),
];

const NEW_TESTAMENT: &[&str] = &[
    "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH", "PHP", "COL", "1TH",
    "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN", "JUD",
    "REV",
];

const DEUTEROCANON: &[(&str, &str)] = &[
    ("TOB", "Tob"),
    ("JDT", "Jdt"),
    ("ESG", "Esth Gr"),
    ("WIS", "Wis"),
    ("SIR", "Sir"),
    ("BAR", "Bar"),
    ("LJE", "Ep Jer"),
    ("S3Y", "Pr Azar"),
    ("SUS", "Sus"),
    ("BEL", "Bel"),
    ("1MA", "1 Macc"),
    ("2MA", "2 Macc"),
    ("1ES", "1 Esd"),
    ("2ES", "2 Esd"),
    ("MAN", "Pr Man"),
    ("PS2", "Ps 151"),
    ("3MA", "3 Macc"),
    ("4MA", "4 Macc"),
    ("DAG", "Dan Gr"),
];

/// Normalizes a book id to canonical upper-case USFM form (`"jhn"` -> `"JHN"`).
pub fn normalize_book_id(book_id: &str) -> String {
    book_id.trim().to_ascii_uppercase()
}

/// Maps a USFM book id to its testament (Old, Deuterocanon, or New).
pub fn testament_for_book(book_id: &str) -> Testament {
    let id = normalize_book_id(book_id);
    if NEW_TESTAMENT.contains(&id.as_str()) {
        Testament::New
    } else if DEUTEROCANON.iter().any(|(code, _)| *code == id) {
        Testament::Deuterocanon
    } else {
        Testament::Old
    }
}

/// Position of a book in canonical order (Deuterocanon sorts after OT/NT or in order).
pub fn canonical_book_order(book_id: &str) -> usize {
    let id = normalize_book_id(book_id);
    if let Some(pos) = CANON.iter().position(|(b, _)| *b == id) {
        pos
    } else if let Some(pos) = DEUTEROCANON.iter().position(|(b, _)| *b == id) {
        CANON.len() + pos
    } else {
        CANON.len() + DEUTEROCANON.len()
    }
}

/// Standard English abbreviation for a USFM id, falling back to the id itself.
pub fn default_abbrev(book_id: &str) -> String {
    let id = normalize_book_id(book_id);
    CANON
        .iter()
        .chain(DEUTEROCANON.iter())
        .find(|(b, _)| *b == id)
        .map(|(_, a)| (*a).to_string())
        .unwrap_or(id)
}

/// Converts ALL-CAPS book names (as used by some translations, e.g.
/// `"GENESIS"` in the Clementine Vulgate) into title case; leaves mixed-case
/// names untouched.
pub fn tidy_book_name(name: &str) -> String {
    let letters: Vec<char> = name.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() || !letters.iter().all(|c| c.is_uppercase()) {
        return name.trim().to_string();
    }
    name.split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
        .trim()
        .to_string()
}

// --------------------------------------------------------------------------
// Parsers (pure, no I/O)
// --------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTranslation {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    english_name: String,
    #[serde(default)]
    short_name: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    language_name: Option<String>,
    #[serde(default)]
    language_english_name: Option<String>,
    #[serde(default)]
    number_of_books: u32,
    #[serde(default)]
    total_number_of_verses: u32,
    #[serde(default)]
    number_of_apocryphal_books: u32,
}

impl From<RawTranslation> for CatalogEntry {
    fn from(raw: RawTranslation) -> Self {
        let extent = Extent::of(raw.number_of_books, raw.total_number_of_verses);
        let deuterocanon = raw.number_of_apocryphal_books;
        let english = raw.language_english_name.clone().filter(|s| !s.trim().is_empty());
        let info = TranslationInfo::from(raw);
        CatalogEntry {
            language: english.unwrap_or_else(|| info.language_name.clone()),
            info,
            extent,
            deuterocanon,
        }
    }
}

impl From<RawTranslation> for TranslationInfo {
    fn from(raw: RawTranslation) -> Self {
        let name = if !raw.english_name.trim().is_empty() {
            raw.english_name
        } else if !raw.name.trim().is_empty() {
            raw.name
        } else {
            raw.id.clone()
        };
        let code = if raw.short_name.trim().is_empty() {
            raw.id.clone()
        } else {
            raw.short_name
        };
        let language_name = raw
            .language_name
            .filter(|s| !s.trim().is_empty())
            .or(raw.language_english_name.filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| crate::models::LanguageCode(raw.language.clone()).display_name());
        TranslationInfo {
            id: raw.id,
            code,
            name,
            language: raw.language,
            language_name,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawTranslationList {
    translations: Vec<RawTranslation>,
}

/// Parses `available_translations.json`.
pub fn parse_catalog(json: &str) -> Result<Vec<CatalogEntry>> {
    let list: RawTranslationList =
        serde_json::from_str(json).context("invalid available_translations.json")?;
    Ok(list.translations.into_iter().map(Into::into).collect())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBook {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    common_name: String,
    #[serde(default)]
    number_of_chapters: u16,
}

impl From<RawBook> for Book {
    fn from(raw: RawBook) -> Self {
        let id = normalize_book_id(&raw.id);
        let display = if !raw.common_name.trim().is_empty() {
            raw.common_name
        } else if !raw.name.trim().is_empty() {
            raw.name
        } else {
            id.clone()
        };
        Book {
            testament: testament_for_book(&id),
            abbrev: default_abbrev(&id),
            name: tidy_book_name(&display),
            chapter_count: raw.number_of_chapters,
            id,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawBookList {
    books: Vec<RawBook>,
}

/// Parses `{translation}/books.json`.
pub fn parse_books(json: &str) -> Result<Vec<Book>> {
    let list: RawBookList = serde_json::from_str(json).context("invalid books.json")?;
    Ok(list.books.into_iter().map(Into::into).collect())
}

/// Extracts the `translation` metadata object embedded in `books.json` and
/// chapter documents.
pub fn parse_embedded_translation(json: &str) -> Option<TranslationInfo> {
    #[derive(Deserialize)]
    struct Doc {
        translation: RawTranslation,
    }
    serde_json::from_str::<Doc>(json)
        .ok()
        .map(|d| d.translation.into())
}

/// A footnote attached to a chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footnote {
    pub note_id: u32,
    pub verse: Option<u16>,
    pub caller: Option<String>,
    pub text: String,
}

/// A section heading and the verse it precedes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// The verse this heading appears before (`None` if at end of chapter).
    pub before_verse: Option<u16>,
    pub text: String,
}

/// A chapter plus the study apparatus HelloAO provides alongside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChapter {
    pub chapter: Chapter,
    pub headings: Vec<Heading>,
    pub footnotes: Vec<Footnote>,
}

/// Parses `{translation}/{book}/{chapter}.json` into a clean [`Chapter`].
pub fn parse_chapter(json: &str) -> Result<Chapter> {
    parse_chapter_detailed(json).map(|p| p.chapter)
}

/// A whole translation in one document (`{translation}/complete.json`), kept
/// as raw JSON and parsed chapter by chapter when needed.
pub struct CompleteText {
    translation_id: String,
    /// In canonical order: book id, book name, and the chapters by number.
    books: Vec<(String, String, Vec<(u16, Box<RawValue>)>)>,
}

impl CompleteText {
    pub fn parse(translation_id: &str, json: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct Doc {
            books: Vec<DocBook>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct DocBook {
            id: String,
            common_name: Option<String>,
            name: Option<String>,
            chapters: Vec<DocChapter>,
        }
        #[derive(Deserialize)]
        struct DocChapter {
            chapter: Box<RawValue>,
        }
        #[derive(Deserialize)]
        struct Number {
            number: u16,
        }

        let doc: Doc = serde_json::from_str(json).context("invalid complete translation")?;
        let books = doc
            .books
            .into_iter()
            .map(|b| {
                let name = b
                    .common_name
                    .filter(|n| !n.trim().is_empty())
                    .or(b.name)
                    .map(|n| tidy_book_name(&n))
                    .unwrap_or_else(|| b.id.clone());
                let chapters = b
                    .chapters
                    .into_iter()
                    .filter_map(|c| {
                        let number = serde_json::from_str::<Number>(c.chapter.get()).ok()?.number;
                        Some((number, c.chapter))
                    })
                    .collect();
                (normalize_book_id(&b.id), name, chapters)
            })
            .collect();
        Ok(Self {
            translation_id: translation_id.to_string(),
            books,
        })
    }

    pub fn chapter(&self, book_id: &str, number: u16) -> Option<Chapter> {
        let (id, name, chapters) = self.books.iter().find(|b| b.0 == book_id)?;
        let raw = &chapters.iter().find(|c| c.0 == number)?.1;
        self.parse_raw(id, name, raw)
    }

    pub fn chapters(&self) -> impl Iterator<Item = Chapter> + '_ {
        self.books.iter().flat_map(move |(id, name, chapters)| {
            chapters
                .iter()
                .filter_map(move |(_, raw)| self.parse_raw(id, name, raw))
        })
    }

    fn parse_raw(&self, book_id: &str, book_name: &str, raw: &RawValue) -> Option<Chapter> {
        let value: Value = serde_json::from_str(raw.get()).ok()?;
        parse_chapter_value(&self.translation_id, book_id, book_name, &value)
            .ok()
            .map(|p| p.chapter)
    }
}

/// Parses a chapter document, keeping headings and footnotes.
pub fn parse_chapter_detailed(json: &str) -> Result<ParsedChapter> {
    let root: Value = serde_json::from_str(json).context("invalid chapter json")?;
    let book = root.get("book");
    let chapter_obj = root
        .get("chapter")
        .ok_or_else(|| anyhow!("chapter json missing `chapter`"))?;

    let book_id = book
        .and_then(|b| b.get("id"))
        .and_then(Value::as_str)
        .map(normalize_book_id)
        .unwrap_or_default();
    let book_name = book
        .and_then(|b| {
            b.get("commonName")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| b.get("name").and_then(Value::as_str))
        })
        .map(tidy_book_name)
        .unwrap_or_else(|| book_id.clone());
    let translation_id = root
        .pointer("/translation/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    parse_chapter_value(translation_id, &book_id, &book_name, chapter_obj)
}

fn parse_chapter_value(
    translation_id: &str,
    book_id: &str,
    book_name: &str,
    chapter_obj: &Value,
) -> Result<ParsedChapter> {
    let number = chapter_obj
        .get("number")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("chapter json missing `chapter.number`"))? as u16;

    let mut verses: Vec<Verse> = Vec::new();
    let mut headings: Vec<Heading> = Vec::new();
    let mut pending_headings: Vec<String> = Vec::new();
    let mut subtitle: Option<String> = None;
    let mut starts_paragraph = true;

    let content = chapter_obj
        .get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for item in content {
        match item.get("type").and_then(Value::as_str) {
            Some("verse") => {
                let Some(n) = item.get("number").and_then(Value::as_u64) else {
                    continue;
                };
                let n = n as u16;
                for h in pending_headings.drain(..) {
                    headings.push(Heading {
                        before_verse: Some(n),
                        text: h,
                    });
                }
                let parts = item
                    .get("content")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let mut inline_headings = Vec::new();
                let mut verse = parse_verse(translation_id, n, parts, &mut inline_headings);
                headings.extend(inline_headings.into_iter().map(|t| Heading {
                    before_verse: Some(n),
                    text: t,
                }));
                if verse.text.is_empty() {
                    continue;
                }
                verse.paragraph = std::mem::take(&mut starts_paragraph);
                // Some sources split a verse across segments; merge them.
                if let Some(last) = verses.last_mut().filter(|v| v.number == n) {
                    last.text.push(' ');
                    let base = last.text.len();
                    last.text.push_str(&verse.text);
                    last.lines
                        .extend(verse.lines.into_iter().map(|(at, level)| (at + base, level)));
                    last.red
                        .extend(verse.red.into_iter().map(|(s, e)| (s + base, e + base)));
                } else {
                    verses.push(verse);
                }
            }
            Some("line_break") => starts_paragraph = true,
            Some("hebrew_subtitle") if verses.is_empty() => {
                let text = collect_plain_text(item.get("content"));
                if !text.is_empty() {
                    subtitle = Some(text.trim_start_matches('¶').trim().to_string());
                }
            }
            Some("heading") | Some("hebrew_subtitle") => {
                let text = collect_plain_text(item.get("content"));
                if !text.is_empty() {
                    pending_headings.push(text);
                    starts_paragraph = true;
                }
            }
            _ => {} // unknown node types carry no verse text
        }
    }
    headings.extend(pending_headings.into_iter().map(|t| Heading {
        before_verse: None,
        text: t,
    }));

    let footnotes = chapter_obj
        .get("footnotes")
        .and_then(Value::as_array)
        .map(|notes| {
            notes
                .iter()
                .filter_map(|n| {
                    Some(Footnote {
                        note_id: n.get("noteId")?.as_u64()? as u32,
                        verse: n
                            .get("reference")
                            .and_then(|r| r.get("verse"))
                            .and_then(Value::as_u64)
                            .map(|v| v as u16),
                        caller: n.get("caller").and_then(Value::as_str).map(str::to_string),
                        text: n.get("text").and_then(Value::as_str)?.trim().to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut chapter = Chapter {
        book_id: book_id.to_string(),
        book_name: book_name.to_string(),
        number,
        subtitle,
        verses,
    };
    super::red_letters::mark(&mut chapter);
    Ok(ParsedChapter {
        chapter,
        headings,
        footnotes,
    })
}

/// Flattens HelloAO verse content into clean reading text, remembering where
/// lines of poetry and the words of Jesus fall in it.
///
/// Handles plain strings, `{ "text": .. }` objects (with `poem` and
/// `wordsOfJesus` flags), `{ "noteId": .. }` footnote markers (dropped) and
/// `{ "heading": .. }` inline headings (collected separately).
fn parse_verse(
    translation_id: &str,
    number: u16,
    parts: &[Value],
    headings: &mut Vec<String>,
) -> Verse {
    let mut verse = Verse {
        number,
        ..Verse::default()
    };
    for part in parts {
        let (raw, poem, red) = match part {
            Value::String(s) => (s.as_str(), None, false),
            Value::Object(obj) => match obj.get("text").and_then(Value::as_str) {
                Some(text) => (
                    text,
                    obj.get("poem").and_then(Value::as_u64),
                    obj.get("wordsOfJesus").and_then(Value::as_bool) == Some(true),
                ),
                None => {
                    if let Some(h) = obj.get("heading").and_then(Value::as_str) {
                        let h = collapse_whitespace(h);
                        if !h.is_empty() {
                            headings.push(h);
                        }
                    }
                    continue;
                }
            },
            _ => continue,
        };
        let piece = tidy_text(translation_id, raw);
        if piece.is_empty() {
            continue;
        }
        // Closing punctuation in a segment of its own belongs to the last word.
        let closes = piece.starts_with([',', '.', ';', ':', '!', '?', ')', '’', '”']);
        if !verse.text.is_empty() && !closes {
            verse.text.push(' ');
        }
        let start = verse.text.len();
        verse.text.push_str(&piece);
        if let Some(level) = poem.filter(|_| !closes) {
            verse.lines.push((start, level.clamp(1, 4) as u8));
        }
        if red {
            match verse.red.last_mut() {
                // Bridge the space between two runs of speech.
                Some(last) if start <= last.1 + 1 => last.1 = verse.text.len(),
                _ => verse.red.push((start, verse.text.len())),
            }
        }
    }
    verse
}

/// Plain text of verse content; see [`parse_verse`].
pub fn clean_verse_content(parts: &[Value], headings: &mut Vec<String>) -> String {
    parse_verse("", 0, parts, headings).text
}

/// Removes marks that are editorial apparatus rather than reading text.
fn tidy_text(translation_id: &str, raw: &str) -> String {
    // Pilcrows mark paragraphs, which are set as real paragraphs instead.
    let mut text = raw.replace('¶', " ");
    if translation_id == "lat_clv" {
        // The Clementine text brackets every passage of verse.
        text.retain(|c| !matches!(c, '[' | ']'));
    }
    if translation_id == "deu_l12" {
        text = strip_verse_markers(&text);
    }
    if text.contains(". . .") {
        text = text.replace(". . .", "…");
    }

    // French sets a space before these marks; elsewhere it is a stray one.
    let closed_up = translation_id == "lat_clv" || translation_id == "BSB";
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        let detached = match word.chars().next() {
            Some(',') => true,
            Some('.') => !word.starts_with(".."),
            Some(';' | ':' | '!' | '?') if closed_up => true,
            Some(';' | ':' | '!' | '?' | '»') if !out.is_empty() => {
                // Never let a line start with the mark.
                out.push('\u{a0}');
                true
            }
            _ => false,
        };
        if !out.is_empty() && !detached {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Drops inline references such as `[32:1]`, where an edition records a
/// different traditional numbering.
fn strip_verse_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, tail) = rest.split_at(open);
        out.push_str(before);
        let marker_end = tail.find(']').filter(|end| {
            let inner = &tail[1..*end];
            inner.contains(':') && inner.chars().all(|c| c.is_ascii_digit() || c == ':')
        });
        rest = match marker_end {
            Some(end) => &tail[end + 1..],
            None => {
                out.push('[');
                &tail[1..]
            }
        };
    }
    out.push_str(rest);
    out
}

fn collect_plain_text(value: Option<&Value>) -> String {
    let mut ignored = Vec::new();
    match value {
        Some(Value::Array(parts)) => clean_verse_content(parts, &mut ignored),
        Some(Value::String(s)) => collapse_whitespace(s),
        _ => String::new(),
    }
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// --------------------------------------------------------------------------
// Client
// --------------------------------------------------------------------------

/// Blocking HTTP / filesystem client for the HelloAO API layout.
///
/// All methods are blocking; call them from a background thread / executor.
#[derive(Clone)]
pub struct HelloAoClient {
    base: Base,
    agent: Agent,
}

#[derive(Clone, Debug)]
enum Base {
    Http(String),
    Dir(PathBuf),
}

impl std::fmt::Debug for HelloAoClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HelloAoClient")
            .field("base", &self.base)
            .finish()
    }
}

impl Default for HelloAoClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HelloAoClient {
    /// Client for the public HelloAO API.
    pub fn new() -> Self {
        Self::with_base_url(HELLOAO_API_BASE_URL)
    }

    /// Client for any base using the HelloAO layout: an `http(s)://` URL
    /// (API or GitHub raw mirror), a `file://` URL, or a local directory.
    pub fn with_base_url(base_url: &str) -> Self {
        let trimmed = base_url.trim().trim_end_matches('/');
        let base = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Base::Http(trimmed.to_string())
        } else if let Some(path) = trimmed.strip_prefix("file://") {
            Base::Dir(PathBuf::from(path))
        } else {
            Base::Dir(PathBuf::from(trimmed))
        };
        Self {
            base,
            agent: Agent::new(),
        }
    }

    /// Human-readable base (URL or directory).
    pub fn base_url(&self) -> String {
        match &self.base {
            Base::Http(u) => u.clone(),
            Base::Dir(p) => p.display().to_string(),
        }
    }

    /// Whether this client reads from the local filesystem.
    pub fn is_local(&self) -> bool {
        matches!(self.base, Base::Dir(_))
    }

    /// Fetches the raw text of a relative API path (e.g. `BSB/books.json`).
    pub fn fetch_raw(&self, relative_path: &str) -> Result<String> {
        let rel = relative_path.trim_start_matches('/');
        if rel.split('/').any(|seg| seg == ".." || seg.is_empty()) {
            bail!("invalid api path: {relative_path}");
        }
        match &self.base {
            Base::Http(base) => {
                self.agent.get_text(&format!("{base}/{rel}"))
            }
            Base::Dir(dir) => {
                let path = dir.join(rel);
                fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))
            }
        }
    }

    /// `available_translations.json` -> all (1,500+) translations.
    pub fn catalog(&self) -> Result<Vec<CatalogEntry>> {
        parse_catalog(&self.fetch_raw(&translations_path())?)
    }

    /// `{translation}/books.json`.
    pub fn books(&self, translation_id: &str) -> Result<Vec<Book>> {
        parse_books(&self.fetch_raw(&books_path(translation_id)?)?)
    }

    /// `{translation}/{book}/{chapter}.json`.
    pub fn chapter(&self, translation_id: &str, book_id: &str, chapter: u16) -> Result<Chapter> {
        parse_chapter(&self.fetch_raw(&chapter_path(translation_id, book_id, chapter)?)?)
    }
}

/// Relative path of the translations index.
pub fn translations_path() -> String {
    "available_translations.json".to_string()
}

/// Relative path of a whole translation in one document.
pub fn complete_path(translation_id: &str) -> Result<String> {
    Ok(format!("{}/complete.json", safe_segment(translation_id)?))
}

/// Relative path of a translation's book list.
pub fn books_path(translation_id: &str) -> Result<String> {
    Ok(format!("{}/books.json", safe_segment(translation_id)?))
}

/// Relative path of a chapter document.
pub fn chapter_path(translation_id: &str, book_id: &str, chapter: u16) -> Result<String> {
    Ok(format!(
        "{}/{}/{chapter}.json",
        safe_segment(translation_id)?,
        safe_segment(&normalize_book_id(book_id))?
    ))
}

/// Validates an id used as a path segment (letters, digits, `_`, `-`, `.`).
pub fn safe_segment(id: &str) -> Result<&str> {
    let ok = !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if ok {
        Ok(id)
    } else {
        Err(anyhow!("invalid identifier: {id:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_translation_list() {
        let json = r#"{"translations":[
            {"id":"BSB","name":"Berean Standard Bible","englishName":"Berean Standard Bible","shortName":"BSB","language":"eng","languageName":"English","languageEnglishName":"English"},
            {"id":"deu_l12","name":"Lutherbibel 1912","englishName":"Lutherbibel 1912","shortName":"L12","language":"deu","languageName":"Deutsch"},
            {"id":"lat_clv","name":"Bibbia Vulgata Clementina","englishName":"Clementine Vulgate 1598","shortName":"CLV","language":"lat"},
            {"id":"xyz_min","language":"xyz"}
        ]}"#;
        let list: Vec<TranslationInfo> =
            parse_catalog(json).unwrap().into_iter().map(|e| e.info).collect();
        let embedded = parse_embedded_translation(
            r#"{"translation":{"id":"deu_l12","shortName":"L12","englishName":"Lutherbibel 1912","language":"deu","languageName":"Deutsch"},"books":[]}"#,
        )
        .unwrap();
        assert_eq!(embedded.code, "L12");
        assert!(parse_embedded_translation(r#"{"books":[]}"#).is_none());
        assert_eq!(list.len(), 4);
        assert_eq!(list[0].code, "BSB");
        assert_eq!(list[0].language_name, "English");
        assert_eq!(list[1].language, "deu");
        assert_eq!(list[1].language_name, "Deutsch");
        assert_eq!(list[2].name, "Clementine Vulgate 1598");
        assert_eq!(list[2].language_name, "Latina"); // derived from LanguageCode
        assert_eq!(list[3].code, "xyz_min");
        assert_eq!(list[3].name, "xyz_min");
    }

    #[test]
    fn parses_books_and_maps_testaments() {
        let json = r#"{"translation":{"id":"lat_clv"},"books":[
            {"id":"GEN","name":"GENESIS","commonName":"GENESIS","numberOfChapters":50,"order":1},
            {"id":"PSA","name":"Psalm","commonName":"Psalms","numberOfChapters":150},
            {"id":"TOB","name":"TOBIAE","commonName":"TOBIAE","numberOfChapters":14},
            {"id":"JHN","name":"John","commonName":"John","numberOfChapters":21},
            {"id":"ROM","name":"Romans","numberOfChapters":16},
            {"id":"1KI","name":"1 REGUM","commonName":"1 REGUM","numberOfChapters":22}
        ]}"#;
        let books = parse_books(json).unwrap();
        assert_eq!(books.len(), 6);
        assert_eq!(books[0].name, "Genesis");
        assert_eq!(books[0].testament, Testament::Old);
        assert_eq!(books[1].name, "Psalms");
        assert_eq!(books[1].abbrev, "Ps");
        assert_eq!(books[2].testament, Testament::Deuterocanon);
        assert_eq!(books[3].testament, Testament::New);
        assert_eq!(books[3].chapter_count, 21);
        assert_eq!(books[4].name, "Romans");
        assert_eq!(books[4].testament, Testament::New);
        assert_eq!(books[5].name, "1 Regum");
    }

    #[test]
    fn testament_and_order_helpers() {
        assert_eq!(testament_for_book("gen"), Testament::Old);
        assert_eq!(testament_for_book("MAL"), Testament::Old);
        assert_eq!(testament_for_book("mat"), Testament::New);
        assert_eq!(testament_for_book("REV"), Testament::New);
        assert!(canonical_book_order("GEN") < canonical_book_order("PSA"));
        assert!(canonical_book_order("MAL") < canonical_book_order("MAT"));
        assert!(canonical_book_order("JHN") < canonical_book_order("ROM"));
        assert_eq!(testament_for_book("TOB"), Testament::Deuterocanon);
        assert_eq!(testament_for_book("WIS"), Testament::Deuterocanon);
        assert_eq!(canonical_book_order("???"), CANON.len() + DEUTEROCANON.len());
        assert_eq!(default_abbrev("jhn"), "John");
        assert_eq!(default_abbrev("XYZ"), "XYZ");
    }

    #[test]
    fn keeps_paragraphs_poetry_and_red_letters() {
        let json = r#"{"translation":{"id":"BSB"},"book":{"id":"JHN","name":"John"},"chapter":{"number":3,"content":[
            {"type":"hebrew_subtitle","content":["A Psalm of David."]},
            {"type":"line_break"},
            {"type":"verse","number":1,"content":["Jesus replied,",{"text":"“Truly.","wordsOfJesus":true},{"noteId":1},{"text":"”","wordsOfJesus":true}]},
            {"type":"verse","number":2,"content":["He asked."]},
            {"type":"line_break"},
            {"type":"verse","number":3,"content":[{"text":"Blessed is the man","poem":1},{"text":"who walks","poem":2},{"text":"."}]}
        ]}}"#;
        let ch = parse_chapter(json).unwrap();
        assert_eq!(ch.subtitle.as_deref(), Some("A Psalm of David."));
        let [a, b, c] = &ch.verses[..] else { panic!() };
        assert_eq!(a.text, "Jesus replied, “Truly.”");
        assert_eq!(&a.text[a.red[0].0..a.red[0].1], "“Truly.”");
        assert_eq!(a.red.len(), 1);
        assert_eq!([a.paragraph, b.paragraph, c.paragraph], [true, false, true]);
        assert_eq!(c.text, "Blessed is the man who walks.");
        assert_eq!(c.lines, [(0, 1), (19, 2)]);
    }

    #[test]
    fn complete_text_opens_any_chapter() {
        let json = r#"{"translation":{"id":"x"},"books":[{"id":"JHN","commonName":"John","chapters":[
            {"chapter":{"number":1,"content":[{"type":"verse","number":1,"content":["In the beginning"]}]}},
            {"chapter":{"number":2,"content":[{"type":"verse","number":1,"content":["And the third day"]}]}}
        ]}]}"#;
        let text = CompleteText::parse("x", json).unwrap();
        let ch = text.chapter("JHN", 2).unwrap();
        assert_eq!((ch.book_name.as_str(), ch.verses[0].text.as_str()), ("John", "And the third day"));
        assert!(text.chapter("JHN", 3).is_none());
        assert_eq!(text.chapters().count(), 2);
    }

    #[test]
    fn removes_editorial_marks() {
        assert_eq!(tidy_text("eng_kjv", "¶ And God  said"), "And God said");
        assert_eq!(tidy_text("lat_clv", "[Dominus regit me !]"), "Dominus regit me!");
        assert_eq!(tidy_text("deu_l12", "[32:1] Des Morgens [aber]"), "Des Morgens [aber]");
        assert_eq!(tidy_text("BSB", "goodbye . Now . . . 40,500."), "goodbye. Now … 40,500.");
        assert_eq!(tidy_text("eng_kjv", "[but] he that"), "[but] he that");
    }

    #[test]
    fn parses_plain_string_verses() {
        let json = r#"{
            "book":{"id":"GEN","name":"Genesis","commonName":"Genesis"},
            "chapter":{"number":1,"content":[
                {"type":"line_break","paragraph":"p"},
                {"type":"verse","number":1,"content":["In the beginning God created the heavens and the earth."]},
                {"type":"verse","number":2,"content":["Now the earth was formless and void,", "and darkness was over the surface of the deep."]}
            ],"footnotes":[]}
        }"#;
        let ch = parse_chapter(json).unwrap();
        assert_eq!(ch.book_id, "GEN");
        assert_eq!(ch.book_name, "Genesis");
        assert_eq!(ch.number, 1);
        assert_eq!(ch.verses.len(), 2);
        assert_eq!(
            ch.verses[1].text,
            "Now the earth was formless and void, and darkness was over the surface of the deep."
        );
    }

    #[test]
    fn parses_structured_poem_heading_and_footnotes() {
        let json = r#"{
            "book":{"id":"PSA","name":"Psalm","commonName":"Psalms"},
            "chapter":{"number":23,"content":[
                {"type":"heading","content":["The LORD Is My Shepherd"]},
                {"type":"verse","number":1,"content":[
                    {"text":"A Psalm of David.","descriptive":true},
                    {"text":"The LORD is my shepherd;","poem":1},
                    {"noteId":50},
                    {"text":"I shall not want.","poem":2}
                ]},
                {"type":"verse","number":3,"content":[
                    {"text":"He restores my soul;","poem":1},
                    {"lineBreak":true},
                    {"heading":"Inline Heading"},
                    {"text":"for the sake of His name.","poem":2}
                ]},
                {"type":"line_break"},
                {"type":"heading","content":["Trailing"]}
            ],"footnotes":[
                {"noteId":50,"caller":"+","text":"See Revelation 7:17.","reference":{"chapter":23,"verse":1}}
            ]}
        }"#;
        let parsed = parse_chapter_detailed(json).unwrap();
        let ch = &parsed.chapter;
        assert_eq!(ch.book_name, "Psalms");
        assert_eq!(
            ch.verses[0].text,
            "A Psalm of David. The LORD is my shepherd; I shall not want."
        );
        assert_eq!(ch.verses[1].number, 3);
        assert_eq!(ch.verses[1].text, "He restores my soul; for the sake of His name.");
        assert!(!ch.verses[0].text.contains("50"));

        assert_eq!(
            parsed.headings,
            vec![
                Heading {
                    before_verse: Some(1),
                    text: "The LORD Is My Shepherd".into()
                },
                Heading {
                    before_verse: Some(3),
                    text: "Inline Heading".into()
                },
                Heading {
                    before_verse: None,
                    text: "Trailing".into()
                },
            ]
        );
        assert_eq!(parsed.footnotes.len(), 1);
        assert_eq!(parsed.footnotes[0].note_id, 50);
        assert_eq!(parsed.footnotes[0].verse, Some(1));
        assert_eq!(parsed.footnotes[0].caller.as_deref(), Some("+"));
        assert_eq!(parsed.footnotes[0].text, "See Revelation 7:17.");
    }

    #[test]
    fn words_of_jesus_and_mixed_content() {
        let json = r#"{"book":{"id":"JHN","name":"John"},"chapter":{"number":3,"content":[
            {"type":"verse","number":16,"content":[
                {"text":"For God so loved the world that He gave","wordsOfJesus":true},
                "His one and only",{"noteId":17},
                "Son, that everyone who believes in Him shall not perish but have eternal life."
            ]},
            {"type":"verse","number":17,"content":[]}
        ]}}"#;
        let ch = parse_chapter(json).unwrap();
        assert_eq!(ch.verses.len(), 1, "empty verses are dropped");
        assert_eq!(
            ch.verses[0].text,
            "For God so loved the world that He gave His one and only Son, that everyone who believes in Him shall not perish but have eternal life."
        );
    }

    #[test]
    fn punctuation_spacing_is_tidied() {
        let mut h = Vec::new();
        let parts: Vec<Value> = serde_json::from_str(r#"["word", ",", {"text":"next"}, "."]"#).unwrap();
        assert_eq!(clean_verse_content(&parts, &mut h), "word, next.");
        let parts: Vec<Value> = serde_json::from_str(r#"["¶ And God said, Let there be light"]"#).unwrap();
        assert_eq!(clean_verse_content(&parts, &mut h), "And God said, Let there be light");
        // French spacing is kept, but cannot break across lines.
        let parts: Vec<Value> = serde_json::from_str(r#"["Notre Père ; ainsi soit-il !"]"#).unwrap();
        assert_eq!(clean_verse_content(&parts, &mut h), "Notre Père\u{a0}; ainsi soit-il\u{a0}!");
    }

    #[test]
    fn rejects_malformed_chapter() {
        assert!(parse_chapter("{}").is_err());
        assert!(parse_chapter("not json").is_err());
        assert!(parse_chapter(r#"{"chapter":{"content":[]}}"#).is_err());
    }

    #[test]
    fn path_helpers_reject_traversal() {
        assert_eq!(chapter_path("BSB", "jhn", 3).unwrap(), "BSB/JHN/3.json");
        assert_eq!(books_path("deu_l12").unwrap(), "deu_l12/books.json");
        assert!(books_path("../etc").is_err());
        assert!(chapter_path("BSB", "a/b", 1).is_err());
        assert!(safe_segment("..").is_err());
    }

    #[test]
    fn local_directory_base_reads_files() {
        let dir = std::env::temp_dir().join(format!("bible-api-local-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("TST")).unwrap();
        std::fs::write(
            dir.join("TST/books.json"),
            r#"{"books":[{"id":"GEN","name":"Genesis","numberOfChapters":50}]}"#,
        )
        .unwrap();
        let client = HelloAoClient::with_base_url(&format!("file://{}", dir.display()));
        assert!(client.is_local());
        let books = client.books("TST").unwrap();
        assert_eq!(books[0].id, "GEN");
        assert!(client.books("MISSING").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
