use crate::models::PassageRef;
use crate::study::{Bookmark, HistoryEntry, VerseNote, canonical_book_name, parse_reference};
use crate::theme::{HighlightColor, Theme};
use gpui::{
    App, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div,
    hsla, prelude::*, px,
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

/// Properties for the contextual toolbar shown when a verse or range is selected.
pub struct VerseActionBarProps {
    pub theme: Theme,
    pub reference_label: String,
    pub active_highlight: Option<HighlightColor>,
    pub has_note: bool,
    pub is_bookmarked: bool,
    pub on_highlight: Option<HighlightCallback>,
    pub on_clear_highlight: Option<ActionCallback>,
    pub on_note: Option<ActionCallback>,
    pub on_toggle_bookmark: Option<ActionCallback>,
    pub on_commentary: Option<ActionCallback>,
    pub on_memorize: Option<ActionCallback>,
    pub on_dismiss: Option<ActionCallback>,
}

/// Render the sleek contextual verse action bar matching `DESIGN.md`:
/// - Reference pill
/// - 5 circular `HighlightColor` swatches + Clear highlight button
/// - Add/Edit Note button
/// - Bookmark toggle button
/// - **Commentary** button
/// - **Memorize** button
pub fn render_verse_action_bar(props: VerseActionBarProps) -> impl IntoElement {
    let theme = props.theme;
    let active_hl = props.active_highlight;
    let on_highlight = props.on_highlight;
    let on_clear = props.on_clear_highlight;
    let on_note = props.on_note;
    let on_bookmark = props.on_toggle_bookmark;
    let on_commentary = props.on_commentary;
    let on_memorize = props.on_memorize;
    let on_dismiss = props.on_dismiss;

    let swatches = HighlightColor::ALL.into_iter().map(|color| {
        let is_active = active_hl == Some(color);
        let swatch_bg = theme.highlight_bg(color);
        let cb = on_highlight.clone();
        let id = SharedString::from(format!("hl-swatch-{}", color.label().to_lowercase()));

        div()
            .id(id)
            .w(px(20.0))
            .h(px(20.0))
            .rounded(px(999.0))
            .bg(swatch_bg)
            .border_2()
            .border_color(if is_active { theme.accent } else { theme.border })
            .cursor_pointer()
            .hover(move |s| s.border_color(theme.accent))
            .on_click(move |_event, window, cx| {
                if let Some(ref f) = cb {
                    f(color, window, cx);
                }
            })
    });

    let clear_btn = div()
        .id("hl-clear-btn")
        .px(px(7.0))
        .py(px(3.0))
        .rounded(px(5.0))
        .text_xs()
        .text_color(if active_hl.is_some() {
            theme.text_secondary
        } else {
            theme.text_muted
        })
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover).text_color(theme.text_primary))
        .on_click(move |_event, window, cx| {
            if let Some(ref f) = on_clear {
                f(window, cx);
            }
        })
        .child("Clear");

    let note_label = if props.has_note { "Edit Note" } else { "Note" };
    let note_btn = render_action_pill(
        "verse-action-note",
        note_label,
        props.has_note,
        theme,
        on_note,
    );

    let bookmark_label = if props.is_bookmarked {
        "Bookmarked"
    } else {
        "Bookmark"
    };
    let bookmark_btn = render_action_pill(
        "verse-action-bookmark",
        bookmark_label,
        props.is_bookmarked,
        theme,
        on_bookmark,
    );

    let commentary_btn = render_action_pill(
        "verse-action-commentary",
        "Commentary",
        false,
        theme,
        on_commentary,
    );

    let memorize_btn = div()
        .id("verse-action-memorize")
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(theme.bg_accent_soft)
        .border_1()
        .border_color(theme.border)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.accent)
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .on_click(move |_event, window, cx| {
            if let Some(ref f) = on_memorize {
                f(window, cx);
            }
        })
        .child("Memorize");

    div()
        .id("verse-action-bar")
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(10.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        // Left: reference pill + highlight swatches + clear
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .bg(theme.bg_accent_soft)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child(props.reference_label),
                )
                .child(render_divider(theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(swatches)
                        .child(clear_btn),
                ),
        )
        // Right: Note, Bookmark, Commentary, Memorize, optional Dismiss
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(note_btn)
                .child(bookmark_btn)
                .child(commentary_btn)
                .child(memorize_btn)
                .when_some(on_dismiss, |d, dismiss_cb| {
                    d.child(
                        div()
                            .id("verse-action-dismiss")
                            .px(px(6.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .text_xs()
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(theme.bg_surface_hover).text_color(theme.text_primary)
                            })
                            .on_click(move |_event, window, cx| {
                                dismiss_cb(window, cx);
                            })
                            .child("×"),
                    )
                }),
        )
}

