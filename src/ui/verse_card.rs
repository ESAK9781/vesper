//! What can be done with the selected verses, pinned to the bottom of the page.

use crate::models::PassageRef;
use crate::theme::HighlightColor;
use crate::ui::BibleApp;
use crate::ui::commentary_panel::COMMENTARY_PANEL_OPEN_WIDTH;
use crate::ui::sidebar::SIDEBAR_OPEN_WIDTH;
use crate::ui::kit::{Icon, Layout, heading, icon, icon_button, primary_button, quiet_button};
use crate::ui::flow::VerseId;
use crate::ui::places::Undo;
use gpui::{
    AnyElement, Animation, AnimationExt, ClickEvent, ClipboardItem, Context, FontWeight,
    IntoElement, ParentElement, Styled, Window, div, ease_out_quint, prelude::*, px,
};
use std::time::Duration;

impl BibleApp {
    pub fn tap_verse(&mut self, verse: u16, extend: bool, cx: &mut Context<Self>) {
        self.tap_verse_in(None, (self.state.current.chapter, verse), extend, cx);
    }

    /// Selects a verse of the main text, or of a translation alongside.
    pub fn tap_verse_in(
        &mut self,
        side: Option<usize>,
        (chapter, verse): VerseId,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        self.keep_note(cx);
        match side {
            Some(side) => self.state.select_side_verse(side, chapter, verse, extend),
            None => self.state.select_verse(Some(verse), extend),
        }
        if self.state.commentary_open && self.state.current.verse.is_some() {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    /// Lets go of the selected verses, for a tap elsewhere.
    pub fn close_verse_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.current.verse.is_none() {
            return;
        }
        if self.state.note_editor_open && self.state.overlay.is_none() {
            self.focus_page(window, cx);
        }
        self.keep_note(cx);
        self.state.select_verse(None, false);
        cx.notify();
    }

    /// Saves what has been written in an open note before it is closed by
    /// something other than its own buttons.
    pub(super) fn keep_note(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.state.note_editor_open) {
            return;
        }
        let body = self.note_input.read(cx).text().trim().to_string();
        let saved = self.state.study.note_for_passage(&self.state.current);
        if !body.is_empty() && saved.is_none_or(|n| n.body != body) {
            self.write_note(body);
            self.toast("Note saved", cx);
        }
    }

    fn write_note(&mut self, body: String) {
        let current = self.state.current.clone();
        let book = self
            .state
            .current_chapter()
            .map_or_else(|| current.book_id.clone(), |c| c.book_name.clone());
        self.state.study.upsert_note(current, book, body);
        let _ = self.state.study.save();
    }

