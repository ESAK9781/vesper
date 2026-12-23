use crate::ui::kit::{ButtonLook, Icon, icon};
use crate::theme::Theme;
use crate::ui::animation::AnimatedValue;
use gpui::{App, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px};
use std::rc::Rc;

/// Standard open width of the right commentary side panel (`DESIGN.md`).
pub const COMMENTARY_PANEL_OPEN_WIDTH: f32 = 360.0;

/// Creates an `AnimatedValue` configured for the commentary panel width.
pub fn panel_width_animation(open: bool) -> AnimatedValue {
    AnimatedValue::for_panel(if open {
        COMMENTARY_PANEL_OPEN_WIDTH
    } else {
        0.0
    })
}

/// A commentary the reader has added in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentarySourceItem {
    pub id: String,
    pub short_name: String,
}

/// View-model for a single editorial commentary card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentaryCardView {
    pub verse_range: String,
    pub heading: Option<String>,
    pub paragraphs: Vec<String>,
    pub source_label: String,
    pub source_url_label: Option<String>,
}

/// Standalone view-model for the right-hand commentary side panel.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommentaryPanelView {
    /// Current animated width in pixels (`0.0` when closed, `360.0` when open).
    pub width_px: f32,
    /// Fills a phone's screen, with buttons for a finger.
    pub phone: bool,
    /// Focused verse reference badge (e.g., `"John 1:1"` or `"Romans 8:28–30"`).
    pub focused_reference: Option<String>,
    /// Currently active commentary source ID.
    pub active_source_id: String,
    /// The commentaries to choose from: those added in Settings.
    pub sources: Vec<CommentarySourceItem>,
    /// Whether commentary for the focused passage is currently loading.
    pub is_loading: bool,
    /// Whether the panel is currently in an offline state.
    pub is_offline: bool,
    /// Optional human-readable error or offline explanation.
    pub status_message: Option<String>,
    /// Commentary cards to display for the focused passage.
    pub cards: Vec<CommentaryCardView>,
}

/// Optional UI action callbacks wired by `BibleApp` (or tests).
#[derive(Default, Clone)]
pub struct CommentaryPanelCallbacks {
    pub on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_open_settings: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_select_source: Option<Rc<dyn Fn(String, &mut Window, &mut App)>>,
    pub on_retry: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

/// Renders the animated-width right commentary side panel.
pub fn render_commentary_panel(
    view: &CommentaryPanelView,
    theme: Theme,
    callbacks: &CommentaryPanelCallbacks,
) -> impl IntoElement {
    let clamped_width = view.width_px.max(0.0);

    // Fully collapsed: occupy zero width and hide overflow cleanly.
    if clamped_width <= 0.5 {
        return div()
            .id("commentary-panel-collapsed")
            .w(px(0.0))
            .h_full()
            .overflow_hidden();
    }

    let inner = div()
        // Beside the text it keeps its width while it slides open.
        .w(px(if view.phone { clamped_width } else { COMMENTARY_PANEL_OPEN_WIDTH.max(clamped_width) }))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_sidebar)
        .child(render_panel_header(view, theme, callbacks))
        .child(render_panel_body(view, theme, callbacks));

    div()
        .id("commentary-panel")
        .w(px(clamped_width))
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .bg(theme.bg_sidebar)
        .border_l_1()
        .border_color(theme.border)
        .child(inner)
}

fn finger_sized<E: Styled>(button: E) -> E {
    button.min_w(px(44.0)).h(px(44.0)).flex().items_center().justify_center()
}

