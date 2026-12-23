use crate::models::{LanguageCode, PassageRef};
use crate::state::AppState;
use crate::ui::BibleApp;
use crate::ui::study_panels::{VerseActionBarProps, format_passage_ref, render_verse_action_bar};
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};
use std::rc::Rc;

pub fn render_reader(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let selected_range = state.current.selected_range();
    let entity = cx.entity().clone();
    let translation = state.current_translation();
    let trans_subtitle = format!(
        "{} · {}",
        translation.name,
        LanguageCode(translation.language.clone()).display_name()
    );

    let action_bar = selected_range.map(|(start, end)| {
        let passage = PassageRef::verse_range(&state.current.book_id, state.current.chapter, start, end);
        let book_name = state.current_chapter().map(|c| c.book_name.as_str());
        let ref_label = format_passage_ref(&passage, book_name);
        let active_hl = state
            .study
            .get_verse_highlight(&passage.book_id, passage.chapter, start);
        let has_note = state.study.note_for_passage(&passage).is_some();
        let is_bookmarked = state.study.is_bookmarked(&passage);

        let e_hl = entity.clone();
        let e_clear = entity.clone();
        let e_note = entity.clone();
        let e_bm = entity.clone();
        let e_comm = entity.clone();
        let e_mem = entity.clone();
        let e_dismiss = entity.clone();

        render_verse_action_bar(VerseActionBarProps {
            theme,
            reference_label: ref_label,
            active_highlight: active_hl,
            has_note,
            is_bookmarked,
            on_highlight: Some(Rc::new(move |color, _window, cx| {
                e_hl.update(cx, |app, cx| {
                    if let Some((s, e)) = app.state.current.selected_range() {
                        let book = app.state.current.book_id.clone();
                        let ch = app.state.current.chapter;
                        for v in s..=e {
                            app.state
                                .study
                                .set_highlight(&PassageRef::verse(book.clone(), ch, v), color);
                        }
                        let _ = app.state.study.save();
                        cx.notify();
                    }
                });
            })),
            on_clear_highlight: Some(Rc::new(move |_window, cx| {
                e_clear.update(cx, |app, cx| {
                    if let Some((s, e)) = app.state.current.selected_range() {
                        let book = app.state.current.book_id.clone();
                        let ch = app.state.current.chapter;
                        for v in s..=e {
                            app.state
                                .study
                                .clear_highlight(&PassageRef::verse(book.clone(), ch, v));
                        }
                        let _ = app.state.study.save();
                        cx.notify();
                    }
                });
            })),
            on_note: Some(Rc::new(move |_window, cx| {
                e_note.update(cx, |app, cx| {
                    let existing = app
                        .state
                        .study
                        .note_for_passage(&app.state.current)
                        .map(|n| n.body.clone())
                        .unwrap_or_default();
                    app.state.note_draft = existing;
                    app.state.note_editor_open = !app.state.note_editor_open;
                    cx.notify();
                });
            })),
            on_toggle_bookmark: Some(Rc::new(move |_window, cx| {
                e_bm.update(cx, |app, cx| {
                    let label = app
                        .state
                        .current_chapter()
                        .map(|c| format_passage_ref(&app.state.current, Some(&c.book_name)))
                        .unwrap_or_else(|| format_passage_ref(&app.state.current, None));
                    let added = app
                        .state
                        .study
                        .toggle_bookmark(app.state.current.clone(), label.clone());
                    let _ = app.state.study.save();
                    app.state.toast_message = Some(if added {
                        format!("Bookmarked {label}")
                    } else {
                        format!("Removed bookmark {label}")
                    });
                    cx.notify();
                });
            })),
            on_commentary: Some(Rc::new(move |_window, cx| {
                e_comm.update(cx, |app, cx| {
                    app.open_commentary_for_selection(cx);
                });
            })),
            on_memorize: Some(Rc::new(move |_window, cx| {
                e_mem.update(cx, |app, cx| {
                    let _ = app.state.save_selected_verse_to_memorize();
                    cx.notify();
                });
            })),
            on_dismiss: Some(Rc::new(move |_window, cx| {
                e_dismiss.update(cx, |app, cx| {
                    app.state.select_verse(None, false);
                    cx.notify();
                });
            })),
        })
    });

    let note_editor = state.note_editor_open.then(|| {
        let draft_display = if state.note_draft.is_empty() {
            "Type your study note… (Press Enter to save, Esc to cancel)".to_string()
        } else {
            state.note_draft.clone()
        };
        let is_empty = state.note_draft.is_empty();

        div()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(theme.bg_surface)
            .border_1()
            .border_color(theme.accent)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.accent)
                    .child("Study Note"),
            )
            .child(
                div()
                    .min_h(px(44.0))
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_app)
                    .text_sm()
                    .text_color(if is_empty {
                        theme.text_muted
                    } else {
                        theme.text_primary
                    })
                    .child(draft_display),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("note-cancel-btn")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.state.note_editor_open = false;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("note-save-btn")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(theme.accent)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.bg_surface)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.save_note_draft(cx);
                            }))
                            .child("Save Note"),
                    ),
            )
    });

    let content = if state.chapter_loading && state.current_chapter().is_none() {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme.text_muted)
            .child("Loading chapter…")
            .into_any_element()
    } else if let Some(chapter) = state.current_chapter().cloned() {
        let book_id = chapter.book_id.clone();
        let ch_num = chapter.number;

        div()
            .w_full()
            .min_w_0()
            .max_w(px(720.0))
            .mx_auto()
            .py(px(36.0))
            .px(px(28.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .pb(px(14.0))
                    .mb(px(6.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child(format!("{} {}", chapter.book_name, chapter.number)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child(trans_subtitle),
                    ),
            )
            .when_some(action_bar, |d, bar| d.child(bar))
            .when_some(note_editor, |d, ed| d.child(ed))
            .children(chapter.verses.into_iter().map(|verse| {
                let verse_num = verse.number;
                let is_selected = selected_range
                    .is_some_and(|(s, e)| verse_num >= s && verse_num <= e);
                let hl_color = state.study.get_verse_highlight(&book_id, ch_num, verse_num);
                let v_ref = PassageRef::verse(book_id.clone(), ch_num, verse_num);
                let has_note = state.study.note_for_passage(&v_ref).is_some();
                let is_bm = state.study.is_bookmarked(&v_ref);
                let elem_id = SharedString::from(format!("verse-{verse_num}"));

                div()
                    .id(elem_id)
                    .w_full()
                    .min_w_0()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .border_1()
                    .border_color(if is_selected {
                        theme.accent
                    } else {
                        gpui::hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .when_some(hl_color, |d, color| d.bg(theme.highlight_bg(color)))
                    .when(hl_color.is_none() && is_selected, |d| {
                        d.bg(theme.bg_accent_soft)
                    })
                    .when(hl_color.is_none() && !is_selected, |d| {
                        d.hover(move |s| s.bg(theme.bg_surface_hover))
                    })
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _window, cx| {
                        let extend = event.modifiers().shift;
                        app.state.select_verse(Some(verse_num), extend);
                        if app.state.commentary_open {
                            app.refresh_commentary_if_needed(cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(26.0))
                            .flex_shrink_0()
                            .pt(px(3.0))
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.accent)
                                    .child(verse.number.to_string()),
                            )
                            .when(is_bm || has_note, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(if has_note { "✎" } else { "★" }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .line_height(px(27.0))
                            .text_color(theme.text_primary)
                            .child(verse.text),
                    )
            }))
            .into_any_element()
    } else {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .child("No passage loaded.")
            .into_any_element()
    };

    div()
        .id("reader-pane")
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme.bg_app)
        .overflow_y_scroll()
        .child(content)
}