    fn selected_verses(&self) -> Vec<PassageRef> {
        let current = &self.state.current;
        current
            .selected_range()
            .map(|(s, e)| {
                (s..=e)
                    .map(|v| PassageRef::verse(current.book_id.clone(), current.chapter, v))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Applies a colour, or removes it when every verse already has it.
    fn highlight_selection(&mut self, color: HighlightColor, cx: &mut Context<Self>) {
        let verses = self.selected_verses();
        let study = &mut self.state.study;
        let all_set = verses
            .iter()
            .all(|v| study.get_verse_highlight(&v.book_id, v.chapter, v.verse.unwrap_or(0)) == Some(color));
        for verse in &verses {
            if all_set {
                study.clear_highlight(verse);
            } else {
                study.set_highlight(verse, color);
            }
        }
        let _ = study.save();
        cx.notify();
    }

    /// Puts the selected verses into the memory deck, or takes them out again.
    /// What was learned comes back with them if that was a mistake.
    pub fn toggle_selection_memorized(&mut self, cx: &mut Context<Self>) {
        match self.state.forget_selection() {
            Some((at, item)) => {
                let message = format!("Took {} out of Memorize", item.title);
                self.toast_with_undo(message, Undo::Memory(at, item), cx);
            }
            None => {
                let (Ok(message) | Err(message)) = self.state.save_selected_verse_to_memorize();
                self.toast(message, cx);
            }
        }
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some((_, text)) = self.state.selected_verse_text() else {
            return;
        };
        let Some(picked) = self.state.picked() else {
            return;
        };
        let (label, code) = (picked.title(), &picked.translation.code);
        cx.write_to_clipboard(ClipboardItem::new_string(format!("{text}\n{label} ({code})")));
        self.toast(format!("Copied {label}"), cx);
    }

    fn open_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self
            .state
            .study
            .note_for_passage(&self.state.current)
            .map(|n| n.body.clone())
            .unwrap_or_default();
        self.state.note_editor_open = true;
        self.note_input.update(cx, |input, cx| {
            input.set_text(&body, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body = self.note_input.read(cx).text().trim().to_string();
        let existing = self.state.study.note_for_passage(&self.state.current).map(|n| n.id.clone());
        if !body.is_empty() {
            self.write_note(body);
        } else if let Some(id) = existing {
            self.state.study.delete_note(&id);
            let _ = self.state.study.save();
        }
        self.state.note_editor_open = false;
        self.focus_page(window, cx);
        cx.notify();
    }

    pub fn render_verse_card(&self, layout: Layout, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picked = self.state.picked()?;
        let (_, end) = picked.passage.selected_range()?;
        let side = self.state.picked_side();
        let chapter = picked.chapter.number;
        let several = self.state.is_parallel() && !self.state.sides.is_empty();
        let theme = self.state.theme;
        let (phone, short) = (layout.phone, layout.short());
        let has_next = picked.chapter.verses.iter().any(|v| v.number == end + 1);

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(heading(picked.title(), 19.0, theme).truncate())
                    .when(several, |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(layout.small_text())
                                .text_color(theme.text_muted)
                                .child(picked.translation.name.clone()),
                        )
                    }),
            )
            .when(has_next && !self.state.note_editor_open, |d| {
                d.child(
                    div()
                        .id("add-verse")
                        .h(px(if phone { 36.0 } else { 26.0 }))
                        .px(px(9.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(layout.small_text())
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .child(icon(Icon::Plus, 13.0, theme.text_secondary))
                        .child("next verse")
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.tap_verse_in(side, (chapter, end + 1), true, cx);
                        })),
                )
            })
            .child(div().flex_1())
            .child(
                icon_button("card-close", Icon::Close, "Close", false, layout, theme).on_click(
                    cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.close_verse_menu(window, cx);
                        app.focus_page(window, cx);
                    }),
                ),
            );