fn render_panel_header(
    view: &CommentaryPanelView,
    theme: Theme,
    callbacks: &CommentaryPanelCallbacks,
) -> impl IntoElement {
    let reference_label = view
        .focused_reference
        .clone()
        .unwrap_or_else(|| "No Verse Selected".into());
    let has_reference = view.focused_reference.is_some();

    let on_open_settings = callbacks.on_open_settings.clone();
    let on_close = callbacks.on_close.clone();

    let sources = view.sources.clone();
    let active_source_id = view.active_source_id.clone();

    div()
        .w_full()
        .px(px(14.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            // Top bar: title + focused verse badge + settings + close
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_muted)
                                .child("COMMENTARY"),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(if has_reference {
                                    theme.rubric_soft
                                } else {
                                    theme.bg_surface
                                })
                                .border_1()
                                .border_color(if has_reference {
                                    theme.rubric
                                } else {
                                    theme.border
                                })
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if has_reference {
                                    theme.rubric
                                } else {
                                    theme.text_muted
                                })
                                .child(reference_label),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .flex_shrink_0()
                        .child({
                            let mut btn = div()
                                .id("commentary-settings-btn")
                                .aria_label("Commentary settings")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.bg_surface)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .when(view.phone, finger_sized)
                                .child(icon(Icon::Settings, 18.0, theme.text_secondary));
                            if let Some(cb) = on_open_settings {
                                btn = btn.on_click(move |_event, window, cx| cb(window, cx));
                            }
                            btn
                        })
                        .child({
                            let mut btn = div()
                                .id("commentary-close-btn")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.bg_surface)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .when(view.phone, finger_sized)
                                .child(icon(Icon::Close, 18.0, theme.text_secondary));
                            if let Some(cb) = on_close {
                                btn = btn.on_click(move |_event, window, cx| cb(window, cx));
                            }
                            btn
                        }),
                ),
        )
        .when(!sources.is_empty(), |d| {
            d.child(
                // One pill for each commentary the reader has added
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(sources.into_iter().map(|source| {
                        let is_active = source.id == active_source_id;
                        let source_id = source.id.clone();
                        let elem_id = SharedString::from(format!("commentary-source-{}", source.id));
                        let on_select = callbacks.on_select_source.clone();

                        let mut pill = div()
                            .id(elem_id)
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(999.0))
                            .border_1()
                            .border_color(if is_active {
                                theme.rubric
                            } else {
                                theme.border
                            })
                            .bg(if is_active {
                                theme.rubric_soft
                            } else {
                                theme.bg_surface
                            })
                            .text_xs()
                            .font_weight(if is_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active {
                                theme.rubric
                            } else {
                                theme.text_secondary
                            })
                            .cursor_pointer()
                            .when(view.phone, finger_sized)
                            .when(!is_active, |d| {
                                d.hover(move |s| s.bg(theme.bg_surface_hover))
                            })
                            .child(source.short_name);

                        if let Some(cb) = on_select {
                            pill = pill.on_click(move |_event, window, cx| {
                                cb(source_id.clone(), window, cx);
                            });
                        }
                        pill
                    })),
            )
        })
}

