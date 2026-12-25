//! Memorization engine: multilingual deck items, progressive learning stages,
//! SM-2 inspired spaced repetition, daily interleaved sessions, freeplay, the
//! built-in public-domain prayer library, and JSON persistence.
//!
//! Every [`MemoryItem`] is identified by a [`MemoryItemKey`] made of its kind,
//! a canonical id, a language and, for verses, a translation. The same prayer
//! in two languages, or the same verse in two translations, is therefore two
//! completely independent items, each with its own progress, stage and review
//! schedule.

pub mod portions;
pub mod prayers;
pub mod scheduler;
pub mod stages;
pub mod store;

use crate::models::{LanguageCode, PassageRef};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

pub use portions::Portions;
pub use prayers::{
    BuiltinPrayer, add_custom_prayer, add_prayer_to_deck, add_verse_to_deck, builtin_prayers,
    find_prayer,
};
pub use scheduler::{
    ActiveSession, DailyStreak, FreeplayFilter, ReviewOutcome, ReviewRating, ReviewState,
    SessionMode, SessionPlanner,
};
pub use stages::{
    ClozeExercise, FirstLetterExercise, FirstLetterOutcome, Passage, PhraseOrderExercise,
};
pub use store::{MemorizeData, MemorizeStore};

/// What kind of text is being memorized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MemoryKind {
    Verse,
    Prayer,
}

impl MemoryKind {
    pub fn label(&self) -> &'static str {
        match self {
            MemoryKind::Verse => "Verse",
            MemoryKind::Prayer => "Prayer",
        }
    }
}

/// Unique identity of a memorization item.
///
/// `(Prayer, "lords-prayer", "lat")` and `(Prayer, "lords-prayer", "eng")` are
/// distinct keys and therefore distinct items with independent schedules.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemoryItemKey {
    pub kind: MemoryKind,
    /// Prayer id (e.g. `lords-prayer`, `custom-evening-prayer`) or passage
    /// storage key (e.g. `JHN:3:16`).
    pub canonical_id: String,
    pub language: LanguageCode,
    /// Code of the translation a verse is from, such as `KJV`. Empty for prayers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub edition: String,
}

impl MemoryItemKey {
    pub fn new(kind: MemoryKind, canonical_id: impl Into<String>, language: LanguageCode) -> Self {
        Self {
            kind,
            canonical_id: canonical_id.into(),
            language: normalize_language(&language),
            edition: String::new(),
        }
    }

    pub fn in_edition(mut self, code: &str) -> Self {
        self.edition = code.trim().to_string();
        self
    }

    pub fn prayer(canonical_id: impl Into<String>, language: LanguageCode) -> Self {
        Self::new(MemoryKind::Prayer, canonical_id, language)
    }

    pub fn verse(reference: &PassageRef, language: LanguageCode) -> Self {
        Self::new(MemoryKind::Verse, reference.storage_key(), language)
    }

    /// Stable string id, e.g. `prayer/lords-prayer/lat` or `verse/JHN:3:16/eng/KJV`.
    pub fn storage_id(&self) -> String {
        let id = format!(
            "{}/{}/{}",
            self.kind.label().to_lowercase(),
            self.canonical_id,
            self.language.0
        );
        if self.edition.is_empty() { id } else { format!("{id}/{}", self.edition) }
    }

    /// Whether this is a passage that includes the verse.
    pub fn covers_verse(&self, book_id: &str, chapter: u16, verse: u16) -> bool {
        let mut parts = self.canonical_id.split(':');
        self.kind == MemoryKind::Verse
            && parts.next().is_some_and(|book| book.eq_ignore_ascii_case(book_id))
            && parts.next().is_some_and(|c| c.parse() == Ok(chapter))
            && parts.next().is_some_and(|verses| {
                let (start, end) = verses.split_once('-').unwrap_or((verses, verses));
                start.parse().is_ok_and(|s: u16| s <= verse) && end.parse().is_ok_and(|e: u16| verse <= e)
            })
    }

    /// Grouping used for interleaving: the Bible book for verses, the
    /// canonical prayer for prayers (so the same prayer in two languages is
    /// never drilled back-to-back).
    pub fn group(&self) -> String {
        match self.kind {
            MemoryKind::Verse => self
                .canonical_id
                .split(':')
                .next()
                .unwrap_or("")
                .to_uppercase(),
            MemoryKind::Prayer => self.canonical_id.clone(),
        }
    }
}

