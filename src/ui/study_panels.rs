//! How a passage is named.

use crate::models::PassageRef;
use crate::study::canonical_book_name;

/// Format a [`PassageRef`] into a human-readable label (e.g. `"John 3:16"`, `"Romans 8:28–30"`).
pub fn format_passage_ref(passage: &PassageRef, book_name: Option<&str>) -> String {
    let name = book_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| canonical_book_name(&passage.book_id))
        .unwrap_or(passage.book_id.as_str());

    match (passage.verse, passage.verse_end) {
        (Some(start), Some(end)) if end > start => format!("{name} {}:{start}–{end}", passage.chapter),
        (Some(v), _) => format!("{name} {}:{v}", passage.chapter),
        (None, _) => format!("{name} {}", passage.chapter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_passage_references_cleanly() {
        assert_eq!(
            format_passage_ref(&PassageRef::chapter("PSA", 23), None),
            "Psalms 23"
        );
        assert_eq!(
            format_passage_ref(&PassageRef::verse("JHN", 3, 16), None),
            "John 3:16"
        );
        assert_eq!(
            format_passage_ref(&PassageRef::verse_range("ROM", 8, 28, 30), Some("Römer")),
            "Römer 8:28–30"
        );
    }
}
