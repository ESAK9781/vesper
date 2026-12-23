//! Offline starter library compiled into the binary.
//!
//! `data/bundled/starter.json` holds Public Domain / CC0 text for Genesis 1,
//! Psalm 23, Matthew 6 (incl. the Lord's Prayer), John 1, John 3 and
//! Romans 8 in English (BSB, KJV), German (Luther 1912) and Latin
//! (Clementine Vulgate), plus each translation's full book list. It is
//! generated from the HelloAO API by `cargo run --example build_starter`.
//!
//! Note: the Vulgate follows Septuagint psalm numbering, so the Shepherd
//! psalm ("Dominus regit me") is `PSA 22` in `lat_clv`; both 22 and 23 are
//! bundled for Latin.

use std::sync::OnceLock;

use serde::Deserialize;

use super::catalog::{CatalogEntry, Extent};
use super::helloao::normalize_book_id;
use crate::models::{Book, Chapter, Testament, TranslationInfo};

const STARTER_JSON: &str = include_str!("../../data/bundled/starter.json");

/// Default translation used when nothing else is configured (King James Version).
pub const DEFAULT_TRANSLATION_ID: &str = "eng_kjv";

/// One bundled translation: metadata, full book list and starter chapters.
#[derive(Debug, Clone, Deserialize)]
pub struct BundledTranslation {
    pub info: TranslationInfo,
    pub books: Vec<Book>,
    pub chapters: Vec<Chapter>,
}

impl BundledTranslation {
    pub fn chapter(&self, book_id: &str, chapter: u16) -> Option<&Chapter> {
        let id = normalize_book_id(book_id);
        self.chapters
            .iter()
            .find(|c| c.book_id.eq_ignore_ascii_case(&id) && c.number == chapter)
    }
}

#[derive(Debug, Deserialize)]
struct StarterFile {
    translations: Vec<BundledTranslation>,
}

/// All bundled translations (parsed once, lazily).
pub fn bundled_library() -> &'static [BundledTranslation] {
    static LIB: OnceLock<Vec<BundledTranslation>> = OnceLock::new();
    LIB.get_or_init(|| {
        serde_json::from_str::<StarterFile>(STARTER_JSON)
            .map(|mut f| {
                let chapters = f.translations.iter_mut().flat_map(|t| &mut t.chapters);
                chapters.for_each(super::red_letters::mark);
                f.translations
            })
            .unwrap_or_else(|e| {
                debug_assert!(false, "bundled starter.json is invalid: {e}");
                Vec::new()
            })
    })
}

/// Metadata of every bundled translation.
pub fn bundled_translations() -> Vec<TranslationInfo> {
    bundled_library().iter().map(|t| t.info.clone()).collect()
}

/// The bundled translations as they appear among all the others.
pub fn bundled_catalog() -> Vec<CatalogEntry> {
    bundled_translations()
        .into_iter()
        .map(|info| CatalogEntry {
            language: match info.language.as_str() {
                "deu" => "German".into(),
                "lat" => "Latin".into(),
                _ => info.language_name.clone(),
            },
            extent: Extent::Whole,
            deuterocanon: bundled_translation(&info.id).map_or(0, |t| {
                t.books.iter().filter(|b| b.testament == Testament::Deuterocanon).count() as u32
            }),
            info,
        })
        .collect()
}

/// Looks up a bundled translation by id (case-insensitive).
pub fn bundled_translation(translation_id: &str) -> Option<&'static BundledTranslation> {
    bundled_library()
        .iter()
        .find(|t| t.info.id.eq_ignore_ascii_case(translation_id))
}

/// Full book list of a bundled translation.
pub fn bundled_books(translation_id: &str) -> Option<Vec<Book>> {
    bundled_translation(translation_id).map(|t| t.books.clone())
}