impl fmt::Display for MemoryItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.storage_id())
    }
}

/// Normalize two-letter / mixed-case language codes onto the canonical
/// three-letter codes used throughout the app (`en` -> `eng`, `DE` -> `deu`).
pub fn normalize_language(language: &LanguageCode) -> LanguageCode {
    let lower = language.0.trim().to_lowercase();
    let canonical = match lower.as_str() {
        "en" => "eng",
        "de" | "ger" => "deu",
        "la" => "lat",
        other => other,
    };
    LanguageCode(canonical.to_string())
}

/// Progressive learning stages, in order of increasing difficulty.
///
/// Before version 0.4 there was a stage hiding 60% of the words before the
/// phrases, and a quiz about the reference at the end. Whoever was at the
/// first goes on with the phrases; the quiz gave way to `FromMemory`. Up to
/// 0.4.3 a stage with a few words missing, `ClozeLight`, came right after
/// `Read`, and the phrases do now.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum LearningStage {
    #[default]
    Read,
    #[serde(alias = "ClozeLight", alias = "ClozeHeavy")]
    PhraseOrder,
    /// Every word is missing but for its first letter or two.
    WordStarts,
    /// Most words are missing.
    ClozeMost,
    /// First letters, with blanks and punctuation shown.
    FirstLetters,
    /// First letters with nothing shown.
    #[serde(alias = "ReferenceQuiz")]
    FromMemory,
}

impl LearningStage {
    pub const ALL: [LearningStage; 6] = [
        LearningStage::Read,
        LearningStage::PhraseOrder,
        LearningStage::WordStarts,
        LearningStage::ClozeMost,
        LearningStage::FirstLetters,
        LearningStage::FromMemory,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL[index.min(Self::ALL.len() - 1)]
    }

    pub fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub fn previous(self) -> Self {
        Self::from_index(self.index().saturating_sub(1))
    }

    /// Fraction of the stage ladder completed (`0.0` for Read, `1.0` for the final stage).
    pub fn progress(self) -> f32 {
        self.index() as f32 / (Self::ALL.len() - 1) as f32
    }

    /// Short enough for six of them side by side on a phone.
    pub fn label(self) -> &'static str {
        match self {
            LearningStage::Read => "Read",
            LearningStage::PhraseOrder => "Phrases",
            LearningStage::WordStarts => "Hints",
            LearningStage::ClozeMost => "Gaps",
            LearningStage::FirstLetters => "Letters",
            LearningStage::FromMemory => "By heart",
        }
    }
}

/// A single item in the memorization deck.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryItem {
    pub key: MemoryItemKey,
    /// e.g. `John 3:16` or `Pater Noster`.
    pub title: String,
    /// e.g. `BSB` or `Traditional Latin`.
    pub subtitle: String,
    pub text: String,
    pub review: ReviewState,
    pub created_at: DateTime<Utc>,
    /// How far a long text has been learned. `None` for a short one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portions: Option<Portions>,
}

impl MemoryItem {
    pub fn new(
        key: MemoryItemKey,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        text: impl Into<String>,
        now: DateTime<Utc>,
    ) -> Self {
        let text = text.into();
        Self {
            key,
            title: title.into(),
            subtitle: subtitle.into(),
            portions: Portions::of(&text),
            text,
            review: ReviewState::new(now),
            created_at: now,
        }
    }

    /// Divides a long text saved before there were portions, or changed since.
    /// To be called whenever `text` is replaced. Progress is kept: a text
    /// already practised as a whole at a late stage stays whole.
    pub fn divide(&mut self) {
        let words = portions::word_count(&self.text);
        let fits = |p: &Portions| p.ends.last() == Some(&words) && p.count() > 1;
        if self.portions.as_ref().is_some_and(fits) {
            if let Some(portions) = &mut self.portions {
                portions.complete(&self.text);
            }
            return;
        }
        self.portions = match self.portions.take() {
            Some(old) if old.count() > 0 => old.moved_to(&self.text),
            _ => Portions::of(&self.text).map(|mut new| {
                let late = self.stage() >= LearningStage::FirstLetters
                    || self.review.interval_days > 7;
                if late {
                    new.set_known();
                    self.review.current_stage = self.stage().max(LearningStage::ClozeMost);
                }
                new
            }),
        };
    }

