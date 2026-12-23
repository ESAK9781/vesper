//! The library of traditional prayers that comes with the app, and helpers for
//! adding prayers and verses to the deck.
//!
//! The texts are in `data/prayers/library.txt`; all are in the public domain
//! and copied from the sources named there and in `data/LICENSES.md`. The file
//! is plain text, read when it is first needed:
//!
//! ```text
//! %source | Name of a source
//!
//! # id | tradition | categories | other names; first words; ...
//! == language | Title | Subtitle | source
//! The text. A single line break is a line of verse, an empty line parts
//! paragraphs, petitions or stanzas.
//! ```

use super::stages::fold_char;
use super::{Deck, DeckError, MemoryItem, MemoryItemKey, normalize_language};
use crate::models::{LanguageCode, PassageRef};
use chrono::{DateTime, Utc};
use std::sync::LazyLock;

/// A prayer shipped with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinPrayer {
    /// Canonical id shared by all languages (e.g. `lords-prayer`).
    pub id: &'static str,
    /// ISO 639-3 code: `eng`, `deu`, `lat` or `grc`.
    pub language: &'static str,
    pub title: &'static str,
    /// Who wrote it, or what it belongs to.
    pub subtitle: &'static str,
    pub text: &'static str,
    /// The part of the Church it comes from, such as `Anglican`.
    pub tradition: &'static str,
    /// Keys of [`CATEGORIES`], separated by spaces.
    pub categories: &'static str,
    /// Other names and first words to find it by, separated by `;`.
    pub names: &'static str,
    /// The book the text was copied from.
    pub source: &'static str,
}

/// What prayers can be looked through by: a key and its name.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("known", "Best known"),
    ("morning", "Morning"),
    ("evening", "Evening"),
    ("meals", "At meals"),
    ("praise", "Praise and thanks"),
    ("repentance", "Repentance"),
    ("trust", "Faith and love"),
    ("guidance", "Guidance"),
    ("comfort", "In trouble"),
    ("work", "Work and study"),
    ("home", "Home and travel"),
    ("peace", "Peace and nation"),
    ("church", "The Church"),
    ("departed", "The departed"),
    ("creeds", "Creeds"),
    ("canticles", "Canticles and psalms"),
    ("hymns", "Hymns"),
    ("spirit", "Holy Spirit"),
    ("communion", "Communion"),
    ("saints", "Mary and the saints"),
    ("seasons", "Through the year"),
];

impl BuiltinPrayer {
    pub fn language_code(&self) -> LanguageCode {
        LanguageCode(self.language.to_string())
    }

    pub fn key(&self) -> MemoryItemKey {
        MemoryItemKey::prayer(self.id, self.language_code())
    }

    pub fn is_in(&self, category: &str) -> bool {
        self.categories.split(' ').any(|c| c == category)
    }

    pub fn to_item(&self, now: DateTime<Utc>) -> MemoryItem {
        MemoryItem::new(self.key(), self.title, self.subtitle, self.text, now)
    }
}

static LIBRARY: LazyLock<Vec<BuiltinPrayer>> =
    LazyLock::new(|| read_library(include_str!("../../data/prayers/library.txt")));

/// Puts nothing on the heap but the list itself: every field is a piece of `data`.
fn read_library(data: &'static str) -> Vec<BuiltinPrayer> {
    fn fields<const N: usize>(line: &'static str) -> [&'static str; N] {
        let mut parts = line.split('|').map(str::trim);
        std::array::from_fn(|_| parts.next().unwrap_or_default())
    }
    let mut blocks = data.split("\n# ");
    let sources: Vec<[&str; 2]> = blocks
        .next()
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix('%'))
        .map(fields)
        .collect();
    let mut library = Vec::new();
    for block in blocks {
        let mut versions = block.split("\n== ");
        let [id, tradition, categories, names] = fields(versions.next().unwrap_or_default());
        for version in versions {
            let (head, text) = version.split_once('\n').unwrap_or_default();
            let [language, title, subtitle, source] = fields(head);
            let source = sources.iter().find(|s| s[0] == source).map_or("", |s| s[1]);
            library.push(BuiltinPrayer {
                id,
                language,
                title,
                subtitle,
                text: text.trim(),
                tradition,
                categories,
                names,
                source,
            });
        }
    }
    library
}