        let body = if self.state.note_editor_open {
            self.render_note_editor(layout, cx).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(if short { 6.0 } else { 12.0 }))
                .child(self.render_colours(layout, cx))
                .child(self.render_actions(layout, cx))
                .into_any_element()
        };

        let card = div()
            .id("verse-card")
            .occlude()
            .bg(theme.bg_surface)
            .border_color(theme.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(if short { 4.0 } else { 10.0 }))
            .px(px(16.0))
            .pt(px(if short { 5.0 } else { 10.0 }))
            .pb(px(if short { 6.0 } else { 14.0 }))
            .map(|d| {
                if phone {
                    d.w_full().rounded_t(px(18.0)).border_t_1()
                } else {
                    d.w_full().max_w(px(540.0)).rounded(px(14.0)).border_1()
                }
            })
            .child(header)
            .child(body)
            .with_animation(
                "verse-card-rise",
                Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
                |card, t| card.mb(px((t - 1.0) * 60.0)).opacity(0.4 + 0.6 * t),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(if phone { 0.0 } else { 20.0 }))
                .when(!phone, |d| d.px(px(12.0)))
                .flex()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }

    fn render_colours(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let current = &self.state.current;
        let active = self.state.study.get_verse_highlight(
            &current.book_id,
            current.chapter,
            current.verse.unwrap_or(0),
        );
        let size = if layout.phone { 38.0 } else { 26.0 };
        div()
            .flex()
            .items_center()
            .gap(px(if layout.narrow() { 9.0 } else if layout.phone { 14.0 } else { 9.0 }))
            .children(HighlightColor::ALL.into_iter().map(|color| {
                let on = active == Some(color);
                div()
                    .id(color.label())
                    .aria_label(format!("Highlight in {}", color.label().to_lowercase()))
                    .size(px(size))
                    .rounded_full()
                    .bg(theme.highlight_bg(color))
                    .border_1()
                    .border_color(if on { theme.rubric } else { theme.accent.opacity(0.45) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .when(on, |d| d.child(icon(Icon::Check, size * 0.55, theme.rubric)))
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.highlight_selection(color, cx);
                    }))
            }))
            .child(div().flex_1())
            .child(
                icon_button("share-verses", Icon::Share, "Share or download", false, layout, theme)
                    .debug_selector(|| "share-verses".into())
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.share_selection(window, cx))),
            )
    }

    fn render_actions(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let study = &self.state.study;
        let favourite = self.state.favourite_at(&self.state.current).is_some();
        let memorized = self.state.is_selection_memorized();
        let noted = study.note_for_passage(&self.state.current).is_some();
        // Icons stand above their names where the text column is narrow.
        let beside = if self.state.commentary_open { COMMENTARY_PANEL_OPEN_WIDTH } else { 0.0 }
            + if self.state.sidebar_open { SIDEBAR_OPEN_WIDTH } else { 0.0 };
        let stacked = layout.phone || layout.width - beside < 560.0;
        let action = |label: &'static str, glyph: Icon, on: bool| {
            div()
                .id(label)
                .debug_selector(|| label.into())
                // Longer names get more room, so that they stay apart.
                .map(|d| if stacked { d.flex_auto() } else { d.flex_1().min_w_0() })
                .rounded(px(10.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover))
                .active(move |s| s.bg(theme.bg_surface_hover))
                .text_color(if on { theme.rubric } else { theme.text_secondary })
                .font_weight(FontWeight::MEDIUM)
                .map(|d| {
                    if stacked {
                        let size = if layout.narrow() { 10.0 } else { 11.0 };
                        d.h(px(if layout.short() { 48.0 } else { 54.0 })).flex_col().gap(px(3.0)).text_size(px(size)).whitespace_nowrap()
                    } else {
                        d.h(px(34.0)).gap(px(6.0)).text_size(px(12.5))
                    }
                })
                .child(icon(
                    glyph,
                    if stacked { 21.0 } else { 16.0 },
                    if on { theme.rubric } else { theme.text_secondary },
                ))
                .child(label)
        };
        div()
            .flex()
            .when(stacked, |d| d.mx(px(-8.0)))
            .gap(px(2.0))
            .child(
                action("Note", Icon::Note, noted).on_click(
                    cx.listener(|app, _: &ClickEvent, window, cx| app.open_note(window, cx)),
                ),
            )
            .child(
                action("Favourite", if favourite { Icon::StarFilled } else { Icon::Star }, favourite).on_click(
                    cx.listener(|app, _: &ClickEvent, _, cx| {
                        app.toggle_favourite(app.state.current.clone(), cx);
                    }),
                ),
            )
            .child(
                action("Copy", Icon::Copy, false)
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.copy_selection(cx))),
            )
            .child(
                action("Memorize", Icon::Brain, memorized)
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.toggle_selection_memorized(cx))),
            )
            .child(
                action("Commentary", Icon::Commentary, self.state.commentary_open).on_click(
                    cx.listener(|app, _: &ClickEvent, _, cx| app.open_commentary_for_selection(cx)),
                ),
            )
    }

    fn render_note_editor(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .id("note-scroll")
                    .w_full()
                    .min_h(px(92.0))
                    .max_h(px(layout.height * 0.3))
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(theme.bg_app)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(16.0))
                    .line_height(px(24.0))
                    .child(self.note_input.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(8.0))
                    .child(quiet_button("note-cancel", "Cancel", layout, theme).on_click(
                        cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.state.note_editor_open = false;
                            app.focus_page(window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(primary_button("note-save", "Save note", layout, theme).on_click(
                        cx.listener(|app, _: &ClickEvent, window, cx| app.save_note(window, cx)),
                    )),
            )
    }
}
