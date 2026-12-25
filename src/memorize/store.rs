//! JSON persistence for the memorization deck and daily streak, stored at
//! `platform::data_dir()/bible-app/memorize.json`.

use super::{Deck, scheduler::DailyStreak};
use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use crate::platform::{self, fs};
use std::path::{Path, PathBuf};

/// 2: long texts have portions, and the stages are others.
pub const CURRENT_VERSION: u32 = 2;

/// Everything the memorize tab persists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorizeData {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub deck: Deck,
    #[serde(default)]
    pub streak: DailyStreak,
}

fn default_version() -> u32 {
    CURRENT_VERSION
}

impl Default for MemorizeData {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            deck: Deck::default(),
            streak: DailyStreak::default(),
        }
    }
}

impl MemorizeData {
    /// Date the daily session was last completed.
    pub fn last_daily_completion(&self) -> Option<NaiveDate> {
        self.streak.last_completed
    }
}

/// Reads and writes [`MemorizeData`] as pretty JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorizeStore {
    path: PathBuf,
}

impl MemorizeStore {
    /// `<data_dir>/bible-app/memorize.json`, if the platform has a data dir.
    pub fn default_path() -> Option<PathBuf> {
        platform::data_dir().map(|d| d.join("bible-app").join("memorize.json"))
    }