/// Every built-in prayer. The versions of one prayer stand together, in the
/// order `eng`, `deu`, `lat`, `grc`; the best known prayers come first.
pub fn builtin_prayers() -> &'static [BuiltinPrayer] {
    &LIBRARY
}

/// The few everybody knows, where all of the library would be too much.
pub fn common_prayers() -> &'static [BuiltinPrayer] {
    let end = LIBRARY.iter().rposition(|p| p.id == "psalm-23").map_or(0, |i| i + 1);
    &LIBRARY[..end]
}

/// Look up a built-in prayer by canonical id and language (`en`/`eng`, ...).
pub fn find_prayer(id: &str, language: &LanguageCode) -> Option<&'static BuiltinPrayer> {
    let lang = normalize_language(language);
    LIBRARY.iter().find(|p| p.id == id && p.language == lang.0)
}

/// All built-in prayers available in one language.
pub fn prayers_for_language(language: &LanguageCode) -> impl Iterator<Item = &'static BuiltinPrayer> {
    let lang = normalize_language(language);
    LIBRARY.iter().filter(move |p| p.language == lang.0)
}

/// Distinct canonical prayer ids, in library order.
pub fn prayer_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = LIBRARY.iter().map(|p| p.id).collect();
    ids.dedup();
    ids
}

/// Words as they are compared: small letters without accents, one space before
/// each. Latin `j` is an `i`, and German `ß` is `ss`.
fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    let mut within = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if !within {
                out.push(' ');
            }
            match fold_char(c) {
                _ if c == 'ß' => out.push_str("ss"),
                'j' => out.push('i'),
                c => out.push(c),
            }
            within = true;
        } else if !matches!(c, '\'' | '’') {
            within = false;
        }
    }
    out
}

/// What there is to find of a prayer, folded.
struct Findable {
    title: String,
    names: Vec<String>,
    /// Author, tradition and categories.
    about: String,
    text: String,
}

static FINDABLE: LazyLock<Vec<Findable>> = LazyLock::new(|| {
    let findable = |p: &BuiltinPrayer| {
        let categories = CATEGORIES.iter().filter(|(key, _)| p.is_in(key)).map(|(_, name)| *name);
        Findable {
            title: folded(p.title),
            names: p.names.split(';').map(folded).filter(|n| !n.is_empty()).collect(),
            about: folded(&format!(
                "{} {} {}",
                p.subtitle,
                p.tradition,
                categories.collect::<Vec<_>>().join(" ")
            )),
            text: folded(p.text),
        }
    };
    LIBRARY.iter().map(findable).collect()
});

impl Findable {
    /// How well this answers `query`, 0 being best.
    fn rank(&self, query: &str, by_name: bool) -> Option<u8> {
        let names: &[String] = if by_name { &self.names } else { &[] };
        let all_words = |with_text: bool| {
            query.split_inclusive(' ').map(str::trim).filter(|w| !w.is_empty()).all(|word| {
                let word = format!(" {word}");
                self.title.contains(&word)
                    || self.about.contains(&word)
                    || names.iter().any(|n| n.contains(&word))
                    || with_text && self.text.contains(&word)
            })
        };
        if self.title == query || names.iter().any(|n| n == query) {
            Some(0)
        } else if self.title.starts_with(query) || names.iter().any(|n| n.starts_with(query)) {
            Some(1)
        } else if self.title.contains(query) {
            Some(2)
        } else if self.text.starts_with(query) {
            Some(3)
        } else if all_words(false) {
            Some(4)
        } else if self.text.contains(query) {
            Some(5)
        } else {
            all_words(true).then_some(6)
        }
    }
}