fn render_panel_body(
    view: &CommentaryPanelView,
    theme: Theme,
    callbacks: &CommentaryPanelCallbacks,
) -> impl IntoElement {
    let body_content = if view.is_loading {
        render_loading_state(theme).into_any_element()
    } else if view.is_offline || view.status_message.is_some() && view.cards.is_empty() {
        render_offline_or_empty_state(view, theme, callbacks).into_any_element()
    } else if view.cards.is_empty() {
        render_offline_or_empty_state(view, theme, callbacks).into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .children(
                view.cards
                    .iter()
                    .enumerate()
                    .map(|(idx, card)| render_commentary_card(idx, card, theme)),
            )
            .into_any_element()
    };

    div()
        .id("commentary-panel-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .p(px(14.0))
        .child(body_content)
}

fn render_loading_state(theme: Theme) -> impl IntoElement {
    div()
        .w_full()
        .p(px(16.0))
        .rounded(px(8.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.rubric)
                .child("Loading commentary…"),
        )
        .child(
            div()
                .w(px(140.0))
                .h(px(10.0))
                .rounded(px(4.0))
                .bg(theme.bg_surface_hover),
        )
        .child(
            div()
                .w_full()
                .h(px(10.0))
                .rounded(px(4.0))
                .bg(theme.bg_surface_hover),
        )
        .child(
            div()
                .w(px(220.0))
                .h(px(10.0))
                .rounded(px(4.0))
                .bg(theme.bg_surface_hover),
        )
}

fn render_offline_or_empty_state(
    view: &CommentaryPanelView,
    theme: Theme,
    callbacks: &CommentaryPanelCallbacks,
) -> impl IntoElement {
    let none_added = view.sources.is_empty();
    let title = if none_added {
        "Choose your commentaries"
    } else if view.is_offline {
        "Nothing to Show"
    } else if view.focused_reference.is_none() {
        "Select a Verse"
    } else {
        "No Commentary Entries"
    };

    let detail = if none_added {
        "Every commentator writes from a tradition. Read about each one in Settings and add those you want here.".into()
    } else {
        view.status_message.clone().unwrap_or_else(|| {
            if view.is_offline {
                "Connect to the internet to fetch commentary, or switch to a cached source.".into()
            } else if view.focused_reference.is_none() {
                "Click any verse or paragraph in the reading pane to inspect commentary notes here."
                    .into()
            } else {
                "This commentary source does not have notes for the selected passage.".into()
            }
        })
    };

    let on_retry = callbacks.on_retry.clone();
    let on_open_settings = callbacks.on_open_settings.clone();

    div()
        .w_full()
        .p(px(18.0))
        .rounded(px(8.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.rubric)
                        .child("❦"),
                )
                .child(
                    div()
                        .font_family(crate::theme::DISPLAY_FONT)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title),
                ),
        )
        .child(
            div()
                .text_xs()
                .line_height(px(19.0))
                .text_color(theme.text_muted)
                .child(detail),
        )
        .when(none_added, |d| {
            let mut btn = div()
                .id("commentary-open-settings-cta")
                .mt(px(4.0))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .text_size(px(15.0))
                .flex()
                .justify_center()
                .primary_look(theme)
                .child("Add commentaries");
            if let Some(cb) = on_open_settings {
                btn = btn.on_click(move |_event, window, cx| cb(window, cx));
            }
            d.child(btn)
        })
        .when(!none_added && view.is_offline && on_retry.is_some(), |d| {
            let cb = on_retry.unwrap();
            d.child(
                div()
                    .pt(px(4.0))
                    .child(
                        div()
                            .id("commentary-retry-btn")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .text_size(px(15.0))
                            .quiet_look(theme)
                            .on_click(move |_event, window, cx| cb(window, cx))
                            .child("Try Again"),
                    ),
            )
        })
}

fn render_commentary_card(
    index: usize,
    card: &CommentaryCardView,
    theme: Theme,
) -> impl IntoElement {
    let card_id = SharedString::from(format!("commentary-card-{index}"));

    div()
        .id(card_id)
        .w_full()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            // Verse-range badge + optional section heading
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.rubric_soft)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.rubric)
                                .child(card.verse_range.clone()),
                        ),
                )
                .when_some(card.heading.clone(), |d, heading| {
                    d.child(
                        div()
                            .font_family(crate::theme::DISPLAY_FONT)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(heading),
                    )
                }),
        )
        .child(
            // Editorial body paragraphs
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(card.paragraphs.iter().map(|para| {
                    div()
                        .text_sm()
                        .line_height(px(22.0))
                        .text_color(theme.text_secondary)
                        .child(para.clone())
                })),
        )
        .child(
            // Subtle attribution footer
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .text_xs()
                .child(div().w_full().text_color(theme.text_muted).child(card.source_label.clone()))
                .when_some(card.source_url_label.clone(), |d, link_label| {
                    d.child(
                        div()
                            .w_full()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.rubric)
                            .child(link_label),
                    )
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_width_animation_initializes_open_or_closed() {
        let closed = panel_width_animation(false);
        assert_eq!(closed.current(), 0.0);
        assert!(!closed.is_animating());

        let open = panel_width_animation(true);
        assert_eq!(open.current(), COMMENTARY_PANEL_OPEN_WIDTH);
        assert!(!open.is_animating());
    }
}