    /// Store at the default location (falls back to the current directory).
    pub fn open_default() -> Self {
        Self::at(Self::default_path().unwrap_or_else(|| PathBuf::from("memorize.json")))
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load data; a missing file yields empty defaults.
    pub fn load(&self) -> Result<MemorizeData> {
        if !fs::exists(&self.path) {
            return Ok(MemorizeData::default());
        }
        let raw = fs::read_to_string(&self.path)
            .with_context(|| format!("reading {}", self.path.display()))?;
        if raw.trim().is_empty() {
            return Ok(MemorizeData::default());
        }
        let parsed = serde_json::from_str(&raw);
        if parsed.is_err() {
            // What is saved next would take its place.
            let _ = fs::write(self.path.with_extension("unreadable.json"), &raw);
        }
        let mut data: MemorizeData =
            parsed.with_context(|| format!("parsing {}", self.path.display()))?;
        data.deck.name_editions();
        data.deck.divide();
        data.version = CURRENT_VERSION;
        Ok(data)
    }

    /// Atomically write data (temp file + rename), creating parent dirs.
    pub fn save(&self, data: &MemorizeData) -> Result<()> {
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(data)?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("replacing {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use crate::memorize::{
        MemoryItemKey, ReviewRating, add_custom_prayer, add_prayer_to_deck, add_verse_to_deck,
    };
    use crate::models::{LanguageCode, PassageRef};
    use chrono::{TimeZone, Utc};

    fn temp_path(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("bible-app-test-{name}-{}-{nanos}", std::process::id()))
            .join("memorize.json")
    }

    #[test]
    fn default_path_location() {
        if let Some(p) = MemorizeStore::default_path() {
            assert!(p.ends_with("bible-app/memorize.json"));
        }
    }

    #[test]
    fn missing_file_loads_defaults() {
        let store = MemorizeStore::at(temp_path("missing"));
        assert_eq!(store.load().unwrap(), MemorizeData::default());
    }

    #[test]
    fn roundtrip_preserves_deck_progress_and_streak() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap();
        let mut data = MemorizeData::default();
        let lat = add_prayer_to_deck(&mut data.deck, "lords-prayer", &LanguageCode::latin(), now)
            .unwrap();
        add_prayer_to_deck(&mut data.deck, "lords-prayer", &LanguageCode::english(), now).unwrap();
        add_custom_prayer(
            &mut data.deck,
            "Tischgebet",
            "Familie",
            "Komm, Herr Jesus, sei du unser Gast.",
            &LanguageCode::german(),
            now,
        )
        .unwrap();
        add_verse_to_deck(
            &mut data.deck,
            &PassageRef::verse_range("ROM", 8, 28, 29),
            "Romans 8:28–29",
            "BSB",
            &LanguageCode::english(),
            "And we know that God works all things together for the good...",
            now,
        )
        .unwrap();
        data.deck
            .get_mut(&lat)
            .unwrap()
            .review
            .apply(ReviewRating::Easy, now);
        data.streak.record_completion(now.date_naive());

        let path = temp_path("roundtrip");
        let store = MemorizeStore::at(&path);
        store.save(&data).unwrap();
        assert!(path.exists());
        let loaded = store.load().unwrap();
        assert_eq!(loaded, data);
        assert_eq!(loaded.last_daily_completion(), Some(now.date_naive()));
        let lat_loaded = loaded.deck.get(&lat).unwrap();
        let eng_loaded = loaded
            .deck
            .get(&MemoryItemKey::prayer("lords-prayer", LanguageCode::english()))
            .unwrap();
        assert_eq!(lat_loaded.review.repetitions, 1);
        assert_eq!(eng_loaded.review.repetitions, 0);

        // Overwrite works.
        let mut data2 = loaded.clone();
        data2.deck.remove(&lat);
        store.save(&data2).unwrap();
        assert_eq!(store.load().unwrap().deck.len(), 3);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn verses_saved_without_a_translation_in_their_key_are_recognised() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap();
        let mut deck = crate::memorize::Deck::new();
        let add = |deck: &mut _, code| {
            let john = PassageRef::verse("JHN", 3, 16);
            add_verse_to_deck(deck, &john, "John 3:16", code, &LanguageCode::english(), "For God…", now)
        };
        let key = add(&mut deck, "KJV").unwrap();
        deck.get_mut(&key).unwrap().review.apply(ReviewRating::Good, now);
        let mut json = serde_json::to_value(&deck).unwrap();
        json["items"][0]["key"].as_object_mut().unwrap().remove("edition").unwrap();

        let path = temp_path("old-keys");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::json!({ "deck": json }).to_string()).unwrap();
        let mut loaded = MemorizeStore::at(&path).load().unwrap().deck;
        assert_eq!(loaded, deck);
        assert!(add(&mut loaded, "KJV").is_err());
        assert!(add(&mut loaded, "BSB").is_ok());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// `testdata/memorize-0.3.0.json` was written by version 0.3.0.
    #[test]
    fn progress_from_before_the_new_stages_is_kept() {
        use crate::memorize::LearningStage as Stage;
        const OLD: &str = include_str!("testdata/memorize-0.3.0.json");
        let path = temp_path("old-stages");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, OLD).unwrap();
        let store = MemorizeStore::at(&path);
        let data = store.load().unwrap();
        let old: serde_json::Value = serde_json::from_str(OLD).unwrap();
        let old = old["deck"]["items"].as_array().unwrap();
        assert_eq!((data.deck.len(), old.len()), (10, 10));
        for (item, old) in data.deck.iter().zip(old) {
            let mut review = old["review"].clone();
            review["current_stage"] = serde_json::to_value(item.stage()).unwrap();
            // Counted anew, and to nobody's loss unless a text turned out to be
            // long and only its first part is under way.
            let before = review["mastery_score"].as_f64().unwrap() as f32;
            let first_part = item.unfinished().is_some();
            // The phrases come earlier than they did.
            let phrases = item.stage() == Stage::PhraseOrder;
            assert!(first_part || phrases || item.review.mastery_score >= before - 0.02, "{}", item.key);
            review["mastery_score"] = item.review.mastery_score.into();
            assert_eq!(item.review, serde_json::from_value(review).unwrap(), "{}", item.key);
            assert_eq!(old["text"], item.text.as_str());
        }
        assert_eq!(data.streak.current, 1);

        let at = |id: &str| {
            let item = data.deck.iter().find(|i| i.key.storage_id() == id).unwrap();
            (item.stage(), item.passage().part)
        };
        let part = |label: &str| Some(label.to_string());
        // Long texts at a late stage are only reviewed, others go on with the first part.
        assert_eq!(at("prayer/nicene-creed/eng"), (Stage::FromMemory, part("Part 1 of 6")));
        assert_eq!(at("prayer/nicene-creed/deu"), (Stage::FirstLetters, part("Part 1 of 6")));
        assert_eq!(at("prayer/nicene-creed/lat"), (Stage::PhraseOrder, part("Part 1 of 5")));
        assert_eq!(at("prayer/apostles-creed/eng"), (Stage::PhraseOrder, part("Part 1 of 3")));
        assert_eq!(at("prayer/st-francis/eng"), (Stage::Read, part("Part 1 of 3")));
        assert_eq!(at("prayer/glory-be/eng"), (Stage::PhraseOrder, None));
        assert_eq!(at("prayer/glory-be/lat"), (Stage::PhraseOrder, None));
        assert_eq!(at("verse/JHN:3:16/eng/KJV"), (Stage::FromMemory, None));
        assert_eq!(at("verse/JHN:3:17/eng/KJV"), (Stage::FirstLetters, None));
        assert_eq!(at("verse/JHN:3:18/eng/KJV"), (Stage::Read, None));

