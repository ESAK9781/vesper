//! The bars around the page: header on every screen, tabs along the bottom of
//! a phone.

use crate::models::{AppTab, PassageRef};
use crate::state::Overlay;
use crate::theme::DISPLAY_FONT;
use crate::ui::BibleApp;
use crate::ui::flow::is_rtl;
use crate::ui::kit::{Icon, Layout, icon, icon_button};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, ParentElement, Stateful, Styled, div,
    prelude::*, px, svg,
};

/// Jerusalem Cross emblem — full rubric crimson Cross Potent & four quadrant crosslets.
pub const VESPER_JERUSALEM_CROSS_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <g fill="currentColor">
    <rect x="55" y="16" width="18" height="96" rx="1.5"/>
    <rect x="16" y="55" width="96" height="18" rx="1.5"/>
    <rect x="40" y="12" width="48" height="13" rx="2"/>
    <rect x="40" y="103" width="48" height="13" rx="2"/>
    <rect x="12" y="40" width="13" height="48" rx="2"/>
    <rect x="103" y="40" width="13" height="48" rx="2"/>
    <rect x="29" y="19" width="8" height="28" rx="1"/>
    <rect x="19" y="29" width="28" height="8" rx="1"/>
    <rect x="91" y="19" width="8" height="28" rx="1"/>
    <rect x="81" y="29" width="28" height="8" rx="1"/>
    <rect x="29" y="81" width="8" height="28" rx="1"/>
    <rect x="19" y="91" width="28" height="8" rx="1"/>
    <rect x="91" y="81" width="8" height="28" rx="1"/>
    <rect x="81" y="91" width="28" height="8" rx="1"/>
  </g>
</svg>"##;

pub fn jerusalem_cross(size: f32, color: gpui::Hsla) -> impl IntoElement {
    svg()
        .data(VESPER_JERUSALEM_CROSS_SVG)
        .flex_shrink_0()
        .size(px(size))
        .text_color(color)
}

impl BibleApp {
    /// The book and the chapter, apart: where room is short the name gives way,
    /// never the number.
    fn heading_label(&self) -> (String, u16) {
        let state = &self.state;
        let current = &state.current;
        let book = state
            .books()
            .iter()
            .find(|b| b.id.eq_ignore_ascii_case(&current.book_id))
            .map(|b| b.name.clone())
            .or_else(|| state.current_chapter().map(|c| c.book_name.clone()))
            .unwrap_or_else(|| current.book_id.clone());
        (book, current.chapter)
    }

    /// "KJV", or "CLV · KJV" when reading two together. Where room is short,
    /// "CLV +1", so that the passage can still be read.
    fn translation_label(&self, layout: Layout) -> String {
        let state = &self.state;
        let mut label = state.shown_translation().code.clone();
        if state.is_parallel() && layout.width < 1000.0 {
            label.push_str(&format!(" +{}", state.sides.len()));
        } else if state.is_parallel() {
            for side in &state.sides {
                label.push_str(" · ");
                label.push_str(&side.info.code);
            }
        }
        label
    }

