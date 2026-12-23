//! What a search finds, and where it is told to look.

use super::helloao::{canonical_book_order, normalize_book_id, testament_for_book};
use crate::models::{Book, Testament};
use std::collections::BTreeSet;

/// A single full-text search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub translation_id: String,
    pub book_id: String,
    pub book_name: String,
    pub chapter: u16,
    pub verse: u16,
    pub text: String,
    /// It has the words searched for just as they were typed.
    pub exact: bool,
}

/// Narrows a search. The default lets everything through.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilter {
    pub testament: Option<Testament>,
    /// Ids of the books to look in; none means all of them.
    pub books: BTreeSet<String>,
    /// Only the words exactly as typed, not the same words scattered.
    pub phrase: bool,
}

impl SearchFilter {
    pub fn is_active(&self) -> bool {
        *self != Self::default()
    }

    pub fn allows(&self, book_id: &str) -> bool {
        let id = normalize_book_id(book_id);
        if !self.books.is_empty() {
            return self.books.contains(&id);
        }
        self.testament.is_none_or(|t| testament_for_book(&id) == t)
    }

    /// Changes the part of the Bible, letting go of books outside it.
    pub fn set_testament(&mut self, testament: Option<Testament>) {
        self.testament = testament;
        self.books.retain(|id| testament.is_none_or(|t| testament_for_book(id) == t));
    }

    pub fn toggle_book(&mut self, book_id: &str) {
        let id = normalize_book_id(book_id);
        if !self.books.remove(&id) {
            self.books.insert(id);
        }
    }

    /// The filter in a few words, such as "Genesis, Exodus and 3 more".
    pub fn summary(&self, books: &[Book]) -> String {
        let mut names: Vec<&str> = books
            .iter()
            .filter(|b| self.books.contains(&b.id))
            .map(|b| b.name.as_str())
            .collect();
        let more = names.len().saturating_sub(2);
        if more > 1 {
            names.truncate(2);
        }
        let mut text = if !names.is_empty() {
            names.join(", ")
        } else if let Some(testament) = self.testament {
            testament.to_string()
        } else {
            String::new()
        };
        if more > 1 {
            text.push_str(&format!(" and {more} more"));
        }
        if self.phrase {
            text.push_str(if text.is_empty() { "Exact phrase" } else { ", exact phrase" });
        }
        text
    }
}

/// Puts the finds of several translations in one order: exact ones first, then
/// that of the Bible.
pub fn in_order(mut hits: Vec<SearchHit>, limit: usize) -> Vec<SearchHit> {
    hits.sort_by_cached_key(|h| {
        let part = match testament_for_book(&h.book_id) {
            Testament::Old => 0,
            Testament::Deuterocanon => 1,
            Testament::New => 2,
        };
        (!h.exact, part, canonical_book_order(&h.book_id), h.chapter, h.verse)
    });
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_narrows_by_part_and_by_book() {
        let mut filter = SearchFilter::default();
        assert!(!filter.is_active() && filter.allows("GEN") && filter.allows("tob"));
        filter.toggle_book("GEN");
        filter.toggle_book("JHN");
        assert!(filter.allows("JHN") && !filter.allows("MRK"));
        filter.set_testament(Some(Testament::New));
        assert!(!filter.allows("GEN") && filter.allows("JHN") && !filter.allows("MRK"));
        filter.toggle_book("jhn");
        assert!(filter.allows("MRK") && !filter.allows("TOB"));
        assert_eq!(filter.summary(&[]), "New Testament");
        filter.phrase = true;
        assert_eq!(filter.summary(&[]), "New Testament, exact phrase");
    }

    #[test]
    fn finds_are_put_in_the_order_of_the_bible() {
        let hit = |book: &str, exact| SearchHit {
            translation_id: String::new(),
            book_id: book.into(),
            book_name: book.into(),
            chapter: 1,
            verse: 1,
            text: String::new(),
            exact,
        };
        let hits = vec![hit("JHN", false), hit("TOB", false), hit("MAL", false), hit("REV", true)];
        let ids: Vec<_> = in_order(hits, 3).into_iter().map(|h| h.book_id).collect();
        assert_eq!(ids, ["REV", "MAL", "TOB"]);
    }
}
