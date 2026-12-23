//! David Guzik's *Enduring Word* Bible commentary.
//!
//! Licensing (see `data/LICENSES.md`): Enduring Word is copyrighted by David
//! Guzik and is free to read online. This app therefore **never bundles** its
//! text. Chapters are fetched live from `enduringword.com` on demand and the
//! parsed result is cached only on the user's own device, under
//! `dirs::data_dir()/bible-app/cache/commentary/guzik/`, for personal study.

use anyhow::{Context, Result, bail};

use crate::platform::http::FetchError;

use super::{
    ChapterCommentary, CommentaryCache, CommentaryProvider, CommentarySection, collapse_whitespace,
    http_get_string, normalize_book_id, parse_verse_reference,
};

pub const GUZIK_SOURCE_ID: &str = "enduring-word";
pub const GUZIK_SOURCE_NAME: &str = "David Guzik \u{2014} Enduring Word";
pub const GUZIK_ATTRIBUTION: &str = "David Guzik \u{2014} Enduring Word Bible Commentary. \
\u{a9} 1996\u{2013}present Enduring Word (enduringword.com). Fetched live for personal study \
and cached only on this device; not redistributed.";
pub const ENDURING_WORD_BASE: &str = "https://enduringword.com/bible-commentary";

/// USFM book ID -> Enduring Word URL slug, in canonical order.
pub const BOOK_SLUGS: [(&str, &str); 66] = [
    ("GEN", "genesis"),
    ("EXO", "exodus"),
    ("LEV", "leviticus"),
    ("NUM", "numbers"),
    ("DEU", "deuteronomy"),
    ("JOS", "joshua"),
    ("JDG", "judges"),
    ("RUT", "ruth"),
    ("1SA", "1-samuel"),
    ("2SA", "2-samuel"),
    ("1KI", "1-kings"),
    ("2KI", "2-kings"),
    ("1CH", "1-chronicles"),
    ("2CH", "2-chronicles"),
    ("EZR", "ezra"),
    ("NEH", "nehemiah"),
    ("EST", "esther"),
    ("JOB", "job"),
    ("PSA", "psalm"),
    ("PRO", "proverbs"),
    ("ECC", "ecclesiastes"),
    ("SNG", "song-of-solomon"),
    ("ISA", "isaiah"),
    ("JER", "jeremiah"),
    ("LAM", "lamentations"),
    ("EZK", "ezekiel"),
    ("DAN", "daniel"),
    ("HOS", "hosea"),
    ("JOL", "joel"),
    ("AMO", "amos"),
    ("OBA", "obadiah"),
    ("JON", "jonah"),
    ("MIC", "micah"),
    ("NAM", "nahum"),
    ("HAB", "habakkuk"),
    ("ZEP", "zephaniah"),
    ("HAG", "haggai"),
    ("ZEC", "zechariah"),
    ("MAL", "malachi"),
    ("MAT", "matthew"),
    ("MRK", "mark"),
    ("LUK", "luke"),
    ("JHN", "john"),
    ("ACT", "acts"),
    ("ROM", "romans"),
    ("1CO", "1-corinthians"),
    ("2CO", "2-corinthians"),
    ("GAL", "galatians"),
    ("EPH", "ephesians"),
    ("PHP", "philippians"),
    ("COL", "colossians"),
    ("1TH", "1-thessalonians"),
    ("2TH", "2-thessalonians"),
    ("1TI", "1-timothy"),
    ("2TI", "2-timothy"),
    ("TIT", "titus"),
    ("PHM", "philemon"),
    ("HEB", "hebrews"),
    ("JAS", "james"),
    ("1PE", "1-peter"),
    ("2PE", "2-peter"),
    ("1JN", "1-john"),
    ("2JN", "2-john"),
    ("3JN", "3-john"),
    ("JUD", "jude"),
    ("REV", "revelation"),
];

/// Enduring Word slug for a USFM book ID (case-insensitive), e.g. `1co` ->
/// `1-corinthians`.
pub fn book_slug(book_id: &str) -> Option<&'static str> {
    let id = normalize_book_id(book_id);
    BOOK_SLUGS
        .iter()
        .find(|(usfm, _)| *usfm == id)
        .map(|(_, slug)| *slug)
}