    /// Counts mastery anew.
    fn count_mastery(&mut self) {
        match self.unfinished().map(|p| p.progress(self.stage())) {
            _ if self.review.is_new() => {}
            Some(progress) => self.review.set_mastery(progress),
            None => self.review.recompute_mastery(),
        }
    }

    /// The portions of a long text that is not known as a whole yet.
    pub fn unfinished(&self) -> Option<&Portions> {
        self.portions.as_ref().filter(|p| !p.is_known())
    }

    /// What is practised now: all of the text, or a portion of it.
    pub fn passage(&self) -> Passage {
        let mut passage = Passage {
            title: self.title.clone(),
            text: self.text.clone(),
            ..Passage::default()
        };
        if let Some(portions) = &self.portions {
            let words = portions.words();
            let rest = |words| Some(portions::excerpt(&self.text, words)).filter(|t| !t.is_empty());
            passage.before = rest(0..words.start);
            passage.after = rest(words.end..usize::MAX);
            passage.text = portions::excerpt(&self.text, words);
            passage.part = Some(portions.label());
        }
        // A prayer is known by its name already.
        passage.asks_title = self.kind() == MemoryKind::Verse
            && passage.before.is_none()
            && stages::Reference::parse(&self.title).is_some();
        passage
    }

    /// Whether this is not known by heart yet, or was forgotten. Such items go
    /// before the ones that are only reviewed.
    pub fn is_learning(&self) -> bool {
        self.unfinished().is_some()
            || self.stage() < LearningStage::FromMemory
            || self.review.interval_days <= 1
    }

    /// Counts an exercise. The date moves only if the item was due, or is
    /// being `relearned` in the same session.
    pub fn record(
        &mut self,
        practised: LearningStage,
        rating: ReviewRating,
        now: DateTime<Utc>,
        relearned: bool,
    ) {
        // Reading is not a step to pass: the exercise after it is.
        let stage = self.stage().max(LearningStage::PhraseOrder);
        self.review.current_stage = stage;
        let due = relearned || self.is_due(now);
        let success = matches!(rating, ReviewRating::Good | ReviewRating::Easy);
        if let Some(portions) = self.portions.as_mut().filter(|p| !p.is_known()) {
            let next = match rating {
                ReviewRating::Again => portions.fail(stage),
                // All of a long text is said once, not until it is perfect: the
                // reviews go on with it in windows.
                _ if portions.is_whole() && practised >= LearningStage::FirstLetters => {
                    portions.pass(practised)
                }
                // Success in something easier does not prove the harder stage.
                _ if success && practised >= stage => portions.pass(stage),
                _ => stage,
            };
            let progress = portions.progress(next);
            self.review.learn(next, progress, rating, due, now);
            return;
        }
        if due {
            self.review.apply(rating, now);
        } else {
            self.review.apply_practice(rating, now);
        }
        let reached = self.stage();
        let allowed = match &mut self.portions {
            Some(portions) if rating == ReviewRating::Again => portions.fail(stage),
            Some(portions) if success && practised >= stage => portions.pass(stage),
            _ if practised < stage => reached.min(stage),
            _ => reached,
        };
        if allowed != reached {
            self.review.current_stage = allowed;
            self.review.recompute_mastery();
        }
    }

    /// Whether this is one of two steps a day: something still being learned,
    /// or a piece of a long text.
    pub fn is_short_step(&self) -> bool {
        match &self.portions {
            Some(portions) => portions.is_short_step(),
            None => self.stage() < LearningStage::FromMemory,
        }
    }

