use crate::models::PassageRef;
use crate::theme::HighlightColor;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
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

/// A saved bookmark pointing to a chapter, verse, or verse range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub passage: PassageRef,
    pub label: String,
    pub created_at: DateTime<Utc>,
}

/// A recently visited passage in the user's reading history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub passage: PassageRef,
    pub label: String,
    pub visited_at: DateTime<Utc>,
}

/// Persistent store for highlights, notes, bookmarks, and reading history.
///
/// Serializes cleanly as JSON to `dirs::data_dir()/bible-app/study.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudyStore {
    #[serde(default)]
    pub highlights: HashMap<String, HighlightColor>,
    #[serde(default)]
    pub notes: Vec<VerseNote>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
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
        let store: Self = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse study store JSON at {}", path.display()))?;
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
    // Bookmarks
    // -------------------------------------------------------------------------

    /// Toggle a bookmark for `passage`.
    ///
    /// If already bookmarked (matching `storage_key()`), removes it and returns `false`.
    /// Otherwise adds it (most recent first) and returns `true`.
    pub fn toggle_bookmark(&mut self, passage: PassageRef, label: impl Into<String>) -> bool {
        let key = passage.storage_key();
        if let Some(pos) = self
            .bookmarks
            .iter()
            .position(|b| b.passage.storage_key() == key)
        {
            self.bookmarks.remove(pos);
            return false;
        }

        let now = Utc::now();
        let id = format!("bm-{}-{}", key.to_lowercase(), now.timestamp_millis());
        self.bookmarks.insert(
            0,
            Bookmark {
                id,
                passage,
                label: label.into(),
                created_at: now,
            },
        );
        true
    }

    /// Check whether `passage` is currently bookmarked.
    pub fn is_bookmarked(&self, passage: &PassageRef) -> bool {
        let key = passage.storage_key();
        self.bookmarks
            .iter()
            .any(|b| b.passage.storage_key() == key)
    }

    /// Remove a bookmark by its `id`. Returns `true` if a bookmark was removed.
    pub fn remove_bookmark(&mut self, id: &str) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.id != id);
        self.bookmarks.len() < before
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

    #[test]
    fn bookmarks_toggle_check_and_remove() {
        let mut store = StudyStore::new();
        let ps23 = PassageRef::chapter("PSA", 23);
        let jhn1 = PassageRef::verse_range("JHN", 1, 1, 5);

        assert!(!store.is_bookmarked(&ps23));
        assert!(store.toggle_bookmark(ps23.clone(), "Psalm 23"));
        assert!(store.is_bookmarked(&ps23));
        assert!(store.is_bookmarked(&PassageRef::chapter("psa", 23)));

        assert!(store.toggle_bookmark(jhn1.clone(), "John 1:1–5"));
        assert_eq!(store.bookmarks.len(), 2);
        // Most recent bookmark is first
        assert_eq!(store.bookmarks[0].passage.storage_key(), "JHN:1:1-5");

        // Toggle off
        assert!(!store.toggle_bookmark(ps23.clone(), "Psalm 23"));
        assert!(!store.is_bookmarked(&ps23));
        assert_eq!(store.bookmarks.len(), 1);

        // Remove by id
        let bm_id = store.bookmarks[0].id.clone();
        assert!(store.remove_bookmark(&bm_id));
        assert!(!store.remove_bookmark(&bm_id));
        assert!(store.bookmarks.is_empty());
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
        store.toggle_bookmark(PassageRef::chapter("PSA", 23), "Psalm 23");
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