/// Chapter slug, e.g. (`psa`, 23) -> `psalm-23`.
pub fn chapter_slug(book_id: &str, chapter: u16) -> Option<String> {
    if chapter == 0 {
        return None;
    }
    book_slug(book_id).map(|slug| format!("{slug}-{chapter}"))
}

/// Full chapter URL, e.g. `https://enduringword.com/bible-commentary/john-3/`.
pub fn chapter_url(book_id: &str, chapter: u16) -> Option<String> {
    chapter_slug(book_id, chapter).map(|slug| format!("{ENDURING_WORD_BASE}/{slug}/"))
}

// ---------------------------------------------------------------------------
// HTML entity decoding
// ---------------------------------------------------------------------------

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "ndash" => "\u{2013}",
        "mdash" => "\u{2014}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "sbquo" => "\u{201a}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "bdquo" => "\u{201e}",
        "laquo" => "\u{ab}",
        "raquo" => "\u{bb}",
        "lsaquo" => "\u{2039}",
        "rsaquo" => "\u{203a}",
        "hellip" => "\u{2026}",
        "middot" => "\u{b7}",
        "bull" => "\u{2022}",
        "prime" => "\u{2032}",
        "Prime" => "\u{2033}",
        "copy" => "\u{a9}",
        "reg" => "\u{ae}",
        "trade" => "\u{2122}",
        "deg" => "\u{b0}",
        "times" => "\u{d7}",
        "divide" => "\u{f7}",
        "para" => "\u{b6}",
        "sect" => "\u{a7}",
        "dagger" => "\u{2020}",
        "Dagger" => "\u{2021}",
        "shy" => "",
        "zwj" => "",
        "zwnj" => "",
        "thinsp" => "\u{2009}",
        "ensp" => "\u{2002}",
        "emsp" => "\u{2003}",
        "aacute" => "\u{e1}",
        "agrave" => "\u{e0}",
        "acirc" => "\u{e2}",
        "auml" => "\u{e4}",
        "Auml" => "\u{c4}",
        "eacute" => "\u{e9}",
        "Eacute" => "\u{c9}",
        "egrave" => "\u{e8}",
        "ecirc" => "\u{ea}",
        "euml" => "\u{eb}",
        "iacute" => "\u{ed}",
        "icirc" => "\u{ee}",
        "iuml" => "\u{ef}",
        "oacute" => "\u{f3}",
        "ocirc" => "\u{f4}",
        "ouml" => "\u{f6}",
        "Ouml" => "\u{d6}",
        "uacute" => "\u{fa}",
        "ucirc" => "\u{fb}",
        "uuml" => "\u{fc}",
        "Uuml" => "\u{dc}",
        "ntilde" => "\u{f1}",
        "ccedil" => "\u{e7}",
        "szlig" => "\u{df}",
        "aelig" => "\u{e6}",
        "oelig" => "\u{153}",
        "alpha" => "\u{3b1}",
        "beta" => "\u{3b2}",
        "gamma" => "\u{3b3}",
        "delta" => "\u{3b4}",
        "theta" => "\u{3b8}",
        "lambda" => "\u{3bb}",
        "pi" => "\u{3c0}",
        "sigma" => "\u{3c3}",
        "omega" => "\u{3c9}",
        "Omega" => "\u{3a9}",
        _ => return None,
    })
}

