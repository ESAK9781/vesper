use serde::{Deserialize, Serialize};
use std::fmt;

/// Old or New Testament classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Testament {
    Old,
    New,
}

impl fmt::Display for Testament {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Testament::Old => write!(f, "Old Testament"),
            Testament::New => write!(f, "New Testament"),
        }
    }
}

/// Metadata for a single book of the Bible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub abbrev: String,
    pub testament: Testament,
    pub chapter_count: u16,
}

/// A single verse within a chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verse {
    pub number: u16,
    pub text: String,
}

/// A full chapter loaded for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub book_id: String,
    pub book_name: String,
    pub number: u16,
    pub verses: Vec<Verse>,
}

/// A canonical reference to a chapter or specific verse.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PassageRef {
    pub book_id: String,
    pub chapter: u16,
    pub verse: Option<u16>,
}

impl PassageRef {
    pub fn chapter(book_id: impl Into<String>, chapter: u16) -> Self {
        Self {
            book_id: book_id.into(),
            chapter,
            verse: None,
        }
    }

    pub fn verse(book_id: impl Into<String>, chapter: u16, verse: u16) -> Self {
        Self {
            book_id: book_id.into(),
            chapter,
            verse: Some(verse),
        }
    }
}

/// Metadata for an available Bible translation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationInfo {
    pub code: String,
    pub name: String,
    pub language: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passage_ref_constructors() {
        let ch = PassageRef::chapter("gen", 1);
        assert_eq!(ch.book_id, "gen");
        assert_eq!(ch.chapter, 1);
        assert_eq!(ch.verse, None);

        let v = PassageRef::verse("jhn", 3, 16);
        assert_eq!(v.book_id, "jhn");
        assert_eq!(v.chapter, 3);
        assert_eq!(v.verse, Some(16));
    }
}