        store.save(&data).unwrap();
        assert_eq!(store.load().unwrap(), data);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// `testdata/memorize-0.4.1.json` has the form version 0.4.1 wrote, where a
    /// long text knew neither its middles nor how far its reviews had come.
    #[test]
    fn long_texts_from_before_the_windows_go_on() {
        use crate::memorize::LearningStage as Stage;
        const OLD: &str = include_str!("testdata/memorize-0.4.1.json");
        let path = temp_path("old-portions");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, OLD).unwrap();
        let store = MemorizeStore::at(&path);
        let data = store.load().unwrap();
        let old: serde_json::Value = serde_json::from_str(OLD).unwrap();
        for (item, old) in data.deck.iter().zip(old["deck"]["items"].as_array().unwrap()) {
            let before = old["review"]["mastery_score"].as_f64().unwrap() as f32;
            assert!(item.review.mastery_score >= before, "{}", item.key);
            assert_eq!(old["portions"]["ends"], serde_json::to_value(&item.portions.as_ref().unwrap().ends).unwrap());
        }
        let state = |i: usize| {
            let item = &data.deck.items[i];
            (item.stage(), item.passage().part.unwrap(), item.unfinished().is_some())
        };
        assert_eq!(state(0), (Stage::FirstLetters, "Parts 1 and 2 of 6 together".into(), true));
        // Said as a whole before, and only reviewed from now on.
        assert_eq!(state(1), (Stage::FromMemory, "Part 1 of 3".into(), false));
        store.save(&data).unwrap();
        assert_eq!(store.load().unwrap(), data);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// `testdata/memorize-0.4.3.json` was written by version 0.4.3, where a few
    /// blanks came before the phrases.
    #[test]
    fn who_was_at_the_blanks_goes_on_with_the_phrases() {
        use crate::memorize::LearningStage as Stage;
        const OLD: &str = include_str!("testdata/memorize-0.4.3.json");
        let path = temp_path("old-blanks");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, OLD).unwrap();
        let store = MemorizeStore::at(&path);
        let data = store.load().unwrap();
        let old: serde_json::Value = serde_json::from_str(OLD).unwrap();
        let old = old["deck"]["items"].as_array().unwrap();
        let stages: Vec<_> = (data.deck.iter().zip(old))
            .map(|(item, old)| (old["review"]["current_stage"].as_str().unwrap(), item.stage()))
            .collect();
        assert_eq!(
            stages,
            [
                ("ClozeLight", Stage::PhraseOrder),
                ("ClozeLight", Stage::PhraseOrder),
                ("PhraseOrder", Stage::PhraseOrder),
                ("ClozeMost", Stage::ClozeMost),
                ("FirstLetters", Stage::FirstLetters),
            ]
        );
        for (item, old) in data.deck.iter().zip(old) {
            assert_eq!(serde_json::to_value(item.review.due_at).unwrap(), old["review"]["due_at"]);
        }
        store.save(&data).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("ClozeLight"));
        assert_eq!(store.load().unwrap(), data);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn tolerant_of_missing_fields() {
        let path = temp_path("partial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"deck":{"items":[]}}"#).unwrap();
        let loaded = MemorizeStore::at(&path).load().unwrap();
        assert_eq!(loaded.version, CURRENT_VERSION);
        assert_eq!(loaded.streak, DailyStreak::default());
        fs::write(&path, "not json").unwrap();
        assert!(MemorizeStore::at(&path).load().is_err());
        assert_eq!(fs::read_to_string(path.with_extension("unreadable.json")).unwrap(), "not json");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