/// Decodes named (`&amp;`, `&ldquo;`, `&mdash;` ...), decimal (`&#8217;`) and
/// hexadecimal (`&#x2019;`) HTML entities. Unknown entities are left as-is.
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let end = after
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';' || *c == '&' || c.is_whitespace())
            .filter(|(_, c)| *c == ';')
            .map(|(i, _)| i);
        let decoded = end.and_then(|end| {
            let name = &after[..end];
            let value = if let Some(num) = name.strip_prefix('#') {
                let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                }?;
                // Windows-1252 smart quotes sometimes appear as &#146; etc.
                let code = match code {
                    145 => 0x2018,
                    146 => 0x2019,
                    147 => 0x201c,
                    148 => 0x201d,
                    150 => 0x2013,
                    151 => 0x2014,
                    133 => 0x2026,
                    other => other,
                };
                char::from_u32(code)
                    .filter(|c| *c != '\0')
                    .map(|c| c.to_string())?
            } else {
                named_entity(name)?.to_string()
            };
            Some((value, end))
        });
        match decoded {
            Some((value, end)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Minimal HTML tokenizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token<'a> {
    Open { name: String, attrs: &'a str, self_closing: bool },
    Close { name: String },
    Text(&'a str),
}

const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn is_void(name: &str) -> bool {
    VOID_ELEMENTS.contains(&name)
}

fn tokenize(html: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut text_start = 0;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Comment / doctype / CDATA.
        if html[i..].starts_with("<!--") {
            if text_start < i {
                tokens.push(Token::Text(&html[text_start..i]));
            }
            let end = html[i + 4..].find("-->").map_or(html.len(), |p| i + 4 + p + 3);
            i = end;
            text_start = i;
            continue;
        }
        if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
            if text_start < i {
                tokens.push(Token::Text(&html[text_start..i]));
            }
            let end = html[i..].find('>').map_or(html.len(), |p| i + p + 1);
            i = end;
            text_start = i;
            continue;
        }
        let next = bytes.get(i + 1).copied().unwrap_or(b' ');
        let is_close = next == b'/';
        let name_start = if is_close { i + 2 } else { i + 1 };
        if !bytes.get(name_start).is_some_and(|b| b.is_ascii_alphabetic()) {
            // A literal '<' in text.
            i += 1;
            continue;
        }
        if text_start < i {
            tokens.push(Token::Text(&html[text_start..i]));
        }

        // Find the end of the tag, honoring quoted attribute values.
        let mut j = name_start;
        let mut quote: Option<u8> = None;
        while j < bytes.len() {
            let b = bytes[j];
            match quote {
                Some(q) if b == q => quote = None,
                Some(_) => {}
                None if b == b'"' || b == b'\'' => quote = Some(b),
                None if b == b'>' => break,
                None => {}
            }
            j += 1;
        }
        let tag_end = j.min(bytes.len());
        let inner = &html[name_start..tag_end];
        let name_len = inner
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(inner.len());
        let name = inner[..name_len].to_ascii_lowercase();
        let attrs = &inner[name_len..];
        i = (tag_end + 1).min(bytes.len());
        text_start = i;

        if is_close {
            tokens.push(Token::Close { name });
            continue;
        }
        let self_closing = attrs.trim_end().ends_with('/') || is_void(&name);
        let raw_text = matches!(name.as_str(), "script" | "style" | "textarea" | "title");
        tokens.push(Token::Open {
            name: name.clone(),
            attrs,
            self_closing,
        });
        if raw_text && !self_closing {
            // Skip raw text content until the matching close tag.
            let mut k = i;
            let end = loop {
                match html[k..].find("</") {
                    Some(p) => {
                        let s = k + p;
                        let matches = bytes[s + 2..]
                            .get(..name.len())
                            .is_some_and(|b| b.eq_ignore_ascii_case(name.as_bytes()));
                        if matches {
                            break s;
                        }
                        k = s + 2;
                    }
                    None => break html.len(),
                }
            };
            i = end;
            text_start = i;
        }
    }
    if text_start < bytes.len() {
        tokens.push(Token::Text(&html[text_start..]));
    }
    tokens
}

/// Returns the value of an attribute (`class`, `id`, ...) from a raw attribute string.
fn attr_value<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(key) {
        let at = from + pos;
        from = at + key.len();
        let before_ok = at == 0
            || lower.as_bytes()[at - 1].is_ascii_whitespace()
            || lower.as_bytes()[at - 1] == b'"'
            || lower.as_bytes()[at - 1] == b'\'';
        let rest = attrs[at + key.len()..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let rest = rest[1..].trim_start();
        return Some(match rest.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let body = &rest[1..];
                &body[..body.find(q).unwrap_or(body.len())]
            }
            _ => &rest[..rest
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(rest.len())],
        });
    }
    None
}

// ---------------------------------------------------------------------------
// Enduring Word article extraction
// ---------------------------------------------------------------------------

/// Elements whose entire subtree is page chrome, never commentary.
const SKIP_TAGS: &[&str] = &[
    "script", "style", "svg", "template", "aside", "button", "audio", "video", "iframe", "form",
    "nav", "noscript", "header", "footer", "select", "figure", "canvas", "object",
];

