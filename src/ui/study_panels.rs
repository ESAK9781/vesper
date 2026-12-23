use crate::models::PassageRef;
use crate::study::{Bookmark, VerseNote, canonical_book_name};
use crate::theme::{HighlightColor, Theme};
use gpui::{
    App, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

/// Callback invoked when a simple action button is clicked.
pub type ActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Callback invoked when a highlight color swatch is selected.
pub type HighlightCallback = Rc<dyn Fn(HighlightColor, &mut Window, &mut App)>;

/// Callback invoked when a passage is chosen to navigate to.
pub type PassageCallback = Rc<dyn Fn(PassageRef, &mut Window, &mut App)>;

/// Callback invoked when an item (bookmark or note) is targeted by ID.
pub type IdCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;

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

// =============================================================================
// 1. Contextual Verse Action Bar
// =============================================================================

/// Properties for the sidebar bookmarks view.
pub struct BookmarksListProps<'a> {
    pub theme: Theme,
    pub bookmarks: &'a [Bookmark],
    pub on_select: Option<PassageCallback>,
    pub on_remove: Option<IdCallback>,
}

/// Render the calm sidebar bookmarks list for jumping to or removing bookmarks.
pub fn render_bookmarks_list(props: BookmarksListProps<'_>) -> impl IntoElement {
    let theme = props.theme;
    let count = props.bookmarks.len();
    let on_select = props.on_select;
    let on_remove = props.on_remove;

    let body = if props.bookmarks.is_empty() {
        div()
            .px(px(12.0))
            .py(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child("No bookmarks yet"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("Select any verse to save a bookmark."),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(props.bookmarks.iter().map(|bm| {
                let passage = bm.passage.clone();
                let bm_id = bm.id.clone();
                let title = if bm.label.trim().is_empty() {
                    format_passage_ref(&bm.passage, None)
                } else {
                    bm.label.clone()
                };
                let subtitle = bm.created_at.with_timezone(&chrono::Local).format("%b %d, %Y").to_string();
                let row_id = SharedString::from(format!("bookmark-row-{}", bm.id));
                let del_id = SharedString::from(format!("bookmark-del-{}", bm.id));
                let select_cb = on_select.clone();
                let remove_cb = on_remove.clone();

                div()
                    .id(row_id)
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(7.0))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.bg_surface_hover))
                    .on_click(move |_event, window, cx| {
                        if let Some(ref f) = select_cb {
                            f(passage.clone(), window, cx);
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        div()
                            .id(del_id)
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_xs()
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_app).text_color(theme.danger))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_event, window, cx| {
                                cx.stop_propagation();
                                if let Some(ref f) = remove_cb {
                                    f(bm_id.clone(), window, cx);
                                }
                            })
                            .child("×"),
                    )
            }))
    };

    div()
        .id("bookmarks-list-panel")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(render_panel_header("Bookmarks", count, theme))
        .child(body)
}

// =============================================================================
// 3. Notes Sidebar List
// =============================================================================

/// Properties for the sidebar notes view.
pub struct NotesListProps<'a> {
    pub theme: Theme,
    pub notes: &'a [VerseNote],
    pub on_select: Option<PassageCallback>,
    pub on_delete: Option<IdCallback>,
}

/// Render the calm sidebar notes list for reading, jumping to, or deleting notes.
pub fn render_notes_list(props: NotesListProps<'_>) -> impl IntoElement {
    let theme = props.theme;
    let count = props.notes.len();
    let on_select = props.on_select;
    let on_delete = props.on_delete;

    let body = if props.notes.is_empty() {
        div()
            .px(px(12.0))
            .py(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child("No notes yet"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("Click a verse and choose Note to record thoughts."),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(props.notes.iter().map(|note| {
                let passage = note.passage.clone();
                let note_id = note.id.clone();
                let ref_label = format_passage_ref(&note.passage, Some(&note.book_name));
                let updated = note.updated_at.with_timezone(&chrono::Local).format("%b %d, %Y").to_string();
                let body_preview = truncate_preview(&note.body, 140);
                let card_id = SharedString::from(format!("note-card-{}", note.id));
                let del_id = SharedString::from(format!("note-del-{}", note.id));
                let select_cb = on_select.clone();
                let delete_cb = on_delete.clone();

                div()
                    .id(card_id)
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.bg_surface_hover))
                    .on_click(move |_event, window, cx| {
                        if let Some(ref f) = select_cb {
                            f(passage.clone(), window, cx);
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(theme.bg_accent_soft)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.accent)
                                    .child(ref_label),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(updated),
                                    )
                                    .child(
                                        div()
                                            .id(del_id)
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                s.bg(theme.bg_app).text_color(theme.danger)
                                            })
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(move |_event, window, cx| {
                                                cx.stop_propagation();
                                                if let Some(ref f) = delete_cb {
                                                    f(note_id.clone(), window, cx);
                                                }
                                            })
                                            .child("Delete"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .line_height(px(20.0))
                            .text_color(theme.text_primary)
                            .child(body_preview),
                    )
            }))
    };

    div()
        .id("notes-list-panel")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(render_panel_header("Notes", count, theme))
        .child(body)
}

fn render_panel_header(title: &'static str, count: usize, theme: Theme) -> impl IntoElement {
    div()
        .px(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child(title),
        )
        .child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(999.0))
                .bg(theme.bg_surface)
                .border_1()
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.text_muted)
                .child(count.to_string()),
        )
}

// =============================================================================
// 4. Cmd+K Quick Jump & Search Modal
// =============================================================================

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", truncated.trim_end())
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

    #[test]
    fn truncates_long_previews_on_char_boundaries() {
        assert_eq!(truncate_preview("Short text", 20), "Short text");
        let german = "Übung macht den Meister — und die Schrift bleibt ewig bestehen.";
        let preview = truncate_preview(german, 16);
        assert!(preview.ends_with('…'));
        assert!(preview.chars().count() <= 16);
    }
}