/// A bundled starter chapter, if present.
pub fn bundled_chapter(translation_id: &str, book_id: &str, chapter: u16) -> Option<Chapter> {
    bundled_translation(translation_id)?
        .chapter(book_id, chapter)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Testament;

    const STARTERS: &[(&str, u16)] = &[
        ("GEN", 1),
        ("PSA", 23),
        ("MAT", 6),
        ("JHN", 1),
        ("JHN", 3),
        ("ROM", 8),
    ];

    #[test]
    fn bundle_parses_with_all_languages() {
        let ids: Vec<String> = bundled_translations().into_iter().map(|t| t.id).collect();
        for id in ["BSB", "eng_kjv", "deu_l12", "lat_clv"] {
            assert!(ids.iter().any(|i| i == id), "missing bundled {id}");
        }
        let langs: Vec<String> = bundled_translations()
            .into_iter()
            .map(|t| t.language)
            .collect();
        for lang in ["eng", "deu", "lat"] {
            assert!(langs.iter().any(|l| l == lang), "missing language {lang}");
        }
    }

    #[test]
    fn every_bundled_translation_has_all_starter_chapters() {
        for t in bundled_library() {
            for (book, ch) in STARTERS {
                let chapter = t
                    .chapter(book, *ch)
                    .unwrap_or_else(|| panic!("{} missing {book} {ch}", t.info.id));
                assert!(!chapter.verses.is_empty());
                assert!(chapter.verses.iter().all(|v| !v.text.trim().is_empty()));
            }
            assert!(t.books.len() >= 66, "{} book list incomplete", t.info.id);
            let genesis = t.books.iter().find(|b| b.id == "GEN").unwrap();
            assert_eq!(genesis.testament, Testament::Old);
            assert_eq!(genesis.chapter_count, 50);
            let rom = t.books.iter().find(|b| b.id == "ROM").unwrap();
            assert_eq!(rom.testament, Testament::New);
        }
    }

    #[test]
    fn english_starters() {
        let gen1 = bundled_chapter("BSB", "gen", 1).unwrap();
        assert_eq!(gen1.verses.len(), 31);
        assert!(gen1.verses[0].text.starts_with("In the beginning God created"));

        let kjv_mat6 = bundled_chapter("eng_kjv", "MAT", 6).unwrap();
        let v9 = kjv_mat6.verses.iter().find(|v| v.number == 9).unwrap();
        assert!(v9.text.contains("Our Father which art in heaven"));

        let psa23 = bundled_chapter("BSB", "PSA", 23).unwrap();
        assert!(psa23.verses[0].text.contains("The LORD is my shepherd"));

        let jhn3 = bundled_chapter("eng_kjv", "JHN", 3).unwrap();
        let v16 = jhn3.verses.iter().find(|v| v.number == 16).unwrap();
        assert!(v16.text.starts_with("For God so loved the world"));
    }

    #[test]
    fn german_starters() {
        let t = bundled_translation("deu_l12").unwrap();
        assert_eq!(t.info.language, "deu");
        let genesis = t.books.iter().find(|b| b.id == "GEN").unwrap();
        assert_eq!(genesis.name, "1. Mose");

        let mat6 = bundled_chapter("deu_l12", "MAT", 6).unwrap();
        let v9 = mat6.verses.iter().find(|v| v.number == 9).unwrap();
        assert!(v9.text.contains("Unser Vater in dem Himmel"));

        let jhn1 = bundled_chapter("deu_l12", "JHN", 1).unwrap();
        assert!(jhn1.verses[0].text.starts_with("Im Anfang war das Wort"));
    }

    #[test]
    fn latin_starters() {
        let t = bundled_translation("lat_clv").unwrap();
        assert_eq!(t.info.language, "lat");
        let genesis = t.books.iter().find(|b| b.id == "GEN").unwrap();
        assert_eq!(genesis.name, "Genesis", "all-caps names are title-cased");

        let gen1 = bundled_chapter("lat_clv", "GEN", 1).unwrap();
        assert!(gen1.verses[0].text.contains("In principio creavit Deus"));

        let mat6 = bundled_chapter("lat_clv", "MAT", 6).unwrap();
        let v9 = mat6.verses.iter().find(|v| v.number == 9).unwrap();
        assert!(v9.text.contains("Pater noster"));

        // Septuagint numbering: the Shepherd psalm is Psalm 22 in the Vulgate.
        let psa22 = bundled_chapter("lat_clv", "PSA", 22).unwrap();
        assert!(psa22.verses[0].text.contains("Dominus regit me"));

        let rom8 = bundled_chapter("lat_clv", "ROM", 8).unwrap();
        assert_eq!(rom8.verses.len(), 39);
    }

    #[test]
    fn unknown_lookups_return_none() {
        assert!(bundled_translation("nope").is_none());
        assert!(bundled_chapter("BSB", "REV", 22).is_none());
        assert!(bundled_books("nope").is_none());
    }
}
