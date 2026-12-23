use crate::models::PassageRef;
use crate::theme::HighlightColor;
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use crate::platform::{self, fs};
use std::path::{Path, PathBuf};

/// Maximum number of deduplicated recent passages kept in reading history.
pub const MAX_HISTORY_ENTRIES: usize = 50;

/// A user-authored study note attached to a verse or verse range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerseNote {
    pub id: String,
    pub passage: PassageRef,
    pub book_name: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A named place in the Bible that moves along with the reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ribbon {
    pub id: String,
    pub label: String,
    /// A chapter, or a verse in it.
    pub passage: PassageRef,
    /// Whose numbering `passage` follows. Empty if that is not known.
    #[serde(default)]
    pub translation: String,
    pub created_at: DateTime<Utc>,
    /// When it was last placed, opened or moved. Of several ribbons in one
    /// chapter, the latest is the one that follows the reader.
    pub used_at: DateTime<Utc>,
}

/// A chapter, a verse or several verses the reader wants to find again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favourite {
    pub id: String,
    pub passage: PassageRef,
    /// Whose numbering `passage` follows. Empty if that is not known.
    #[serde(default)]
    pub translation: String,
    /// How the passage begins, to recognise it by.
    #[serde(default)]
    pub text: String,
    pub created_at: DateTime<Utc>,
}

/// What ribbons and favourites were made from until version 0.3.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Bookmark {
    id: String,
    passage: PassageRef,
    label: String,
    created_at: DateTime<Utc>,
}

/// A recently visited passage in the user's reading history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub passage: PassageRef,
    pub label: String,
    pub visited_at: DateTime<Utc>,
}

/// Persistent store for highlights, notes, ribbons, favourites, and reading history.
///
/// Serializes cleanly as JSON to `dirs::data_dir()/bible-app/study.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudyStore {
    #[serde(default)]
    pub highlights: HashMap<String, HighlightColor>,
    #[serde(default)]
    pub notes: Vec<VerseNote>,
    #[serde(default)]
    pub ribbons: Vec<Ribbon>,
    /// The newest first.
    #[serde(default)]
    pub favourites: Vec<Favourite>,
    /// Only read, from files of older versions.
    #[serde(default, skip_serializing)]
    bookmarks: Vec<Bookmark>,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
}

impl StudyStore {
    /// Create a new, empty `StudyStore`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Default persistence path: `dirs::data_dir()/bible-app/study.json`.
    pub fn default_path() -> Option<PathBuf> {
        platform::data_dir().map(|dir| dir.join("bible-app").join("study.json"))
    }

    /// Load the store from the default data directory, returning an empty store
    /// if the file does not yet exist.
    pub fn load() -> Result<Self> {
        match Self::default_path() {
            Some(path) => Self::load_from_path(&path),
            None => Ok(Self::new()),
        }
    }