    /// About how long the next review takes, including the second step.
    pub fn expected_seconds(&self) -> u32 {
        let step = |words: usize, stage: LearningStage| {
            let words = words as f32;
            let seconds = match stage {
                // The phrases follow at once.
                LearningStage::Read => (0.8 + 1.2) * words,
                LearningStage::PhraseOrder => 1.2 * words,
                LearningStage::WordStarts => 2.5 * words,
                LearningStage::ClozeMost => {
                    0.2 * words + 3.5 * (0.8 * words).min(stages::MANY_BLANKS as f32)
                }
                LearningStage::FirstLetters => 1.1 * words,
                LearningStage::FromMemory => 1.3 * words,
            };
            6.0 + seconds
        };
        let words = |item: &Self| match &item.portions {
            Some(p) => p.words().len(),
            None => portions::word_count(&item.text),
        };
        let mut seconds = step(words(self), self.stage());
        if self.is_short_step() {
            let mut next = self.clone();
            next.record(LearningStage::FromMemory, ReviewRating::Good, self.review.due_at, true);
            if next.is_short_step() {
                seconds += step(words(&next), next.stage());
            }
        }
        seconds.round() as u32
    }

    pub fn kind(&self) -> MemoryKind {
        self.key.kind
    }

    pub fn language(&self) -> &LanguageCode {
        &self.key.language
    }

    pub fn stage(&self) -> LearningStage {
        self.review.current_stage
    }

    pub fn is_due(&self, now: DateTime<Utc>) -> bool {
        self.review.is_due(now)
    }

}

/// Errors produced when mutating a deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeckError {
    /// An item with the same key already exists.
    AlreadyExists(MemoryItemKey),
    /// No built-in prayer matches the given id and language.
    UnknownPrayer { id: String, language: LanguageCode },
    /// The text (or title) to memorize is empty.
    EmptyText,
}

impl fmt::Display for DeckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeckError::AlreadyExists(key) => write!(f, "'{key}' is already in the deck"),
            DeckError::UnknownPrayer { id, language } => {
                write!(f, "no built-in prayer '{id}' in language '{language}'")
            }
            DeckError::EmptyText => write!(f, "text to memorize is empty"),
        }
    }
}

impl std::error::Error for DeckError {}

/// The user's collection of memorization items.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Deck {
    #[serde(default)]
    pub items: Vec<MemoryItem>,
}

impl Deck {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &MemoryItem> {
        self.items.iter()
    }

    pub fn contains(&self, key: &MemoryItemKey) -> bool {
        self.get(key).is_some()
    }

    pub fn get(&self, key: &MemoryItemKey) -> Option<&MemoryItem> {
        self.items.iter().find(|i| &i.key == key)
    }

    pub fn get_mut(&mut self, key: &MemoryItemKey) -> Option<&mut MemoryItem> {
        self.items.iter_mut().find(|i| &i.key == key)
    }

    /// Add an item, refusing duplicates of the same key.
    pub fn add(&mut self, item: MemoryItem) -> Result<MemoryItemKey, DeckError> {
        // Without a single word there is nothing to ask for.
        if portions::word_count(&item.text) == 0 || item.title.trim().is_empty() {
            return Err(DeckError::EmptyText);
        }
        if self.contains(&item.key) {
            return Err(DeckError::AlreadyExists(item.key));
        }
        let key = item.key.clone();
        self.items.push(item);
        Ok(key)
    }

    /// Verses saved before keys named the translation have it only as their
    /// subtitle.
    pub(crate) fn name_editions(&mut self) {
        for item in &mut self.items {
            if item.key.kind == MemoryKind::Verse && item.key.edition.is_empty() {
                item.key.edition = item.subtitle.trim().to_string();
            }
        }
    }

    /// Divides long texts saved before they were learned in portions.
    pub(crate) fn divide(&mut self) {
        for item in &mut self.items {
            item.divide();
            // It may have been counted otherwise by the version that saved it.
            item.count_mastery();
        }
    }

    pub fn remove(&mut self, key: &MemoryItemKey) -> Option<MemoryItem> {
        let pos = self.items.iter().position(|i| &i.key == key)?;
        Some(self.items.remove(pos))
    }

    /// Items matching optional kind / language filters.
    pub fn filtered<'a>(
        &'a self,
        kind: Option<MemoryKind>,
        language: Option<&'a LanguageCode>,
    ) -> impl Iterator<Item = &'a MemoryItem> + 'a {
        let language = language.map(normalize_language);
        self.items.iter().filter(move |i| {
            kind.is_none_or(|k| i.key.kind == k)
                && language.as_ref().is_none_or(|l| &i.key.language == l)
        })
    }

    pub fn due_count(&self, now: DateTime<Utc>) -> usize {
        self.items.iter().filter(|i| i.is_due(now)).count()
    }

    /// Average mastery across the deck (`0.0` for an empty deck).
    pub fn overall_retention(&self) -> f32 {
        if self.items.is_empty() {
            return 0.0;
        }
        self.items.iter().map(|i| i.review.mastery_score).sum::<f32>() / self.items.len() as f32
    }
}

