use crate::models::{AppTab, LanguageCode};
use crate::state::AppState;
use crate::ui::BibleApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, svg};

/// Bold, unmistakable diagonal medieval sword silhouette (blade layer).
/// Fills the 24×24 canvas corner-to-corner so it reads immediately even at small sizes.
const VESPER_SWORD_BLADE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <polygon points="116,12 104,42 56,90 38,72 86,24" fill="currentColor"/>
</svg>"##;

/// Bold diagonal medieval sword — antique gold crossguard & diamond pommel.
const VESPER_SWORD_HILT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <polygon points="24,54 34,44 84,94 74,104" fill="currentColor"/>
  <polygon points="16,112 28,94 34,100 18,114" fill="currentColor"/>
  <circle cx="20" cy="108" r="10" fill="currentColor"/>
</svg>"##;

/// Bold diagonal medieval sword — rubric crimson grip.
const VESPER_SWORD_GRIP_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <polygon points="44,82 54,92 33,113 23,103" fill="currentColor"/>
</svg>"##;

/// Calm, minimalist, borderless top bar with mathematically true-centered navigation tabs.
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
        .h(px(48.0))
        .w_full()
        .px(px(18.0))
        .flex()
        .items_center()
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            // Left group: flex_1() so center group sits on the exact horizontal midpoint
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_start()
                .gap(px(8.0))
                .when(is_read, |d| {
                    let sb_open = state.sidebar_open;
                    d.child(
                        div()
                            .id("toggle-sidebar-btn")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(if sb_open {
                                theme.text_primary
                            } else {
                                theme.text_muted
                            })
                            .when(sb_open, |s| s.bg(theme.bg_surface_hover))
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(theme.bg_surface_hover)
                                    .text_color(theme.text_primary)
                            })
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.toggle_sidebar(cx);
                            }))
                            .child("☰"),
                    )
                })
                .child(render_brand_mark(theme))
                .when(is_read, |d| {
                    d.child(div().text_xs().text_color(theme.border).child("·"))
                        .child(
                            div()
                                .id("header-passage-title")
                                .px(px(6.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .on_click(cx.listener(|app, _event, _window, cx| {
                                    app.toggle_sidebar(cx);
                                }))
                                .child(heading),
                        )
                        .child(
                            div()
                                .id("open-library-btn")
                                .px(px(7.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.rubric)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.rubric_soft))
                                .on_click(cx.listener(|app, _event, _window, cx| {
                                    app.state.typography_popover_open = false;
                                    app.open_library_modal(cx);
                                }))
                                .child(trans_badge),
                        )
                }),
        )
        .child(
            // Center group: dead-center aligned with the centered chapter title below
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .child(render_tab_item(
                    "tab-read",
                    "Read",
                    AppTab::Read,
                    state.active_tab,
                    theme,
                    cx,
                ))
                .child(render_tab_item(
                    "tab-memorize",
                    "Memorize",
                    AppTab::Memorize,
                    state.active_tab,
                    theme,
                    cx,
                )),
        )
        .child(
            // Right group: matching flex_1() keeps the center group truly centered
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .when(is_read, |d| {
                    let typo_open = state.typography_popover_open;
                    d.child(
                        div()
                            .id("toggle-typography-btn")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .font_family(state.typography.font.family_name())
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if typo_open {
                                theme.rubric
                            } else {
                                theme.text_secondary
                            })
                            .when(typo_open, |s| s.bg(theme.rubric_soft))
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(theme.bg_surface_hover)
                                    .text_color(theme.text_primary)
                            })
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.state.typography_popover_open =
                                    !app.state.typography_popover_open;
                                cx.notify();
                            }))
                            .child("Aa"),
                    )
                })
                .child(
                    div()
                        .id("quick-search-btn")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(theme.bg_surface_hover)
                                .text_color(theme.text_primary)
                        })
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            app.state.typography_popover_open = false;
                            app.state.search_open = true;
                            app.state.search_query.clear();
                            cx.notify();
                        }))
                        .child("⌘K"),
                )
                .when(is_read, |d| {
                    let open = state.commentary_open;
                    d.child(
                        div()
                            .id("toggle-commentary-btn")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if open {
                                theme.rubric
                            } else {
                                theme.text_secondary
                            })
                            .when(open, |s| s.bg(theme.rubric_soft))
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(theme.bg_surface_hover)
                                    .text_color(theme.text_primary)
                            })
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.state.typography_popover_open = false;
                                app.toggle_commentary_panel(cx);
                            }))
                            .child("Commentary"),
                    )
                    .child(
                        div()
                            .ml(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .id("prev-chapter-btn")
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_sm()
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                    })
                                    .on_click(cx.listener(|app, _event, _window, cx| {
                                        app.go_prev_chapter(cx);
                                    }))
                                    .child("‹"),
                            )
                            .child(
                                div()
                                    .id("next-chapter-btn")
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_sm()
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(theme.bg_surface_hover)
                                            .text_color(theme.text_primary)
                                    })
                                    .on_click(cx.listener(|app, _event, _window, cx| {
                                        app.go_next_chapter(cx);
                                    }))
                                    .child("›"),
                            ),
                    )
                })
                .when(!is_read, |d| {
                    d.child(
                        div()
                            .id("cycle-theme-btn")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .text_xs()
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
                }),
        )
}

fn render_brand_mark(theme: crate::theme::Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .relative()
                .w(px(22.0))
                .h(px(22.0))
                .flex_shrink_0()
                .child(
                    svg()
                        .data(VESPER_SWORD_BLADE_SVG)
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(22.0))
                        .h(px(22.0))
                        .text_color(theme.text_primary),
                )
                .child(
                    svg()
                        .data(VESPER_SWORD_GRIP_SVG)
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(22.0))
                        .h(px(22.0))
                        .text_color(theme.rubric),
                )
                .child(
                    svg()
                        .data(VESPER_SWORD_HILT_SVG)
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(22.0))
                        .h(px(22.0))
                        .text_color(theme.accent),
                ),
        )
        .child(
            div()
                .font_family("Iowan Old Style")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child("Vesper"),
        )
}

fn render_tab_item(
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
            d.bg(theme.bg_surface_hover)
                .text_color(theme.text_primary)
        })
        .when(!is_active, |d| {
            d.text_color(theme.text_muted)
                .hover(move |s| s.text_color(theme.text_primary))
        })
        .on_click(cx.listener(move |app, _event, _window, cx| {
            app.state.typography_popover_open = false;
            app.state.active_tab = tab;
            cx.notify();
        }))
        .child(label)
}