/// Class fragments marking non-commentary widgets (audio player, AI summary,
/// cross references, cited-author chips, share buttons, ads).
const SKIP_CLASS_FRAGMENTS: &[&str] = &[
    "ewcm",
    "ew-summary",
    "ew-xref",
    "ew-foot",
    "sharedaddy",
    "share",
    "jp-relatedposts",
    "related",
    "post-navigation",
    "screen-reader-text",
    "advert",
    "ad-slot",
    "wp-block-buttons",
    "breadcrumb",
    "comments",
];

fn should_skip(name: &str, attrs: &str) -> bool {
    if SKIP_TAGS.contains(&name) {
        return true;
    }
    if let Some(class) = attr_value(attrs, "class") {
        let class = class.to_ascii_lowercase();
        if class
            .split_whitespace()
            .any(|c| SKIP_CLASS_FRAGMENTS.iter().any(|f| c.starts_with(f)))
        {
            return true;
        }
    }
    attr_value(attrs, "hidden").is_some() || attrs.split_whitespace().any(|a| a == "hidden")
}

/// Locates the main article body within a full page.
fn content_region(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    let start = ["class=\"entry-content", "<article", "<main", "<body"]
        .iter()
        .find_map(|marker| {
            lower.find(marker).map(|p| {
                // Back up to the '<' of the tag containing the marker.
                lower[..=p].rfind('<').unwrap_or(p)
            })
        })
        .unwrap_or(0);
    let end = ["<!-- .entry-content", "</article>", "</main>", "</body>"]
        .iter()
        .find_map(|marker| lower[start..].find(marker).map(|p| start + p))
        .unwrap_or(html.len());
    &html[start..end]
}

/// A block of text extracted from the article.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    Heading { level: u8, text: String },
    Paragraph(String),
}

