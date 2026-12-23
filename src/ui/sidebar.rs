use crate::models::{Book, Testament};
use crate::state::AppState;
use crate::ui::BibleApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};

pub fn render_sidebar(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let active_book_id = state.current.book_id.clone();

    let ot_books: Vec<Book> = state
        .books()
        .iter()
        .filter(|b| b.testament == Testament::Old)
        .cloned()
        .collect();

    let nt_books: Vec<Book> = state
        .books()
        .iter()
        .filter(|b| b.testament == Testament::New)
        .cloned()
        .collect();

    div()
        .id("book-sidebar")
        .w(px(240.0))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_sidebar)
        .border_r_1()
        .border_color(theme.border)
        .p(px(12.0))
        .gap(px(16.0))
        .overflow_y_scroll()
        .child(render_section("Old Testament", &ot_books, &active_book_id, state, cx))
        .child(render_section("New Testament", &nt_books, &active_book_id, state, cx))
}

fn render_section(
    title: &'static str,
    books: &[Book],
    active_book_id: &str,
    state: &AppState,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let theme = state.theme;

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .px(px(8.0))
                .pb(px(4.0))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child(title),
        )
        .children(books.iter().map(|book| {
            let is_active = book.id == active_book_id;
            let book_id = book.id.clone();
            let elem_id = SharedString::from(format!("book-item-{}", book.id));

            div()
                .id(elem_id)
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .when(is_active, |d| {
                    d.bg(theme.bg_accent_soft)
                        .text_color(theme.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!is_active, |d| {
                    d.text_color(theme.text_primary)
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                })
                .on_click(cx.listener(move |app, _event, _window, cx| {
                    app.state.select_book(&book_id);
                    cx.notify();
                }))
                .child(book.name.clone())
        }))
}
