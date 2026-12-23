use serde::{Deserialize, Serialize};
use std::fmt;

/// Old Testament, Deuterocanon, or New Testament classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Testament {
    Old,
    Deuterocanon,
    New,
}

impl fmt::Display for Testament {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Testament::Old => write!(f, "Old Testament"),
            Testament::Deuterocanon => write!(f, "Deuterocanon"),
            Testament::New => write!(f, "New Testament"),
        }
    }
}

/// Top-level application tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AppTab {
    Vespers,
    #[default]
    Read,
    Memorize,
    /// Only a phone has these as tabs. A wide window shows them in a dialog and
    /// in the sidebar.
    Search,
    Places,
}

impl AppTab {
    pub fn label(self) -> &'static str {
        match self {
            AppTab::Vespers => "Vespers",
            AppTab::Read => "Read",
            AppTab::Memorize => "Memorize",
            AppTab::Search => "Search",
            AppTab::Places => "Places",
        }
    }
}

/// Canonical ISO 639-3 / short language tag helper for multilingual Bible & memorization.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LanguageCode(pub String);

impl LanguageCode {
    pub fn english() -> Self {
        Self("eng".into())
    }

    pub fn german() -> Self {
        Self("deu".into())
    }

    pub fn latin() -> Self {
        Self("lat".into())
    }

    pub fn badge(&self) -> String {
        match self.0.to_lowercase().as_str() {
            "eng" | "en" => "EN".into(),
            "deu" | "de" => "DE".into(),
            "lat" | "la" => "LA".into(),
            other => other.chars().take(3).collect::<String>().to_uppercase(),
        }
    }

    pub fn display_name(&self) -> String {
        match self.0.to_lowercase().as_str() {
            "eng" | "en" => "English".into(),
            "deu" | "de" => "Deutsch".into(),
            "lat" | "la" => "Latina".into(),
            other => other.to_uppercase(),
        }
    }
}

impl fmt::Display for LanguageCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Metadata for a single book of the Bible.
/// `id` uses canonical 3-letter USFM book codes (e.g. "GEN", "PSA", "JHN", "ROM")
/// or lowercase equivalents normalized via helpers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub abbrev: String,
    pub testament: Testament,
    pub chapter_count: u16,
}

/// A single verse within a chapter. `text` is the plain reading text; the
/// other fields describe how it is set on the page, as byte offsets into it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verse {
    pub number: u16,
    pub text: String,
    /// Whether this verse opens a new paragraph.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraph: bool,
    /// Where each line of poetry starts, and how deeply it is indented (1 = none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<(usize, u8)>,
    /// Words spoken by Jesus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub red: Vec<(usize, usize)>,
}

/// A full chapter loaded for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub book_id: String,
    pub book_name: String,
    pub number: u16,
    /// Ancient title of a psalm, such as "A Psalm of David".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub verses: Vec<Verse>,
}

/// A canonical reference to a chapter, single verse, or verse range.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PassageRef {
    pub book_id: String,
    pub chapter: u16,
    pub verse: Option<u16>,
    #[serde(default)]
    pub verse_end: Option<u16>,
}

impl PassageRef {
    pub fn chapter(book_id: impl Into<String>, chapter: u16) -> Self {
        Self {
            book_id: book_id.into(),
            chapter,
            verse: None,
            verse_end: None,
        }
    }

    pub fn verse(book_id: impl Into<String>, chapter: u16, verse: u16) -> Self {
        Self {
            book_id: book_id.into(),
            chapter,
            verse: Some(verse),
            verse_end: None,
        }
    }

    pub fn verse_range(book_id: impl Into<String>, chapter: u16, start: u16, end: u16) -> Self {
        let (s, e) = if start <= end { (start, end) } else { (end, start) };
        Self {
            book_id: book_id.into(),
            chapter,
            verse: Some(s),
            verse_end: if s == e { None } else { Some(e) },
        }
    }

    /// Canonical key string for storage (e.g. `GEN:1:1` or `JHN:3:16-17`).
    pub fn storage_key(&self) -> String {
        let book = self.book_id.to_uppercase();
        match (self.verse, self.verse_end) {
            (Some(s), Some(e)) if e > s => format!("{book}:{}:{s}-{e}", self.chapter),
            (Some(s), _) => format!("{book}:{}:{s}", self.chapter),
            (None, _) => format!("{book}:{}", self.chapter),
        }
    }

    /// Returns the inclusive (start, end) verse range if a verse is selected.
    pub fn selected_range(&self) -> Option<(u16, u16)> {
        self.verse.map(|s| (s, self.verse_end.unwrap_or(s).max(s)))
    }
}

/// Metadata for an available Bible translation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationInfo {
    /// Upstream or local ID (e.g. "BSB", "ENGWEBP", "deu_l12", "lat_clv").
    pub id: String,
    /// Short display code (e.g. "BSB", "KJV", "L12", "CLV").
    pub code: String,
    /// Full human-readable name.
    pub name: String,
    /// ISO 639-3 language code (e.g. "eng", "deu", "lat").
    pub language: String,
    /// Native or English language display name.
    #[serde(default)]
    pub language_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passage_ref_constructors_and_keys() {
        let ch = PassageRef::chapter("gen", 1);
        assert_eq!(ch.storage_key(), "GEN:1");

        let v = PassageRef::verse("jhn", 3, 16);
        assert_eq!(v.storage_key(), "JHN:3:16");
        assert_eq!(v.selected_range(), Some((3_u16.min(16).max(16), 16)));

        let r = PassageRef::verse_range("rom", 8, 28, 30);
        assert_eq!(r.storage_key(), "ROM:8:28-30");
        assert_eq!(r.selected_range(), Some((28, 30)));
    }

    #[test]
    fn language_code_badges() {
        assert_eq!(LanguageCode::english().badge(), "EN");
        assert_eq!(LanguageCode::german().badge(), "DE");
        assert_eq!(LanguageCode::latin().badge(), "LA");
    }
}