fn heading_level(name: &str) -> Option<u8> {
    match name {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn is_text_block(name: &str) -> bool {
    matches!(name, "p" | "li" | "blockquote" | "dd" | "dt") || heading_level(name).is_some()
}

fn extract_blocks(html: &str) -> Vec<Block> {
    let region = content_region(html);
    let mut blocks = Vec::new();
    // (tag name, nesting depth of that tag) while skipping a subtree.
    let mut skip: Option<(String, usize)> = None;
    let mut current: Option<(String, String)> = None;

    fn flush(current: &mut Option<(String, String)>, blocks: &mut Vec<Block>) {
        if let Some((name, raw)) = current.take() {
            let text = collapse_whitespace(&decode_entities(&raw));
            if text.is_empty() {
                return;
            }
            blocks.push(match heading_level(&name) {
                Some(level) => Block::Heading { level, text },
                None => Block::Paragraph(text),
            });
        }
    }

    for token in tokenize(region) {
        if let Some((skip_name, depth)) = skip.as_mut() {
            match &token {
                Token::Open {
                    name, self_closing, ..
                } if name == skip_name && !*self_closing => *depth += 1,
                Token::Close { name } if name == skip_name => {
                    *depth -= 1;
                    if *depth == 0 {
                        skip = None;
                    }
                }
                _ => {}
            }
            continue;
        }
        match token {
            Token::Open {
                name,
                attrs,
                self_closing,
            } => {
                if should_skip(&name, attrs) {
                    if !self_closing {
                        skip = Some((name, 1));
                    }
                    continue;
                }
                if name == "br" {
                    if let Some((_, buf)) = current.as_mut() {
                        buf.push(' ');
                    }
                } else if is_text_block(&name) {
                    flush(&mut current, &mut blocks);
                    current = Some((name, String::new()));
                }
            }
            Token::Close { name } => {
                if is_text_block(&name) {
                    flush(&mut current, &mut blocks);
                } else if matches!(name.as_str(), "td" | "th" | "div")
                    && let Some((_, buf)) = current.as_mut()
                {
                    buf.push(' ');
                }
            }
            Token::Text(text) => {
                if let Some((_, buf)) = current.as_mut() {
                    buf.push_str(text);
                }
            }
        }
    }
    flush(&mut current, &mut blocks);
    blocks
}

/// True for paragraphs that act as outline headings on older pages, e.g.
/// `1. (1-5) Jesus is the Word.`
fn is_lead_in_heading(text: &str) -> bool {
    if text.chars().count() > 240 {
        return false;
    }
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return false;
    }
    let rest = text[digits.len()..].trim_start();
    rest.starts_with(". (") && parse_verse_reference(text).is_some()
}

fn is_boilerplate(text: &str) -> bool {
    let t = text.trim();
    t.starts_with('\u{a9}')
        || t.to_ascii_lowercase().starts_with("(c) ")
        || t.eq_ignore_ascii_case("Listen or watch")
}

/// Parses an Enduring Word chapter page into structured sections.
///
/// Headings (`h2`-`h4`, plus `1. (1-5) ...` lead-in paragraphs) start new
/// sections; their verse ranges come from [`parse_verse_reference`]. An
/// `h4` without its own range inherits the range of the preceding `h4` in the
/// same `h3` group (tangential notes on the same passage). Headings with no
/// body text are dropped.
pub fn parse_enduring_word_html(html: &str) -> Vec<CommentarySection> {
    let mut sections: Vec<CommentarySection> = Vec::new();
    let mut current: Option<CommentarySection> = None;
    let mut group_range: Option<(u16, u16)> = None;

    let push = |current: &mut Option<CommentarySection>, sections: &mut Vec<CommentarySection>| {
        if let Some(s) = current.take()
            && !s.paragraphs.is_empty()
        {
            sections.push(s);
        }
    };

    for block in extract_blocks(html) {
        let (level, text) = match block {
            Block::Heading { level: 1, .. } => continue, // page title
            Block::Heading { level, text } => (Some(level), text),
            Block::Paragraph(text) if is_lead_in_heading(&text) => (Some(4), text),
            Block::Paragraph(text) => (None, text),
        };
        if is_boilerplate(&text) {
            continue;
        }
        match level {
            Some(level) => {
                push(&mut current, &mut sections);
                let own = parse_verse_reference(&text);
                // h2/h3 start a new group; an h4 with its own range updates
                // the group's range, one without inherits it.
                let range = if level <= 3 || own.is_some() {
                    group_range = own;
                    own
                } else {
                    group_range
                };
                current = Some(CommentarySection {
                    heading: Some(text),
                    verse_start: range.map(|r| r.0),
                    verse_end: range.map(|r| r.1),
                    paragraphs: Vec::new(),
                });
            }
            None => current
                .get_or_insert_with(CommentarySection::default)
                .paragraphs
                .push(text),
        }
    }
    push(&mut current, &mut sections);
    sections
}

/// Extracts the page title (`<h1>`), e.g. `John 1 – The Word and the Witness`.
pub fn parse_title(html: &str) -> Option<String> {
    extract_blocks(html).into_iter().find_map(|b| match b {
        Block::Heading { level: 1, text } if !text.is_empty() => Some(text),
        _ => None,
    })
}

/// Builds a [`ChapterCommentary`] from a downloaded page.
pub fn chapter_from_html(html: &str, book_id: &str, chapter: u16) -> ChapterCommentary {
    ChapterCommentary {
        source_id: GUZIK_SOURCE_ID.into(),
        source_name: GUZIK_SOURCE_NAME.into(),
        attribution: GUZIK_ATTRIBUTION.into(),
        source_url: chapter_url(book_id, chapter),
        book_id: normalize_book_id(book_id),
        chapter,
        sections: parse_enduring_word_html(html),
    }
}

// ---------------------------------------------------------------------------
// Provider
// ---------------------------------------------------------------------------

/// Fetches Enduring Word chapters live and caches the parsed result locally.
pub struct EnduringWordProvider {
    agent: crate::platform::http::Agent,
    cache: CommentaryCache,
}

impl EnduringWordProvider {
    pub fn new(agent: crate::platform::http::Agent, cache: CommentaryCache) -> Self {
        Self { agent, cache }
    }

    /// Cache key: `guzik/{BOOK}-{chapter}.json` under the commentary cache root.
    pub fn cache_key(book_id: &str, chapter: u16) -> String {
        format!("guzik/{}-{}.json", normalize_book_id(book_id), chapter)
    }

    pub fn cached(&self, book_id: &str, chapter: u16) -> Option<ChapterCommentary> {
        let raw = self.cache.get(&Self::cache_key(book_id, chapter))?;
        serde_json::from_str::<ChapterCommentary>(&raw)
            .ok()
            .filter(|c| !c.is_empty())
    }
}

impl CommentaryProvider for EnduringWordProvider {
    fn fetch_chapter(&self, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        let url = chapter_url(book_id, chapter)
            .ok_or(FetchError::NotFound)
            .with_context(|| format!("unknown book '{book_id}' for Enduring Word"))?;
        if let Some(c) = self.cached(book_id, chapter) {
            return Ok(c);
        }
        let html = http_get_string(&self.agent, &url)?;
        let commentary = chapter_from_html(&html, book_id, chapter);
        if commentary.is_empty() {
            bail!("no commentary content found at {url}");
        }
        if let Ok(json) = serde_json::to_string(&commentary) {
            let _ = self.cache.put(&Self::cache_key(book_id, chapter), &json);
        }
        Ok(commentary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_66_books_map_to_slugs() {
        assert_eq!(BOOK_SLUGS.len(), 66);
        let mut ids = std::collections::HashSet::new();
        let mut slugs = std::collections::HashSet::new();
        for (id, slug) in BOOK_SLUGS {
            assert!(ids.insert(id), "duplicate id {id}");
            assert!(slugs.insert(slug), "duplicate slug {slug}");
            assert_eq!(book_slug(id), Some(slug));
            assert_eq!(book_slug(&id.to_ascii_lowercase()), Some(slug));
            assert_eq!(
                chapter_url(id, 1).unwrap(),
                format!("https://enduringword.com/bible-commentary/{slug}-1/")
            );
            assert!(slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        }
    }

    #[test]
    fn specific_slugs() {
        let cases = [
            ("gen", 1, "genesis-1"),
            ("1co", 1, "1-corinthians-1"),
            ("psa", 23, "psalm-23"),
            ("sng", 1, "song-of-solomon-1"),
            ("JHN", 3, "john-3"),
            ("1sa", 17, "1-samuel-17"),
            ("2ki", 5, "2-kings-5"),
            ("1ch", 1, "1-chronicles-1"),
            ("ezk", 37, "ezekiel-37"),
            ("jol", 2, "joel-2"),
            ("nam", 1, "nahum-1"),
            ("mrk", 16, "mark-16"),
            ("php", 4, "philippians-4"),
            ("1th", 4, "1-thessalonians-4"),
            ("phm", 1, "philemon-1"),
            ("jas", 1, "james-1"),
            ("1jn", 4, "1-john-4"),
            ("3jn", 1, "3-john-1"),
            ("jud", 1, "jude-1"),
            ("rev", 22, "revelation-22"),
        ];
        for (id, ch, expected) in cases {
            assert_eq!(chapter_slug(id, ch).as_deref(), Some(expected), "{id}");
        }
        assert_eq!(book_slug(" Rom "), Some("romans"));
        assert_eq!(book_slug("XYZ"), None);
        assert_eq!(chapter_slug("gen", 0), None);
        assert_eq!(chapter_url("xyz", 1), None);
    }

    #[test]
    fn entity_decoding() {
        assert_eq!(decode_entities("A &amp; B"), "A & B");
        assert_eq!(decode_entities("&quot;hi&quot;"), "\"hi\"");
        assert_eq!(decode_entities("God&#8217;s"), "God\u{2019}s");
        assert_eq!(decode_entities("God&#x2019;s"), "God\u{2019}s");
        assert_eq!(decode_entities("&ldquo;Word&rdquo;"), "\u{201c}Word\u{201d}");
        assert_eq!(decode_entities("1&ndash;5 &mdash; x"), "1\u{2013}5 \u{2014} x");
        assert_eq!(decode_entities("&lt;p&gt;"), "<p>");
        assert_eq!(decode_entities("&#039;"), "'");
        assert_eq!(decode_entities("&#146;"), "\u{2019}");
        assert_eq!(decode_entities("a&nbsp;b"), "a\u{a0}b");
        // Unknown / malformed entities are preserved.
        assert_eq!(decode_entities("&bogus; & AT&T &#xZZ;"), "&bogus; & AT&T &#xZZ;");
        assert_eq!(decode_entities("&amp"), "&amp");
        assert_eq!(decode_entities("&#0;"), "&#0;");
    }

    #[test]
    fn tokenizer_handles_comments_scripts_and_quotes() {
        let html = r#"<p class="a>b">x<!-- <p>no</p> --><script>if (a<b) {"</p>"}</script>y</p>"#;
        let tokens = tokenize(html);
        let texts: Vec<&str> = tokens
            .iter()
            .filter_map(|t| match t {
                Token::Text(s) => Some(*s),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["x", "y"]);
        assert_eq!(attr_value(r#" class="a>b" id='z'"#, "class"), Some("a>b"));
        assert_eq!(attr_value(r#" class="a>b" id='z'"#, "id"), Some("z"));
        assert_eq!(attr_value(r#" data-id="q""#, "id"), None);
    }

    /// Trimmed-down copy of the real page structure (markup only, placeholder text).
    const SAMPLE_PAGE: &str = r#"<!DOCTYPE html><html><head><title>John 1</title>
<style>.entry-content{color:red}</style><script>var x = "<h4>(1-2) fake</h4>";</script></head>
<body><nav><ul><li>Home</li></ul></nav>
<article id="post-992" class="entry content-bg single-entry">
<div class="entry-content-wrap"><div class="entry-content single-content">
  <h1>John 1 &#8211; The Word and the Witness</h1>
  <section class="ewcm" id="ewcm"><div class="ewcm-head"><h2 class="ewcm-heading">Listen or watch</h2></div>
    <ol><li class="ewcm-item">Audio item</li></ol></section>
  <div class="ew-summary-card"><button>AI Summary</button><div class="ew-summary-body" hidden>
    <h4 class="ew-summary-heading">Summary</h4><p class="ew-summary-text">Generated summary.</p></div></div>
  <h3>A. John: The fourth Gospel.</h3>
  <h4 id="section-1">1. The Gospel of John is the fourth gospel.</h4>
  <p>a. Intro paragraph with &ldquo;quotes&rdquo; &amp; an <em>emphasis</em>.</p>
  <h3>B. Prologue to the Gospel of John.</h3>
  <h4 id="section-5">1. (1-2) The pre-existence of the <strong>Word</strong> (<em>Logos</em>).</h4>
  <p><strong>In the beginning was the Word</strong>: first note.</p>
  <p style="padding-left: 30px;">i. Second note&nbsp;on verse 1.</p>
  <blockquote><p>A quoted line.</p></blockquote>
  <h4 id="section-6">2. Tangential note on the same passage.</h4>
  <p>Tangent body.</p>
  <h4 id="section-10">6. (14) The Word became flesh.</h4>
  <ul><li>First point</li><li>Second<br>point</li></ul>
  <p>1. (15-18) Bearing witness to God&#8217;s new order.</p>
  <p>Lead-in body.</p>
  <h3>C. The testimony of John the Baptist.</h3>
  <h4>Verses 19-22: Religious leaders question John.</h4>
  <p>Questioning body.</p>
  <p><em>&copy;1996&ndash;present The </em><em>Enduring Word</em><em> Bible Commentary by David Guzik</em></p>
  <aside class="ew-xref"><section><h2 class="ew-xref-title">Related Commentary</h2><p>xref</p></section></aside>
</div><!-- .entry-content --></div></article>
<footer><p>Footer text</p></footer></body></html>"#;

    #[test]
    fn parses_sample_page_into_sections() {
        let sections = parse_enduring_word_html(SAMPLE_PAGE);
        let headings: Vec<Option<&str>> = sections.iter().map(|s| s.heading.as_deref()).collect();
        assert_eq!(
            headings,
            vec![
                Some("1. The Gospel of John is the fourth gospel."),
                Some("1. (1-2) The pre-existence of the Word (Logos)."),
                Some("2. Tangential note on the same passage."),
                Some("6. (14) The Word became flesh."),
                Some("1. (15-18) Bearing witness to God\u{2019}s new order."),
                Some("Verses 19-22: Religious leaders question John."),
            ]
        );

        assert!(sections[0].is_general());
        assert_eq!(
            sections[0].paragraphs,
            vec!["a. Intro paragraph with \u{201c}quotes\u{201d} & an emphasis."]
        );
        assert_eq!(sections[1].verse_range(), Some((1, 2)));
        assert_eq!(
            sections[1].paragraphs,
            vec![
                "In the beginning was the Word: first note.",
                "i. Second note on verse 1.",
                "A quoted line.",
            ]
        );
        assert_eq!(sections[2].verse_range(), Some((1, 2)), "inherits group range");
        assert_eq!(sections[3].verse_range(), Some((14, 14)));
        assert_eq!(sections[3].paragraphs, vec!["First point", "Second point"]);
        assert_eq!(sections[4].verse_range(), Some((15, 18)));
        assert_eq!(sections[4].paragraphs, vec!["Lead-in body."]);
        assert_eq!(sections[5].verse_range(), Some((19, 22)));

        // No chrome leaked in.
        let all: String = sections
            .iter()
            .flat_map(|s| s.paragraphs.iter().cloned().chain(s.heading.clone()))
            .collect::<Vec<_>>()
            .join("\n");
        for leaked in [
            "Audio item",
            "Generated summary",
            "Listen or watch",
            "xref",
            "Footer",
            "Home",
            "fake",
            "Enduring Word Bible Commentary by",
        ] {
            assert!(!all.contains(leaked), "leaked: {leaked}");
        }
    }

    #[test]
    fn sample_page_verse_lookup() {
        let c = chapter_from_html(SAMPLE_PAGE, "jhn", 1);
        assert_eq!(c.source_id, GUZIK_SOURCE_ID);
        assert!(c.attribution.contains("David Guzik"));
        assert_eq!(
            c.source_url.as_deref(),
            Some("https://enduringword.com/bible-commentary/john-1/")
        );
        assert_eq!(c.book_id, "JHN");
        assert_eq!(c.for_verse(1).len(), 2);
        assert_eq!(c.for_verse(14).len(), 1);
        assert_eq!(c.for_verse_range(13, 15).len(), 2);
        // Verse with no specific section falls back to the intro.
        let general = c.for_verse(40);
        assert_eq!(general.len(), 1);
        assert!(general[0].is_general());
        assert_eq!(parse_title(SAMPLE_PAGE).as_deref(), Some("John 1 \u{2013} The Word and the Witness"));
    }

    #[test]
    fn content_without_article_wrapper() {
        let html = "<html><body><h4>(3-4) Heading</h4><p>Body &amp; more</p></body></html>";
        let sections = parse_enduring_word_html(html);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].verse_range(), Some((3, 4)));
        assert_eq!(sections[0].paragraphs, vec!["Body & more"]);
        assert!(parse_enduring_word_html("").is_empty());
        assert!(parse_enduring_word_html("<p>unterminated <b").len() <= 1);
    }

    #[test]
    fn provider_serves_from_cache_without_network() {
        let root = std::env::temp_dir().join(format!(
            "bible-app-guzik-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache = CommentaryCache::new(&root);
        let c = chapter_from_html(SAMPLE_PAGE, "JHN", 1);
        cache
            .put(
                &EnduringWordProvider::cache_key("jhn", 1),
                &serde_json::to_string(&c).unwrap(),
            )
            .unwrap();
        assert!(cache.path_for(&EnduringWordProvider::cache_key("jhn", 1)).ends_with("guzik/JHN-1.json"));
        let p = EnduringWordProvider::new(super::super::http_agent(), cache);
        assert_eq!(p.fetch_chapter("JHN", 1).unwrap(), c);
        assert!(p.fetch_chapter("XYZ", 1).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Live network checks. Run manually with `cargo test -- --ignored live_`.
#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore = "requires network access to enduringword.com"]
    fn live_fetch_parses_real_pages() {
        let agent = super::super::http_agent();
        for (book, chapter, verse) in [("JHN", 1, 14), ("PSA", 23, 4), ("GEN", 1, 1)] {
            let url = chapter_url(book, chapter).unwrap();
            let html = http_get_string(&agent, &url).unwrap();
            let c = chapter_from_html(&html, book, chapter);
            assert!(c.sections.len() >= 3, "{url}: {} sections", c.sections.len());
            assert!(!c.for_verse(verse).is_empty());
            assert!(c.for_verse(verse).iter().any(|s| !s.is_general()), "{url} v{verse}");
            for s in &c.sections {
                for p in &s.paragraphs {
                    assert!(!p.contains("&#") && !p.contains("&amp;"), "undecoded: {p}");
                    assert!(!p.contains('<'), "markup leaked: {p}");
                }
            }
        }
    }
}