/// Prayers in `language`, of one category if any is given, that answer the
/// words looked for, best first. Versions in other languages follow those they
/// match as well as; without words there are none.
pub fn search_prayers(
    query: &str,
    language: &str,
    category: Option<&str>,
) -> Vec<&'static BuiltinPrayer> {
    let query = folded(query);
    let wanted = |p: &BuiltinPrayer| category.is_none_or(|c| p.is_in(c));
    if query.is_empty() {
        return LIBRARY.iter().filter(|p| p.language == language && wanted(p)).collect();
    }
    let mut found = Vec::new();
    let mut findable = FINDABLE.iter();
    for versions in LIBRARY.chunk_by(|a, b| a.id == b.id) {
        let has_own = versions.iter().any(|p| p.language == language);
        for (prayer, findable) in versions.iter().zip(findable.by_ref()) {
            let own = prayer.language == language;
            // The other names belong to all versions, and need only find one.
            let rank = findable.rank(&query, own || !has_own);
            if let Some(rank) = rank.filter(|_| wanted(prayer)) {
                found.push((rank, !own, prayer));
            }
        }
    }
    found.sort_by_key(|&(rank, foreign, _)| (rank, foreign));
    found.into_iter().map(|(_, _, prayer)| prayer).collect()
}

/// Add a built-in prayer (in one specific language) to the deck.
pub fn add_prayer_to_deck(
    deck: &mut Deck,
    id: &str,
    language: &LanguageCode,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    let prayer = find_prayer(id, language).ok_or_else(|| DeckError::UnknownPrayer {
        id: id.to_string(),
        language: normalize_language(language),
    })?;
    deck.add(prayer.to_item(now))
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let f = super::stages::fold_char(c);
        if f.is_ascii_alphanumeric() {
            out.push(f);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "prayer".into() } else { out }
}

/// Add a user-written prayer. Its canonical id is `custom-<slug>`, suffixed
/// with a number if needed to stay unique within that language.
pub fn add_custom_prayer(
    deck: &mut Deck,
    title: &str,
    subtitle: &str,
    text: &str,
    language: &LanguageCode,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    if title.trim().is_empty() || text.trim().is_empty() {
        return Err(DeckError::EmptyText);
    }
    let base = format!("custom-{}", slugify(title));
    let mut id = base.clone();
    let mut n = 2;
    while deck.contains(&MemoryItemKey::prayer(id.clone(), language.clone())) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let key = MemoryItemKey::prayer(id, language.clone());
    deck.add(MemoryItem::new(key, title.trim(), subtitle.trim(), text.trim(), now))
}