/// FNV-1a hash used to derive deterministic seeds from text and keys.
pub(crate) fn stable_hash(s: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Small deterministic PRNG (SplitMix64) for reproducible shuffles.
#[derive(Debug, Clone)]
pub(crate) struct SeededRng(u64);

impl SeededRng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap()
    }

    #[test]
    fn latin_and_english_lords_prayer_are_distinct_items() {
        let mut deck = Deck::new();
        let lat = add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), now())
            .unwrap();
        let eng = add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::english(), now())
            .unwrap();
        assert_ne!(lat, eng);
        assert_eq!(lat.canonical_id, eng.canonical_id);
        assert_eq!(deck.len(), 2);
        assert_eq!(deck.get(&lat).unwrap().title, "Pater Noster");
        assert_eq!(deck.get(&eng).unwrap().title, "The Lord's Prayer");

        // Reviewing the Latin item must not touch the English one.
        let later = now() + chrono::Duration::days(1);
        deck.get_mut(&lat)
            .unwrap()
            .review
            .apply(ReviewRating::Good, later);
        let lat_item = deck.get(&lat).unwrap();
        let eng_item = deck.get(&eng).unwrap();
        assert_eq!(lat_item.review.repetitions, 1);
        assert_eq!(eng_item.review.repetitions, 0);
        assert_eq!(lat_item.stage(), LearningStage::PhraseOrder);
        assert_eq!(eng_item.stage(), LearningStage::Read);
        assert_ne!(lat_item.review.due_at, eng_item.review.due_at);

        // Adding the same language twice is rejected.
        assert_eq!(
            add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), now()),
            Err(DeckError::AlreadyExists(lat.clone()))
        );
        assert_eq!(lat.storage_id(), "prayer/lords-prayer/lat");
    }

    #[test]
    fn two_translations_of_a_verse_are_distinct_items() {
        let mut deck = Deck::new();
        let john = PassageRef::verse("JHN", 3, 16);
        let mut add = |code: &str| {
            add_verse_to_deck(&mut deck, &john, "John 3:16", code, &LanguageCode::english(), code, now())
        };
        let kjv = add("KJV").unwrap();
        let bsb = add("BSB").unwrap();
        assert_ne!(kjv, bsb);
        assert_eq!(add("KJV"), Err(DeckError::AlreadyExists(kjv.clone())));
        assert_eq!(deck.get(&bsb).unwrap().text, "BSB");
        assert_eq!(kjv.storage_id(), "verse/JHN:3:16/eng/KJV");
    }

    #[test]
    fn a_key_knows_the_verses_it_covers() {
        let range = PassageRef::verse_range("ROM", 8, 28, 30);
        let key = MemoryItemKey::verse(&range, LanguageCode::english());
        let covers = |book, chapter, verse| key.covers_verse(book, chapter, verse);
        assert!(covers("ROM", 8, 28) && covers("rom", 8, 30));
        assert!(!covers("ROM", 8, 27) && !covers("ROM", 8, 31) && !covers("ROM", 9, 28));
        assert!(!covers("GEN", 8, 28));
        assert!(!MemoryItemKey::prayer("psalm-23", LanguageCode::english()).covers_verse("PSA", 23, 1));
    }

    #[test]
    fn a_passage_is_all_of_a_text_or_a_part_of_it() {
        let mut deck = Deck::new();
        let john = PassageRef::verse("JHN", 11, 35);
        add_verse_to_deck(&mut deck, &john, "John 11:35", "KJV", &LanguageCode::english(), "Jesus wept.", now())
            .unwrap();
        add_prayer_to_deck(&mut deck, "nicene-creed", &LanguageCode::english(), now()).unwrap();
        let verse = deck.items[0].passage();
        assert!(verse.asks_title);
        assert_eq!((verse.text.as_str(), verse.part, verse.before), ("Jesus wept.", None, None));

        let creed = &mut deck.items[1];
        let first = creed.passage();
        assert!(!first.asks_title && creed.text.starts_with(&first.text));
        assert_eq!(first.before, None);
        let words = |t: &str| t.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let around = |p: &Passage| {
            words(&[p.before.as_deref(), Some(&p.text), p.after.as_deref()].map(Option::unwrap_or_default).join(" "))
        };
        assert_eq!(around(&first), words(&creed.text));
        creed.portions.as_mut().unwrap().learned = 1;
        let second = creed.passage();
        assert_eq!(second.part.as_deref(), Some("Part 2 of 6"));
        assert_eq!(around(&second), words(&creed.text));
        assert_eq!(Some(first.text), second.before);
        (creed.portions.as_mut().unwrap().learned, creed.portions.as_mut().unwrap().passed) = (6, 6);
        assert_eq!(creed.passage().text, creed.text);

        // A longer text or a later stage takes longer, a first part does not.
        let whole = creed.expected_seconds();
        (creed.portions.as_mut().unwrap().learned, creed.portions.as_mut().unwrap().passed) = (0, 0);
        let part = creed.expected_seconds();
        let short = deck.items[0].expected_seconds();
        assert!((5..30).contains(&short), "{short}");
        assert!((60..240).contains(&part), "{part}");
        assert!((150..500).contains(&whole), "{whole}");
    }

    #[test]
    fn language_codes_are_normalized_in_keys() {
        let a = MemoryItemKey::prayer("glory-be", LanguageCode("DE".into()));
        let b = MemoryItemKey::prayer("glory-be", LanguageCode::german());
        assert_eq!(a, b);
    }

    #[test]
    fn stage_ladder_navigation() {
        assert_eq!(LearningStage::Read.next(), LearningStage::PhraseOrder);
        assert_eq!(LearningStage::PhraseOrder.next(), LearningStage::WordStarts);
        assert_eq!(LearningStage::WordStarts.next(), LearningStage::ClozeMost);
        assert_eq!(LearningStage::FromMemory.next(), LearningStage::FromMemory);
        for (i, stage) in LearningStage::ALL.into_iter().enumerate() {
            assert_eq!(stage.index(), i);
        }
        assert_eq!(LearningStage::Read.previous(), LearningStage::Read);
        assert!((LearningStage::FromMemory.progress() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn stages_of_older_versions_are_read() {
        for (saved, stage) in [
            ("ClozeLight", LearningStage::PhraseOrder),
            ("ClozeHeavy", LearningStage::PhraseOrder),
            ("PhraseOrder", LearningStage::PhraseOrder),
            ("WordStarts", LearningStage::WordStarts),
            ("ReferenceQuiz", LearningStage::FromMemory),
        ] {
            let read: LearningStage = serde_json::from_value(saved.into()).unwrap();
            assert_eq!(read, stage);
        }
        assert_eq!(serde_json::to_value(LearningStage::PhraseOrder).unwrap(), "PhraseOrder");
    }

    #[test]
    fn deck_filters_by_kind_and_language() {
        let mut deck = Deck::new();
        add_prayer_to_deck(&mut deck, "glory-be", &LanguageCode::german(), now()).unwrap();
        add_prayer_to_deck(&mut deck, "glory-be", &LanguageCode::latin(), now()).unwrap();
        add_verse_to_deck(
            &mut deck,
            &PassageRef::verse("JHN", 3, 16),
            "John 3:16",
            "BSB",
            &LanguageCode::english(),
            "For God so loved the world...",
            now(),
        )
        .unwrap();
        assert_eq!(deck.filtered(Some(MemoryKind::Prayer), None).count(), 2);
        let de = LanguageCode("de".into());
        assert_eq!(deck.filtered(None, Some(&de)).count(), 1);
        assert_eq!(deck.filtered(Some(MemoryKind::Verse), None).count(), 1);
        assert_eq!(deck.due_count(now()), 3);
    }

    #[test]
    fn seeded_rng_is_deterministic() {
        let mut a = SeededRng::new(42);
        let mut b = SeededRng::new(42);
        let mut xs: Vec<u32> = (0..20).collect();
        let mut ys = xs.clone();
        a.shuffle(&mut xs);
        b.shuffle(&mut ys);
        assert_eq!(xs, ys);
    }
}