fn render_action_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    theme: Theme,
    callback: Option<ActionCallback>,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border)
        .text_xs()
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .when(active, |d| {
            d.bg(theme.bg_accent_soft).text_color(theme.accent)
        })
        .when(!active, |d| {
            d.bg(theme.bg_app)
                .text_color(theme.text_secondary)
                .hover(move |s| s.bg(theme.bg_surface_hover).text_color(theme.text_primary))
        })
        .cursor_pointer()
        .on_click(move |_event, window, cx| {
            if let Some(ref f) = callback {
                f(window, cx);
            }
        })
        .child(label)
}

fn render_divider(theme: Theme) -> impl IntoElement {
    div().w(px(1.0)).h(px(16.0)).bg(theme.border)
}

// =============================================================================
// 2. Bookmarks Sidebar List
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
                let subtitle = bm.created_at.format("%b %d, %Y").to_string();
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
                let updated = note.updated_at.format("%b %d, %Y").to_string();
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

/// A single text search match displayed in the Quick Search overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResultItem {
    pub passage: PassageRef,
    pub reference_label: String,
    pub snippet: String,
}

/// Properties for the `Cmd+K` Quick Jump & Search overlay modal.
pub struct SearchModalProps<'a> {
    pub theme: Theme,
    pub query: &'a str,
    pub results: &'a [SearchResultItem],
    pub recent: &'a [HistoryEntry],
    pub on_jump_passage: Option<PassageCallback>,
    pub on_clear_query: Option<ActionCallback>,
    pub on_close: Option<ActionCallback>,
}

