use crate::state::AppState;
use crate::ui::BibleApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};

pub fn render_reader(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let selected_verse = state.current.verse;

    let content = match state.current_chapter() {
        Some(chapter) => div()
            .w_full()
            .max_w(px(720.0))
            .mx_auto()
            .py(px(36.0))
            .px(px(28.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .pb(px(12.0))
                    .mb(px(8.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(format!("{} {}", chapter.book_name, chapter.number)),
            )
            .children(chapter.verses.into_iter().map(|verse| {
                let is_selected = selected_verse == Some(verse.number);
                let verse_num = verse.number;
                let elem_id = SharedString::from(format!("verse-{verse_num}"));

                div()
                    .id(elem_id)
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .when(is_selected, |d| d.bg(theme.bg_accent_soft))
                    .when(!is_selected, |d| {
                        d.hover(move |s| s.bg(theme.bg_surface_hover))
                    })
                    .on_click(cx.listener(move |app, _event, _window, cx| {
                        let next = if app.state.current.verse == Some(verse_num) {
                            None
                        } else {
                            Some(verse_num)
                        };
                        app.state.select_verse(next);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(24.0))
                            .flex_shrink_0()
                            .pt(px(2.0))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(verse.number.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_base()
                            .line_height(px(26.0))
                            .text_color(theme.text_primary)
                            .child(verse.text),
                    )
            })),
        None => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .child("No passage loaded."),
    };

    div()
        .id("reader-pane")
        .flex_1()
        .h_full()
        .bg(theme.bg_app)
        .overflow_y_scroll()
        .child(content)
}