    /// Load the store from an explicit JSON file path, returning an empty store
    /// if the file does not exist.
    pub fn load_from_path(path: &Path) -> Result<Self> {
        if !fs::exists(path) {
            return Ok(Self::new());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read study store from {}", path.display()))?;
        let mut store: Self = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse study store JSON at {}", path.display()))?;
        store.adopt_bookmarks();
        Ok(store)
    }

    /// Persist the store to the default data directory.
    pub fn save(&self) -> Result<()> {
        let path = Self::default_path()
            .context("could not resolve system data directory for study store")?;
        self.save_to_path(&path)
    }

    /// Persist the store to an explicit JSON file path, creating parent directories
    /// if needed and writing atomically via a sibling temporary file.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create study store directory {}", parent.display())
            })?;
        }
        let json = serde_json::to_string_pretty(self)
            .context("failed to serialize study store to JSON")?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json).with_context(|| {
            format!("failed to write temporary study store to {}", tmp_path.display())
        })?;
        fs::rename(&tmp_path, path).with_context(|| {
            format!("failed to move study store into place at {}", path.display())
        })?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Highlights
    // -------------------------------------------------------------------------

    /// Apply or update a highlight color for a passage (keyed by `PassageRef::storage_key()`).
    pub fn set_highlight(&mut self, passage: &PassageRef, color: HighlightColor) {
        self.highlights.insert(passage.storage_key(), color);
    }

    /// Remove any highlight on a passage, returning the previous color if present.
    pub fn clear_highlight(&mut self, passage: &PassageRef) -> Option<HighlightColor> {
        self.highlights.remove(&passage.storage_key())
    }

    /// Get the highlight color for a passage, if one is set.
    pub fn get_highlight(&self, passage: &PassageRef) -> Option<HighlightColor> {
        self.highlights.get(&passage.storage_key()).copied()
    }

    /// Convenience helper for looking up a highlight on a specific verse in a chapter.
    pub fn get_verse_highlight(&self, book_id: &str, chapter: u16, verse: u16) -> Option<HighlightColor> {
        let key = PassageRef::verse(book_id, chapter, verse).storage_key();
        self.highlights.get(&key).copied()
    }

    // -------------------------------------------------------------------------
    // Notes
    // -------------------------------------------------------------------------

    /// Create or update the note for a given passage.
    ///
    /// If a note already exists with the same `PassageRef::storage_key()`, its body,
    /// book name, and `updated_at` timestamp are updated in place. Otherwise a new
    /// `VerseNote` is appended. Returns a reference to the upserted note.
    pub fn upsert_note(
        &mut self,
        passage: PassageRef,
        book_name: impl Into<String>,
        body: impl Into<String>,
    ) -> &VerseNote {
        let now = Utc::now();
        let target_key = passage.storage_key();
        let book_name = book_name.into();
        let body = body.into();

        if let Some(pos) = self
            .notes
            .iter()
            .position(|n| n.passage.storage_key() == target_key)
        {
            let note = &mut self.notes[pos];
            note.passage = passage;
            note.book_name = book_name;
            note.body = body;
            note.updated_at = now;
            return &self.notes[pos];
        }

        let id = format!("note-{}-{}", target_key.to_lowercase(), now.timestamp_millis());
        self.notes.push(VerseNote {
            id,
            passage,
            book_name,
            body,
            created_at: now,
            updated_at: now,
        });
        self.notes.last().expect("just pushed note")
    }

    /// Delete a note by its `id`. Returns `true` if a note was removed.
    pub fn delete_note(&mut self, id: &str) -> bool {
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        self.notes.len() < before
    }

    /// Return all notes belonging to a given book and chapter (case-insensitive on `book_id`).
    pub fn notes_for_chapter(&self, book_id: &str, chapter: u16) -> Vec<&VerseNote> {
        let normalized = book_id.to_uppercase();
        self.notes
            .iter()
            .filter(|n| n.passage.book_id.to_uppercase() == normalized && n.passage.chapter == chapter)
            .collect()
    }

    /// Return the note attached to a specific passage, if any.
    pub fn note_for_passage(&self, passage: &PassageRef) -> Option<&VerseNote> {
        let key = passage.storage_key();
        self.notes
            .iter()
            .find(|n| n.passage.storage_key() == key)
    }

    // -------------------------------------------------------------------------
    // Ribbons and favourites
    // -------------------------------------------------------------------------

    /// Bookmarks of whole chapters become ribbons, those of verses favourites.
    fn adopt_bookmarks(&mut self) {
        for mark in std::mem::take(&mut self.bookmarks) {
            if mark.passage.verse.is_some() {
                if !self.favourites.iter().any(|f| f.passage.storage_key() == mark.passage.storage_key()) {
                    self.favourites.push(Favourite {
                        id: mark.id,
                        passage: mark.passage,
                        translation: String::new(),
                        text: String::new(),
                        created_at: mark.created_at,
                    });
                }
            } else if !self.ribbons.iter().any(|r| r.id == mark.id) {
                // "Psalm 23" would be wrong as soon as the ribbon moves on.
                let chapter = format!(" {}", mark.passage.chapter);
                let label = mark.label.trim();
                self.ribbons.push(Ribbon {
                    id: mark.id,
                    label: label.strip_suffix(&chapter).unwrap_or(label).to_string(),
                    passage: mark.passage,
                    translation: String::new(),
                    created_at: mark.created_at,
                    used_at: mark.created_at,
                });
            }
        }
    }

    /// Now, but always later than any ribbon was last used.
    fn next_use(&self) -> DateTime<Utc> {
        let last = self.ribbons.iter().map(|r| r.used_at).max();
        let now = Utc::now();
        last.map_or(now, |last| now.max(last + Duration::milliseconds(1)))
    }

    /// Lays a new ribbon. Returns its `id`.
    pub fn add_ribbon(&mut self, label: &str, passage: PassageRef, translation: &str) -> String {
        let now = self.next_use();
        let id = format!("ribbon-{}", now.timestamp_millis());
        self.ribbons.push(Ribbon {
            id: id.clone(),
            label: label.trim().to_string(),
            passage,
            translation: translation.to_string(),
            created_at: now,
            used_at: now,
        });
        id
    }

    pub fn ribbon(&self, id: &str) -> Option<&Ribbon> {
        self.ribbons.iter().find(|r| r.id == id)
    }

    pub fn move_ribbon(&mut self, id: &str, passage: PassageRef, translation: &str) {
        let now = self.next_use();
        if let Some(ribbon) = self.ribbons.iter_mut().find(|r| r.id == id) {
            ribbon.passage = passage;
            ribbon.translation = translation.to_string();
            ribbon.used_at = now;
        }
    }

    /// Makes a ribbon the one that follows the reader from its chapter.
    pub fn use_ribbon(&mut self, id: &str) {
        let now = self.next_use();
        if let Some(ribbon) = self.ribbons.iter_mut().find(|r| r.id == id) {
            ribbon.used_at = now;
        }
    }

    /// Gives a ribbon another label. An empty one is ignored.
    pub fn rename_ribbon(&mut self, id: &str, label: &str) {
        let label = label.trim();
        if let Some(ribbon) = self.ribbons.iter_mut().find(|r| r.id == id)
            && !label.is_empty()
        {
            ribbon.label = label.to_string();
        }
    }

    /// Takes a ribbon out and returns it with its place in the list.
    pub fn remove_ribbon(&mut self, id: &str) -> Option<(usize, Ribbon)> {
        let at = self.ribbons.iter().position(|r| r.id == id)?;
        Some((at, self.ribbons.remove(at)))
    }

    pub fn add_favourite(&mut self, passage: PassageRef, translation: &str, text: &str) {
        let now = Utc::now();
        self.favourites.insert(
            0,
            Favourite {
                id: format!("favourite-{}-{}", passage.storage_key().to_lowercase(), now.timestamp_millis()),
                passage,
                translation: translation.to_string(),
                text: text.to_string(),
                created_at: now,
            },
        );
    }

    /// Takes a favourite out and returns it with its place in the list.
    pub fn remove_favourite(&mut self, id: &str) -> Option<(usize, Favourite)> {
        let at = self.favourites.iter().position(|f| f.id == id)?;
        Some((at, self.favourites.remove(at)))
    }

    // -------------------------------------------------------------------------
    // Reading History
    // -------------------------------------------------------------------------

    /// Record a visited passage in reading history.
    ///
    /// Deduplicates by `PassageRef::storage_key()`, moves the entry to the front
    /// (most recent first), and caps the list at [`MAX_HISTORY_ENTRIES`] (50).
    pub fn record_history(&mut self, passage: PassageRef, label: impl Into<String>) {
        let key = passage.storage_key();
        self.history.retain(|h| h.passage.storage_key() != key);
        self.history.insert(
            0,
            HistoryEntry {
                passage,
                label: label.into(),
                visited_at: Utc::now(),
            },
        );
        if self.history.len() > MAX_HISTORY_ENTRIES {
            self.history.truncate(MAX_HISTORY_ENTRIES);
        }
    }

    /// Clear all reading history entries.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir()
            .join(format!("bible-app-study-test-{name}-{nanos}"))
            .join("study.json")
    }

    #[test]
    fn highlights_crud() {
        let mut store = StudyStore::new();
        let p = PassageRef::verse("jhn", 3, 16);
        let p_upper = PassageRef::verse("JHN", 3, 16);

        assert_eq!(store.get_highlight(&p), None);

        store.set_highlight(&p, HighlightColor::Gold);
        assert_eq!(store.get_highlight(&p), Some(HighlightColor::Gold));
        assert_eq!(store.get_highlight(&p_upper), Some(HighlightColor::Gold));
        assert_eq!(store.get_verse_highlight("JHN", 3, 16), Some(HighlightColor::Gold));

        // Update color
        store.set_highlight(&p_upper, HighlightColor::Rose);
        assert_eq!(store.get_highlight(&p), Some(HighlightColor::Rose));
        assert_eq!(store.highlights.len(), 1);

        // Clear color
        let removed = store.clear_highlight(&p);
        assert_eq!(removed, Some(HighlightColor::Rose));
        assert_eq!(store.get_highlight(&p), None);
        assert_eq!(store.clear_highlight(&p), None);
    }

    #[test]
    fn notes_upsert_query_and_delete() {
        let mut store = StudyStore::new();
        let v16 = PassageRef::verse("JHN", 3, 16);
        let v17 = PassageRef::verse("jhn", 3, 17);
        let rom8 = PassageRef::verse("ROM", 8, 28);

        let id1 = store
            .upsert_note(v16.clone(), "John", "God's love for the world.")
            .id
            .clone();
        assert_eq!(store.notes.len(), 1);
        assert_eq!(
            store.note_for_passage(&v16).map(|n| n.body.as_str()),
            Some("God's love for the world.")
        );

        // Upsert on same passage updates in place
        let id1_updated = store
            .upsert_note(
                PassageRef::verse("jhn", 3, 16),
                "John",
                "Updated reflection on John 3:16.",
            )
            .id
            .clone();
        assert_eq!(id1, id1_updated);
        assert_eq!(store.notes.len(), 1);
        assert_eq!(
            store.note_for_passage(&v16).map(|n| n.body.as_str()),
            Some("Updated reflection on John 3:16.")
        );

        // Add another note in the same chapter and one in another book
        store.upsert_note(v17, "John", "Not to condemn the world.");
        store.upsert_note(rom8, "Romans", "All things work together for good.");

        let jhn3_notes = store.notes_for_chapter("jhn", 3);
        assert_eq!(jhn3_notes.len(), 2);
        assert_eq!(store.notes_for_chapter("ROM", 8).len(), 1);
        assert_eq!(store.notes_for_chapter("GEN", 1).len(), 0);

        // Delete note
        assert!(store.delete_note(&id1));
        assert!(!store.delete_note(&id1));
        assert_eq!(store.notes_for_chapter("JHN", 3).len(), 1);
        assert!(store.note_for_passage(&v16).is_none());
    }

    /// A file as version 0.3 wrote it.
    const OLD_FILE: &str = r#"{
        "highlights": { "JHN:3:16": "Gold" },
        "notes": [],
        "bookmarks": [
            { "id": "bm-1", "label": "John 3:16", "created_at": "2025-11-02T08:00:00Z",
              "passage": { "book_id": "JHN", "chapter": 3, "verse": 16, "verse_end": null } },
            { "id": "bm-2", "label": "Psalms 23", "created_at": "2025-11-01T08:00:00Z",
              "passage": { "book_id": "PSA", "chapter": 23, "verse": null, "verse_end": null } },
            { "id": "bm-3", "label": "Romans 8:28–30", "created_at": "2025-10-01T08:00:00Z",
              "passage": { "book_id": "ROM", "chapter": 8, "verse": 28, "verse_end": 30 } }
        ],
        "history": []
    }"#;

    #[test]
    fn bookmarks_of_older_versions_become_ribbons_and_favourites() {
        let path = unique_temp_path("old");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, OLD_FILE).unwrap();
        let store = StudyStore::load_from_path(&path).unwrap();
        let keys: Vec<_> = store.favourites.iter().map(|f| f.passage.storage_key()).collect();
        assert_eq!(keys, ["JHN:3:16", "ROM:8:28-30"]);
        let ribbons: Vec<_> = store.ribbons.iter().map(|r| (r.label.as_str(), r.passage.storage_key())).collect();
        assert_eq!(ribbons, [("Psalms", "PSA:23".to_string())]);
        assert_eq!(store.highlights.len(), 1);

        // Once saved, there is nothing left to take over.
        store.save_to_path(&path).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("bookmarks"));
        assert_eq!(StudyStore::load_from_path(&path).unwrap(), store);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn ribbons_are_laid_moved_renamed_and_taken_out() {
        let mut store = StudyStore::new();
        let first = store.add_ribbon(" Evening ", PassageRef::chapter("JHN", 3), "eng_kjv");
        let second = store.add_ribbon("Group", PassageRef::chapter("ROM", 1), "eng_kjv");
        assert_ne!(first, second);
        assert!(store.ribbon(&second).unwrap().used_at > store.ribbon(&first).unwrap().used_at);
        store.move_ribbon(&first, PassageRef::chapter("JHN", 4), "lat_clv");
        let moved = store.ribbon(&first).unwrap();
        assert_eq!((moved.label.as_str(), moved.passage.chapter, moved.translation.as_str()), ("Evening", 4, "lat_clv"));
        assert!(moved.used_at > store.ribbon(&second).unwrap().used_at);
        store.rename_ribbon(&first, "  ");
        assert_eq!(store.ribbon(&first).unwrap().label, "Evening");
        store.rename_ribbon(&first, "Morning");
        let (at, taken) = store.remove_ribbon(&first).unwrap();
        assert_eq!((at, taken.label.as_str(), store.ribbons.len()), (0, "Morning", 1));
        assert!(store.remove_ribbon(&first).is_none());
    }

    #[test]
    fn history_deduplicates_and_caps_at_50() {
        let mut store = StudyStore::new();

        for ch in 1..=60u16 {
            store.record_history(PassageRef::chapter("PSA", ch), format!("Psalm {ch}"));
        }
        assert_eq!(store.history.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(store.history[0].passage.chapter, 60);
        assert_eq!(store.history[49].passage.chapter, 11);

        // Re-visiting an existing entry moves it to front without duplicating
        store.record_history(PassageRef::chapter("psa", 23), "Psalm 23");
        assert_eq!(store.history.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(store.history[0].passage.chapter, 23);
        assert_eq!(
            store
                .history
                .iter()
                .filter(|h| h.passage.storage_key() == "PSA:23")
                .count(),
            1
        );
    }

    #[test]
    fn json_persistence_round_trip() {
        let path = unique_temp_path("roundtrip");

        // Non-existent file loads as empty store
        let empty = StudyStore::load_from_path(&path).expect("load missing");
        assert_eq!(empty, StudyStore::new());

        let mut store = StudyStore::new();
        store.set_highlight(&PassageRef::verse("GEN", 1, 1), HighlightColor::Sky);
        store.set_highlight(
            &PassageRef::verse_range("ROM", 8, 28, 30),
            HighlightColor::Lavender,
        );
        store.upsert_note(PassageRef::verse("JHN", 3, 16), "John", "Key verse.");
        store.add_ribbon("Psalms", PassageRef::chapter("PSA", 23), "eng_kjv");
        store.add_favourite(PassageRef::verse_range("JHN", 1, 1, 5), "eng_kjv", "In the beginning");
        store.record_history(PassageRef::chapter("GEN", 1), "Genesis 1");

        store.save_to_path(&path).expect("save store");
        let loaded = StudyStore::load_from_path(&path).expect("reload store");

        assert_eq!(loaded, store);

        // Clean up temp directory
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
