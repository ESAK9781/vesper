use crate::data::{BibleRepository, SampleBibleRepository};
use crate::models::{Book, Chapter, PassageRef};
use crate::theme::Theme;
use std::sync::Arc;

/// Core application state shared across UI views.
pub struct AppState {
    pub repo: Arc<dyn BibleRepository>,
    pub current: PassageRef,
    pub sidebar_open: bool,
    pub theme: Theme,
}

impl AppState {
    pub fn new(repo: Arc<dyn BibleRepository>) -> Self {
        let first_book = repo
            .books()
            .first()
            .map(|b| b.id.clone())
            .unwrap_or_else(|| "gen".into());

        Self {
            repo,
            current: PassageRef::chapter(first_book, 1),
            sidebar_open: true,
            theme: Theme::default(),
        }
    }

    pub fn with_sample_data() -> Self {
        Self::new(Arc::new(SampleBibleRepository::new()))
    }

    pub fn books(&self) -> &[Book] {
        self.repo.books()
    }

    pub fn current_chapter(&self) -> Option<Chapter> {
        self.repo.chapter(&self.current.book_id, self.current.chapter)
    }

    pub fn select_book(&mut self, book_id: &str) {
        if self.repo.book_by_id(book_id).is_some() {
            self.current = PassageRef::chapter(book_id, 1);
        }
    }

    pub fn select_chapter(&mut self, book_id: &str, chapter: u16) {
        if let Some(book) = self.repo.book_by_id(book_id) {
            let clamped = chapter.clamp(1, book.chapter_count.max(1));
            self.current = PassageRef::chapter(book_id, clamped);
        }
    }

    pub fn select_verse(&mut self, verse: Option<u16>) {
        self.current.verse = verse;
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
    }

    /// Navigate to the next chapter (or first chapter of the next book).
    pub fn next_chapter(&mut self) -> bool {
        let books = self.repo.books();
        let Some(idx) = books.iter().position(|b| b.id == self.current.book_id) else {
            return false;
        };

        if self.current.chapter < books[idx].chapter_count {
            self.current.chapter += 1;
            self.current.verse = None;
            return true;
        }

        if idx + 1 < books.len() {
            self.current = PassageRef::chapter(books[idx + 1].id.clone(), 1);
            return true;
        }

        false
    }

    /// Navigate to the previous chapter (or last chapter of the previous book).
    pub fn prev_chapter(&mut self) -> bool {
        let books = self.repo.books();
        let Some(idx) = books.iter().position(|b| b.id == self.current.book_id) else {
            return false;
        };

        if self.current.chapter > 1 {
            self.current.chapter -= 1;
            self.current.verse = None;
            return true;
        }

        if idx > 0 {
            let prev_book = &books[idx - 1];
            self.current = PassageRef::chapter(prev_book.id.clone(), prev_book.chapter_count.max(1));
            return true;
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_moves_between_books() {
        let mut state = AppState::with_sample_data();
        assert_eq!(state.current.book_id, "gen");
        assert!(!state.prev_chapter());

        assert!(state.next_chapter());
        assert_eq!(state.current.book_id, "psa");

        assert!(state.prev_chapter());
        assert_eq!(state.current.book_id, "gen");
    }
}
