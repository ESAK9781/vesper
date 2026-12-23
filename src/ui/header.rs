use crate::state::AppState;
use crate::ui::BibleApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};

pub fn render_header(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let translation_code = state.repo.translation().code.clone();
    let heading = state
        .current_chapter()
        .map(|ch| format!("{} {}", ch.book_name, ch.number))
        .unwrap_or_else(|| "Select a Passage".into());

    div()
        .h(px(52.0))
        .w_full()
        .px(px(16.0))
        .flex()
        .items_center()
        .justify_between()
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .id("toggle-sidebar-btn")
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            app.state.toggle_sidebar();
                            cx.notify();
                        }))
                        .child(if state.sidebar_open { "Hide Books" } else { "Books" }),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(heading),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.bg_accent_soft)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.accent)
                        .child(translation_code),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("prev-chapter-btn")
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            if app.state.prev_chapter() {
                                cx.notify();
                            }
                        }))
                        .child("Prev"),
                )
                .child(
                    div()
                        .id("next-chapter-btn")
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            if app.state.next_chapter() {
                                cx.notify();
                            }
                        }))
                        .child("Next"),
                ),
        )
}