/// Render a calm `Cmd+K`-style Quick Jump & Search overlay showing:
/// - Search input display with `Cmd+K` / `Esc` hints
/// - Direct passage jump card parsed via [`parse_reference`]
/// - Text search results list (or recent passages when query is empty)
pub fn render_search_modal(props: SearchModalProps<'_>) -> impl IntoElement {
    let theme = props.theme;
    let query_trimmed = props.query.trim();
    let parsed_jump = parse_reference(query_trimmed);
    let on_jump = props.on_jump_passage;
    let on_clear = props.on_clear_query;
    let on_close = props.on_close;
    let backdrop_close = on_close.clone();

    let direct_jump_section = parsed_jump.map(|passage| {
        let label = format_passage_ref(&passage, None);
        let key = passage.storage_key();
        let jump_cb = on_jump.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .px(px(4.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child("Direct Passage Jump"),
            )
            .child(
                div()
                    .id("search-direct-jump-row")
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(8.0))
                    .bg(theme.bg_accent_soft)
                    .border_1()
                    .border_color(theme.accent)
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.bg_surface_hover))
                    .on_click(move |_event, window, cx| {
                        if let Some(ref f) = jump_cb {
                            f(passage.clone(), window, cx);
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.accent)
                                    .child(format!("Go to {label}")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(key),
                            ),
                    )
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.bg_surface)
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .child("Enter ↵"),
                    ),
            )
    });

    let results_section = if !props.results.is_empty() {
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(4.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child(format!("Matching Verses ({})", props.results.len())),
                )
                .children(props.results.iter().enumerate().map(|(idx, item)| {
                    let passage = item.passage.clone();
                    let jump_cb = on_jump.clone();
                    let row_id = SharedString::from(format!("search-result-{idx}"));

                    div()
                        .id(row_id)
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(7.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(move |_event, window, cx| {
                            if let Some(ref f) = jump_cb {
                                f(passage.clone(), window, cx);
                            }
                        })
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .child(item.reference_label.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .line_height(px(20.0))
                                .text_color(theme.text_primary)
                                .child(truncate_preview(&item.snippet, 160)),
                        )
                })),
        )
    } else if query_trimmed.is_empty() && !props.recent.is_empty() {
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(4.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("Recent Passages"),
                )
                .children(props.recent.iter().take(6).enumerate().map(|(idx, entry)| {
                    let passage = entry.passage.clone();
                    let label = if entry.label.trim().is_empty() {
                        format_passage_ref(&entry.passage, None)
                    } else {
                        entry.label.clone()
                    };
                    let jump_cb = on_jump.clone();
                    let row_id = SharedString::from(format!("search-recent-{idx}"));

                    div()
                        .id(row_id)
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(7.0))
                        .bg(theme.bg_app)
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(move |_event, window, cx| {
                            if let Some(ref f) = jump_cb {
                                f(passage.clone(), window, cx);
                            }
                        })
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(entry.passage.storage_key()),
                        )
                })),
        )
    } else if !query_trimmed.is_empty() && direct_jump_section.is_none() {
        Some(
            div()
                .py(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child("No matching passages or verses"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("Try \"John 3:16\", \"Römer 8:28\", \"Ioannes 1:1\", or a keyword."),
                ),
        )
    } else {
        None
    };

    let input_display = if query_trimmed.is_empty() {
        div()
            .flex_1()
            .text_base()
            .text_color(theme.text_muted)
            .child("Jump to passage (e.g. John 3:16, Römer 8:28, Ps 23) or search text…")
    } else {
        div()
            .flex_1()
            .text_base()
            .text_color(theme.text_primary)
            .child(props.query.to_string())
    };

    div()
        .id("search-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.42))
        .flex()
        .items_start()
        .justify_center()
        .pt(px(72.0))
        .px(px(20.0))
        .on_click(move |_event, window, cx| {
            if let Some(ref f) = backdrop_close {
                f(window, cx);
            }
        })
        .child(
            div()
                .id("search-modal-card")
                .w_full()
                .max_w(px(580.0))
                .max_h(px(520.0))
                .rounded(px(12.0))
                .bg(theme.bg_surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Top search input bar
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(13.0))
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .child("⌘K"),
                        )
                        .child(input_display)
                        .when(!query_trimmed.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("search-clear-btn")
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                    })
                                    .on_click(move |_event, window, cx| {
                                        if let Some(ref f) = on_clear {
                                            f(window, cx);
                                        }
                                    })
                                    .child("Clear"),
                            )
                        })
                        .child(
                            div()
                                .id("search-close-btn")
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_app)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(theme.bg_surface_hover).text_color(theme.text_primary)
                                })
                                .on_click(move |_event, window, cx| {
                                    if let Some(ref f) = on_close {
                                        f(window, cx);
                                    }
                                })
                                .child("Esc"),
                        ),
                )
                // Scrollable results area
                .child(
                    div()
                        .id("search-modal-results")
                        .flex_1()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .overflow_y_scroll()
                        .when_some(direct_jump_section, |d, section| d.child(section))
                        .when_some(results_section, |d, section| d.child(section)),
                )
                // Subtle footer
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(8.0))
                        .bg(theme.bg_header)
                        .border_t_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("English · Deutsch · Latina references supported")
                        .child("↵ Jump  ·  Esc Close"),
                ),
        )
}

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
