use crate::models::{AppTab, LanguageCode};
use crate::state::AppState;
use crate::ui::BibleApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};

pub fn render_header(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let is_read = state.active_tab == AppTab::Read;
    let translation = state.current_translation();
    let trans_badge = format!(
        "{} · {}",
        translation.code,
        LanguageCode(translation.language.clone()).badge()
    );
    let heading = state
        .current_chapter()
        .map(|ch| format!("{} {}", ch.book_name, ch.number))
        .unwrap_or_else(|| format!("{} {}", state.current.book_id, state.current.chapter));

    div()
        .h(px(56.0))
        .w_full()
        .px(px(16.0))
        .flex()
        .items_center()
        .justify_between()
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            // Left: Brand emblem + sidebar toggle + passage & translation pills
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(render_logo_mark(theme))
                .when(is_read, |d| {
                    d.child(
                        div()
                            .id("toggle-sidebar-btn")
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_surface)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(theme.bg_surface_hover)
                                    .text_color(theme.text_primary)
                            })
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.toggle_sidebar(cx);
                            }))
                            .child(if state.sidebar_open {
                                "Hide"
                            } else {
                                "Sidebar"
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(heading),
                    )
                    .child(
                        div()
                            .id("open-library-btn")
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_accent_soft)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.open_library_modal(cx);
                            }))
                            .child(trans_badge),
                    )
                }),
        )
        .child(
            // Center: Segmented Read | Memorize switcher
            div()
                .p(px(3.0))
                .rounded(px(8.0))
                .bg(theme.bg_sidebar)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(render_tab_pill("tab-read", "Read", AppTab::Read, state.active_tab, theme, cx))
                .child(render_tab_pill(
                    "tab-memorize",
                    "Memorize",
                    AppTab::Memorize,
                    state.active_tab,
                    theme,
                    cx,
                )),
        )
        .child(
            // Right: Quick Search, Commentary toggle, Theme switcher, Prev/Next
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id("quick-search-btn")
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(theme.bg_surface_hover)
                                .text_color(theme.text_primary)
                        })
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            app.state.search_open = true;
                            app.state.search_query.clear();
                            cx.notify();
                        }))
                        .child("Search  ⌘K"),
                )
                .when(is_read, |d| {
                    let open = state.commentary_open;
                    d.child(
                        div()
                            .id("toggle-commentary-btn")
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(if open { theme.accent } else { theme.border })
                            .bg(if open {
                                theme.bg_accent_soft
                            } else {
                                theme.bg_surface
                            })
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if open {
                                theme.accent
                            } else {
                                theme.text_secondary
                            })
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.toggle_commentary_panel(cx);
                            }))
                            .child("Commentary"),
                    )
                })
                .child(
                    div()
                        .id("cycle-theme-btn")
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(theme.bg_surface_hover)
                                .text_color(theme.text_primary)
                        })
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            app.state.cycle_theme();
                            cx.notify();
                        }))
                        .child(state.theme_mode.label()),
                )
                .when(is_read, |d| {
                    d.child(
                        div()
                            .id("prev-chapter-btn")
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_surface)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.go_prev_chapter(cx);
                            }))
                            .child("‹"),
                    )
                    .child(
                        div()
                            .id("next-chapter-btn")
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_surface)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.go_next_chapter(cx);
                            }))
                            .child("›"),
                    )
                }),
        )
}

fn render_logo_mark(theme: crate::theme::Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(26.0))
                .h(px(26.0))
                .rounded(px(7.0))
                .bg(theme.accent)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.bg_surface)
                .child("✦"),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child("Verbum"),
        )
}

fn render_tab_pill(
    id: &'static str,
    label: &'static str,
    tab: AppTab,
    active: AppTab,
    theme: crate::theme::Theme,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let is_active = tab == active;
    div()
        .id(id)
        .px(px(14.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .text_xs()
        .font_weight(if is_active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .cursor_pointer()
        .when(is_active, |d| {
            d.bg(theme.bg_surface)
                .text_color(theme.text_primary)
                .border_1()
                .border_color(theme.border)
        })
        .when(!is_active, |d| {
            d.text_color(theme.text_secondary)
                .hover(move |s| s.text_color(theme.text_primary))
        })
        .on_click(cx.listener(move |app, _event, _window, cx| {
            app.state.active_tab = tab;
            cx.notify();
        }))
        .child(label)
}
