use crate::models::{Book, Chapter, Testament, TranslationInfo, Verse};

/// Abstraction over Bible text storage.
///
/// Future features (SQLite storage, JSON/USFM/OSIS importers, multiple
/// translations, full-text search) can implement or extend this trait.
pub trait BibleRepository: Send + Sync {
    fn translation(&self) -> &TranslationInfo;
    fn books(&self) -> &[Book];
    fn chapter(&self, book_id: &str, chapter: u16) -> Option<Chapter>;

    fn book_by_id(&self, book_id: &str) -> Option<&Book> {
        self.books().iter().find(|b| b.id == book_id)
    }
}

/// Built-in sample KJV repository so the app is immediately runnable and testable.
pub struct SampleBibleRepository {
    translation: TranslationInfo,
    books: Vec<Book>,
    chapters: Vec<Chapter>,
}

impl SampleBibleRepository {
    pub fn new() -> Self {
        let translation = TranslationInfo {
            id: "eng_kjv".into(),
            code: "KJV".into(),
            name: "King James Version (Sample)".into(),
            language: "eng".into(),
            language_name: "English".into(),
        };

        let books = vec![
            Book {
                id: "gen".into(),
                name: "Genesis".into(),
                abbrev: "Gen".into(),
                testament: Testament::Old,
                chapter_count: 1,
            },
            Book {
                id: "psa".into(),
                name: "Psalms".into(),
                abbrev: "Ps".into(),
                testament: Testament::Old,
                chapter_count: 1,
            },
            Book {
                id: "jhn".into(),
                name: "John".into(),
                abbrev: "John".into(),
                testament: Testament::New,
                chapter_count: 1,
            },
            Book {
                id: "rom".into(),
                name: "Romans".into(),
                abbrev: "Rom".into(),
                testament: Testament::New,
                chapter_count: 1,
            },
        ];

        let chapters = vec![
            Chapter {
                book_id: "gen".into(),
                book_name: "Genesis".into(),
                number: 1,
                subtitle: None,
                verses: vec![
                    Verse {
                        number: 1,
                        text: "In the beginning God created the heaven and the earth.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 2,
                        text: "And the earth was without form, and void; and darkness was upon the face of the deep. And the Spirit of God moved upon the face of the waters.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 3,
                        text: "And God said, Let there be light: and there was light.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 4,
                        text: "And God saw the light, that it was good: and God divided the light from the darkness.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 5,
                        text: "And God called the light Day, and the darkness he called Night. And the evening and the morning were the first day.".into(),
                        ..Default::default()
                    },
                ],
            },
            Chapter {
                book_id: "psa".into(),
                book_name: "Psalms".into(),
                number: 1,
                subtitle: None,
                verses: vec![
                    Verse {
                        number: 1,
                        text: "Blessed is the man that walketh not in the counsel of the ungodly, nor standeth in the way of sinners, nor sitteth in the seat of the scornful.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 2,
                        text: "But his delight is in the law of the LORD; and in his law doth he meditate day and night.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 3,
                        text: "And he shall be like a tree planted by the rivers of water, that bringeth forth his fruit in his season; his leaf also shall not wither; and whatsoever he doeth shall prosper.".into(),
                        ..Default::default()
                    },
                ],
            },
            Chapter {
                book_id: "jhn".into(),
                book_name: "John".into(),
                number: 1,
                subtitle: None,
                verses: vec![
                    Verse {
                        number: 1,
                        text: "In the beginning was the Word, and the Word was with God, and the Word was God.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 2,
                        text: "The same was in the beginning with God.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 3,
                        text: "All things were made by him; and without him was not any thing made that was made.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 4,
                        text: "In him was life; and the life was the light of men.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 5,
                        text: "And the light shineth in darkness; and the darkness comprehended it not.".into(),
                        ..Default::default()
                    },
                ],
            },
            Chapter {
                book_id: "rom".into(),
                book_name: "Romans".into(),
                number: 1,
                subtitle: None,
                verses: vec![
                    Verse {
                        number: 16,
                        text: "For I am not ashamed of the gospel of Christ: for it is the power of God unto salvation to every one that believeth; to the Jew first, and also to the Greek.".into(),
                        ..Default::default()
                    },
                    Verse {
                        number: 17,
                        text: "For therein is the righteousness of God revealed from faith to faith: as it is written, The just shall live by faith.".into(),
                        ..Default::default()
                    },
                ],
            },
        ];

        Self {
            translation,
            books,
            chapters,
        }
    }
}

impl Default for SampleBibleRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl BibleRepository for SampleBibleRepository {
    fn translation(&self) -> &TranslationInfo {
        &self.translation
    }

    fn books(&self) -> &[Book] {
        &self.books
    }

    fn chapter(&self, book_id: &str, chapter: u16) -> Option<Chapter> {
        self.chapters
            .iter()
            .find(|c| c.book_id == book_id && c.number == chapter)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_repository_loads_books_and_chapters() {
        let repo = SampleBibleRepository::new();
        assert_eq!(repo.translation().code, "KJV");
        assert!(!repo.books().is_empty());

        let gen1 = repo.chapter("gen", 1).expect("Genesis 1 should exist");
        assert_eq!(gen1.book_name, "Genesis");
        assert_eq!(gen1.verses.len(), 5);
        assert!(gen1.verses[0].text.starts_with("In the beginning"));
    }
}