/// Add a Bible verse or range in a given language/translation to the deck.
pub fn add_verse_to_deck(
    deck: &mut Deck,
    reference: &PassageRef,
    display_title: impl Into<String>,
    translation_code: impl Into<String>,
    language: &LanguageCode,
    text: impl Into<String>,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    let text = text.into();
    let translation_code = translation_code.into();
    let key = MemoryItemKey::verse(reference, language.clone()).in_edition(&translation_code);
    deck.add(MemoryItem::new(
        key,
        display_title,
        translation_code,
        text.trim(),
        now,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::LearningStage;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap()
    }

    #[test]
    fn library_has_expected_titles_in_all_languages() {
        let expect = [
            ("lords-prayer", "eng", "The Lord's Prayer"),
            ("lords-prayer", "deu", "Vaterunser"),
            ("lords-prayer", "lat", "Pater Noster"),
            ("apostles-creed", "eng", "Apostles' Creed"),
            ("apostles-creed", "deu", "Apostolisches Glaubensbekenntnis"),
            ("apostles-creed", "lat", "Symbolum Apostolorum"),
            ("glory-be", "eng", "Glory Be"),
            ("glory-be", "deu", "Ehre sei dem Vater"),
            ("glory-be", "lat", "Gloria Patri"),
            ("psalm-23", "eng", "Psalm 23"),
            ("psalm-23", "deu", "Psalm 23 (Luther)"),
            ("psalm-23", "lat", "Psalmus 22 (Vulgate)"),
            ("nicene-creed", "eng", "Nicene Creed"),
            ("nicene-creed", "deu", "Nicänisches Glaubensbekenntnis"),
            ("nicene-creed", "lat", "Symbolum Nicaenum"),
            ("st-francis", "eng", "Prayer of St. Francis"),
            ("st-francis", "deu", "Gebet des heiligen Franziskus"),
        ];
        for (id, lang, title) in expect {
            let p = find_prayer(id, &LanguageCode(lang.into()))
                .unwrap_or_else(|| panic!("missing {id}/{lang}"));
            assert_eq!(p.title, title);
            assert!(p.text.split_whitespace().count() >= 15, "{id}/{lang} too short");
            assert!(!p.subtitle.is_empty());
        }
        assert_eq!(common_prayers().len(), expect.len() + 1, "and the Lord's Prayer in Greek");
        assert_eq!(prayer_ids().len(), 280);
        assert!(prayers_for_language(&LanguageCode("la".into())).count() >= 30);
        assert!(find_prayer("lords-prayer", &LanguageCode("en".into())).is_some());
        assert!(find_prayer("st-francis", &LanguageCode::latin()).is_none());
    }

    #[test]
    fn library_is_well_formed() {
        let mut keys = std::collections::HashSet::new();
        let mut used = std::collections::HashSet::new();
        for p in builtin_prayers() {
            let key = format!("{}::{}", p.id, p.language);
            assert!(keys.insert(key.clone()), "{key} twice");
            assert!(p.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
            assert!(["eng", "deu", "lat", "grc"].contains(&p.language), "{key}");
            for field in [p.title, p.subtitle, p.tradition, p.categories, p.source] {
                assert!(!field.is_empty(), "{key} lacks something");
            }
            assert!(p.text.split_whitespace().count() >= 8, "{key} too short");
            assert!(p.text.ends_with(['.', '!', ';', '?', ')']), "{key} is cut off: {}", p.text);
            assert!(!p.text.contains("\n\n\n") && !p.text.contains("  "), "{key}");
            assert!(!p.text.contains(['[', ']', '_', '|', '*', '\r', '’', '•']), "{key}");
            assert!(!p.text.starts_with(char::is_lowercase), "{key}");
            for category in p.categories.split(' ') {
                assert!(CATEGORIES.iter().any(|(k, _)| *k == category), "{key}: {category}");
                used.insert(category);
            }
        }
        assert_eq!(used.len(), CATEGORIES.len());
        // Versions stand together, or an id would be listed twice.
        let ids = prayer_ids();
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn search_finds_prayers_by_any_name() {
        let first = |query| {
            let p = search_prayers(query, "eng", None)[0];
            (p.id, p.language)
        };
        for (query, id) in [
            ("Our Father", "lords-prayer"),
            ("pater noster", "lords-prayer"),
            ("Paternoster", "lords-prayer"),
            ("hail mary", "hail-mary"),
            ("AVE MARIA", "hail-mary"),
            ("st patrick", "breastplate"),
            ("grace before", "grace-before-meals"),
            ("miserere", "psalm-51"),
            ("gloria patri", "glory-be"),
            ("lighten our dark", "lighten-our-darkness"),
            ("our heart is restless", "augustine-our-heart-is-restless"),
        ] {
            assert_eq!(first(query), (id, "eng"), "{query}");
        }
        // In Latin the Latin comes first, and accents make no difference.
        assert_eq!(search_prayers("Pater noster", "lat", None)[0].language, "lat");
        let greek = search_prayers("πατερ ημων", "eng", None);
        assert_eq!((greek[0].id, greek[0].language), ("lords-prayer", "grc"));
        assert_eq!(search_prayers("Ehre sei dem Vater", "deu", None)[0].id, "glory-be");
        assert_eq!(search_prayers("lässt frieden fahren", "deu", None)[0].id, "nunc-dimittis");
        // What only the Latin has is found from English as well.
        assert_eq!(first("ave maris stella"), ("ave-maris-stella", "lat"));
        // Words from the middle of a text, and those of its author.
        assert!(search_prayers("pilgrim angels", "eng", None).len() < 10);
        assert!(search_prayers("rossetti", "eng", None).iter().any(|p| p.id == "rossetti-shield"));
        assert!(search_prayers("no such words", "eng", None).is_empty());
        assert!(search_prayers("our father", "eng", Some("meals")).iter().all(|p| p.is_in("meals")));
    }

    #[test]
    fn every_category_has_prayers() {
        for (key, name) in CATEGORIES {
            assert!(search_prayers("", "eng", Some(key)).len() >= 3, "{name}");
        }
        let all = search_prayers("", "eng", None);
        assert_eq!(all[0].id, "lords-prayer");
        assert!(all.len() >= 250);
    }

    #[test]
    fn texts_are_authentic_openings() {
        let open = |id, lang: LanguageCode| find_prayer(id, &lang).unwrap().text;
        assert!(open("lords-prayer", LanguageCode::english()).starts_with("Our Father, who art in heaven"));
        assert!(open("lords-prayer", LanguageCode::german()).starts_with("Vater unser"));
        assert!(open("lords-prayer", LanguageCode::latin()).starts_with("Pater noster, qui es in caelis"));
        assert!(open("psalm-23", LanguageCode::latin()).starts_with("Dominus regit me"));
        assert!(open("glory-be", LanguageCode::latin()).starts_with("Gloria Patri"));
        assert!(open("nicene-creed", LanguageCode::latin()).starts_with("Credo in unum Deum"));
    }

    #[test]
    fn add_prayer_unknown_and_duplicate() {
        let mut deck = Deck::new();
        let err = add_prayer_to_deck(&mut deck, "st-francis", &LanguageCode::latin(), now());
        assert!(matches!(err, Err(DeckError::UnknownPrayer { .. })));
        let key = add_prayer_to_deck(&mut deck, "psalm-23", &LanguageCode::german(), now()).unwrap();
        let item = deck.get(&key).unwrap();
        assert_eq!(item.title, "Psalm 23 (Luther)");
        assert_eq!(item.stage(), LearningStage::Read);
        assert_eq!(item.created_at, now());
        assert!(matches!(
            add_prayer_to_deck(&mut deck, "psalm-23", &LanguageCode("de".into()), now()),
            Err(DeckError::AlreadyExists(_))
        ));
    }

    #[test]
    fn custom_prayers_get_unique_ids() {
        let mut deck = Deck::new();
        let a = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "Custom",
            "Müde bin ich, geh zur Ruh, schließe beide Äuglein zu.",
            &LanguageCode::german(),
            now(),
        )
        .unwrap();
        assert_eq!(a.canonical_id, "custom-abendgebet-fur-kinder");
        let b = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "",
            "Another text.",
            &LanguageCode::german(),
            now(),
        )
        .unwrap();
        assert_eq!(b.canonical_id, "custom-abendgebet-fur-kinder-2");
        // Same title in another language keeps the base id.
        let c = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "",
            "Evening prayer.",
            &LanguageCode::english(),
            now(),
        )
        .unwrap();
        assert_eq!(c.canonical_id, "custom-abendgebet-fur-kinder");
        assert_ne!(a, c);
        assert_eq!(
            add_custom_prayer(&mut deck, "  ", "", "x", &LanguageCode::english(), now()),
            Err(DeckError::EmptyText)
        );
    }

    #[test]
    fn verses_are_distinct_per_language() {
        let mut deck = Deck::new();
        let r = PassageRef::verse("jhn", 3, 16);
        let en = add_verse_to_deck(&mut deck, &r, "John 3:16", "BSB", &LanguageCode::english(), "For God so loved the world", now()).unwrap();
        let de = add_verse_to_deck(&mut deck, &r, "Johannes 3:16", "L12", &LanguageCode::german(), "Also hat Gott die Welt geliebt", now()).unwrap();
        assert_eq!(en.canonical_id, "JHN:3:16");
        assert_ne!(en, de);
        assert!(add_verse_to_deck(&mut deck, &r, "John 3:16", "BSB", &LanguageCode::english(), "For God so loved", now()).is_err());
        assert_eq!(deck.get(&de).unwrap().subtitle, "L12");
    }
}