    fn render_passage_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let (book, chapter) = self.heading_label();
        let long = book.chars().count() > 12;
        div()
            .id("open-passages")
            .h(layout.target())
            .min_w_0()
            .px(px(8.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(3.0))
            .font_family(DISPLAY_FONT)
            .text_size(px(match layout.width {
                w if layout.narrow() || (long && w < 390.0) => 17.0,
                _ if layout.phone => 19.0,
                _ => 16.0,
            }))
            .text_color(theme.text_primary)
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .active(move |s| s.bg(theme.bg_surface_hover))
            .map(|d| {
                // Hebrew and Arabic set the number to the left of the name.
                if is_rtl(&book) {
                    d.child(div().min_w_0().truncate().child(format!("{book} {chapter}")))
                } else {
                    d.child(div().min_w_0().truncate().child(book))
                        .child(div().flex_shrink_0().ml(px(1.0)).child(chapter.to_string()))
                }
            })
            .child(icon(Icon::ChevronDown, 14.0, theme.text_muted))
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_overlay(Overlay::Passages, window, cx);
            }))
    }

    fn render_translation_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        div()
            .id("open-translations")
            .h(px(if layout.phone { 34.0 } else { 26.0 }))
            .max_w(px(if layout.phone { 130.0 } else { 260.0 }))
            .px(px(9.0))
            .flex_shrink_0()
            .rounded(px(7.0))
            .flex()
            .items_center()
            .bg(theme.rubric_soft)
            .text_size(px(if layout.phone { 13.0 } else { 12.0 }))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.rubric)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(div().min_w_0().truncate().child(self.translation_label(layout)))
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_overlay(Overlay::Translations, window, cx);
            }))
    }

    fn render_parallel_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        icon_button(
            "toggle-parallel",
            Icon::Columns,
            "Read two translations together",
            self.state.is_parallel(),
            layout,
            self.state.theme,
        )
        .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.toggle_parallel(window, cx)))
    }

    fn render_appearance_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let open = self.state.overlay == Some(Overlay::Appearance);
        div()
            .id("open-appearance")
            .aria_label("Type and paper")
            .size(layout.target())
            .flex_shrink_0()
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .font_family(DISPLAY_FONT)
            .text_size(px(if layout.phone { 19.0 } else { 16.0 }))
            .text_color(if open { theme.rubric } else { theme.text_secondary })
            .when(open, |d| d.bg(theme.rubric_soft))
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .child("Aa")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.toggle_overlay(Overlay::Appearance, window, cx);
            }))
    }

    fn render_settings_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        icon_button("open-settings", Icon::Settings, "Settings", false, layout, self.state.theme)
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.open_settings(window, cx)))
    }

    /// Keeping and sharing the chapter being read, without scrolling to its end.
    fn render_chapter_actions(&self, layout: Layout, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        let theme = self.state.theme;
        let current = &self.state.current;
        let chapter = PassageRef::chapter(current.book_id.clone(), current.chapter);
        let on = self.state.favourite_at(&chapter).is_some();
        let star = icon_button(
            "chapter-star-in-header",
            if on { Icon::StarFilled } else { Icon::Star },
            if on { "Remove the chapter from your favourites" } else { "Add the chapter to your favourites" },
            on,
            layout,
            theme,
        )
        .debug_selector(|| "chapter-star-in-header".into())
        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.toggle_favourite(chapter.clone(), cx)));
        let share = icon_button("share-chapter-in-header", Icon::Share, "Share the chapter", false, layout, theme)
            .debug_selector(|| "share-chapter-in-header".into())
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.share_chapter(window, cx)));
        [star, share]
    }

    pub fn render_header(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let reading = self.state.active_tab == AppTab::Read;
        if layout.phone {
            return div()
                .id("header")
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.close_verse_menu(window, cx)))
                .w_full()
                .flex_shrink_0()
                .pt(layout.insets.top)
                .bg(theme.bg_header)
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .h(px(layout.bar()))
                        .px(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .when(reading, |d| {
                            d.child(self.render_passage_button(layout, cx))
                                .child(self.render_translation_button(layout, cx))
                                .child(div().flex_1())
                                .child(self.render_parallel_button(layout, cx))
                        })
                        .when(!reading, |d| {
                            d.pl(px(16.0))
                                .gap(px(9.0))
                                .child(jerusalem_cross(22.0, theme.rubric))
                                .child(
                                    div()
                                        .flex_1()
                                        .font_family(DISPLAY_FONT)
                                        .text_size(px(20.0))
                                        .text_color(theme.text_primary)
                                        .child(self.state.active_tab.label()),
                                )
                        })
                        // The passage needs the room more; the settings have it too.
                        .when(!(reading && layout.narrow()), |d| {
                            d.child(self.render_appearance_button(layout, cx))
                        })
                        .child(self.render_settings_button(layout, cx)),
                )
                .into_any_element();
        }

        let compact = layout.width < 1000.0;
        let side = || div().flex_1().min_w_0().flex().items_center().gap(px(4.0));
        div()
            .id("header")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.close_verse_menu(window, cx)))
            .h(px(50.0))
            .w_full()
            .flex_shrink_0()
            .px(px(14.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(theme.bg_header)
            .border_b_1()
            .border_color(theme.border)
            .child(
                side()
                    .when(reading, |d| {
                        d.child(
                            icon_button(
                                "toggle-sidebar",
                                Icon::Menu,
                                "Books and places",
                                self.state.sidebar_open,
                                layout,
                                theme,
                            )
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.toggle_sidebar(cx))),
                        )
                    })
                    .child(
                        div()
                            .px(px(4.0))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(7.0))
                            .child(jerusalem_cross(21.0, theme.rubric))
                            .when(!reading || !compact, |d| {
                                d.child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("Vesper"),
                                )
                            }),
                    )
                    .when(reading, |d| {
                        d.child(self.render_passage_button(layout, cx))
                            .child(self.render_translation_button(layout, cx))
                    }),
            )
            .child(div().flex().flex_shrink_0().gap(px(2.0)).children(
                [AppTab::Vespers, AppTab::Read, AppTab::Memorize].map(|tab| {
                    let active = self.state.active_tab == tab;
                    div()
                        .id(tab.label())
                        .h(px(30.0))
                        .px(px(13.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .text_size(layout.ui_text())
                        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(if active { theme.text_primary } else { theme.text_muted })
                        .when(active, |d| d.bg(theme.bg_accent_soft))
                        .when(!active, |d| d.hover(move |s| s.text_color(theme.text_primary)))
                        .cursor_pointer()
                        .child(tab.label())
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.select_tab(tab, window, cx);
                        }))
                }),
            ))
            .child(
                // Its buttons keep their room; the passage gives way.
                div()
                    .flex_1()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .justify_end()
                    .children(self.render_update_notice(layout, cx))
                    .when(
                        reading && Self::chapter_actions_in_header(layout) && !self.state.within_vespers(),
                        |d| d.children(self.render_chapter_actions(layout, cx)),
                    )
                    .when(reading, |d| d.child(self.render_parallel_button(layout, cx)))
                    .child(self.render_appearance_button(layout, cx))
                    .child(
                        icon_button("open-search", Icon::Search, "Search", false, layout, theme)
                            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                                app.open_overlay(Overlay::Search, window, cx);
                            })),
                    )
                    .when(reading, |d| {
                        d.child(
                            icon_button(
                                "toggle-commentary",
                                Icon::Commentary,
                                "Commentary",
                                self.state.commentary_open,
                                layout,
                                theme,
                            )
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                app.toggle_commentary_panel(cx);
                            })),
                        )
                        .child(
                            icon_button("previous", Icon::ChevronLeft, "Previous chapter", false, layout, theme)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.turn_chapter(-1, cx))),
                        )
                        .child(
                            icon_button("next", Icon::ChevronRight, "Next chapter", false, layout, theme)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.turn_chapter(1, cx))),
                        )
                    })
                    .child(self.render_settings_button(layout, cx)),
            )
            .into_any_element()
    }

    /// Offers a downloaded update. Vesper installs it by itself; restarting
    /// only makes it take effect now.
    pub(super) fn render_update_notice(&self, layout: Layout, cx: &mut Context<Self>) -> Option<AnyElement> {
        #[cfg(not(target_family = "wasm"))]
        if matches!(crate::update::state(cx), crate::update::UpdateState::Ready { .. }) {
            let restart = cx.listener(|_, _: &ClickEvent, _, cx| crate::update::restart(cx));
            if layout.width < 1000.0 {
                return Some(
                    icon_button("restart-to-update", Icon::Refresh, "Restart to update", true, layout, self.state.theme)
                        .on_click(restart)
                        .into_any_element(),
                );
            }
            return Some(
                crate::ui::kit::quiet_button("restart-to-update", "Restart to update", layout, self.state.theme)
                    .on_click(restart)
                    .into_any_element(),
            );
        }
        let _ = (layout, cx);
        None
    }

    /// Without the space below it for the home indicator.
    pub(super) fn tab_bar_height(&self, layout: Layout) -> f32 {
        match (self.state.hide_tab_labels, layout.short()) {
            (true, true) => 44.0,
            (true, false) => 46.0,
            (false, true) => 49.0,
            (false, false) => 54.0,
        }
    }

    /// Navigation along the bottom of a phone.
    pub fn render_tab_bar(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let overlay = self.state.overlay;
        let (labelled, height) = (!self.state.hide_tab_labels, self.tab_bar_height(layout));
        let tab = |label: &'static str, glyph: Icon, active: bool| {
            let color = if active { theme.rubric } else { theme.text_muted };
            div()
                .id(label)
                .flex_1()
                .aria_label(label)
                .h(px(height))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(if layout.short() { 1.0 } else { 3.0 }))
                .cursor_pointer()
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(icon(glyph, if labelled { 23.0 } else { 25.0 }, color))
                .when(labelled, |d| d.child(label))
        };
        let active = |kind: AppTab| overlay.is_none() && self.state.active_tab == kind;
        div()
            .debug_selector(|| "tab-bar".into())
            // The verse card slides up from behind the bar.
            .occlude()
            .w_full()
            .flex_shrink_0()
            .pb(layout.insets.bottom)
            .flex()
            .bg(theme.bg_surface)
            .border_t_1()
            .border_color(theme.border)
            .children(
                [
                    (AppTab::Vespers, Icon::Candle),
                    (AppTab::Read, Icon::Book),
                    (AppTab::Search, Icon::Search),
                    (AppTab::Memorize, Icon::Brain),
                    (AppTab::Places, Icon::Ribbon),
                ]
                .map(|(kind, glyph)| {
                    tab(kind.label(), glyph, active(kind))
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| app.select_tab(kind, window, cx)))
                }),
            )
    }
}
