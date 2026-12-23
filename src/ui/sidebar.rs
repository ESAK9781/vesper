use crate::models::{Book, PassageRef, Testament};
use crate::state::{AppState, SidebarTab};
use crate::ui::BibleApp;
use crate::ui::study_panels::{
    BookmarksListProps, NotesListProps, render_bookmarks_list, render_notes_list,
};
use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};
use std::rc::Rc;

pub const SIDEBAR_OPEN_WIDTH: f32 = 248.0;

pub fn render_sidebar(
    state: &AppState,
    width_px: f32,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let clamped = width_px.max(0.0);
    if clamped <= 0.5 {
        return div()
            .id("book-sidebar-collapsed")
            .w(px(0.0))
            .h_full()
            .overflow_hidden();
    }

    let theme = state.theme;
    let body = match state.sidebar_tab {
        SidebarTab::Books => render_books_body(state, cx).into_any_element(),
        tab => saved_list(state, tab, cx),
    };

    let inner = div()
        .w(px(SIDEBAR_OPEN_WIDTH))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_sidebar)
        .child(
            // Sidebar mode tabs: Books | Bookmarks | Notes
            div()
                .p(px(10.0))
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(render_sidebar_tab("sb-books", "Books", SidebarTab::Books, state.sidebar_tab, theme, cx))
                .child(render_sidebar_tab("sb-bookmarks", "Bookmarks", SidebarTab::Bookmarks, state.sidebar_tab, theme, cx))
                .child(render_sidebar_tab("sb-notes", "Notes", SidebarTab::Notes, state.sidebar_tab, theme, cx)),
        )
        .child(
            div()
                .id("book-sidebar-scroll")
                .flex_1()
                .min_h_0()
                .p(px(10.0))
                .overflow_y_scroll()
                .child(body),
        );

    div()
        .id("book-sidebar")
        .w(px(clamped))
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .bg(theme.bg_sidebar)
        .border_r_1()
        .border_color(theme.border)
        .child(inner)
}

/// Bookmarks or notes, for the sidebar and the phone's Saved sheet.
pub fn saved_list(state: &AppState, tab: SidebarTab, cx: &mut Context<BibleApp>) -> AnyElement {
    let theme = state.theme;
    let entity = cx.entity();
    match tab {
        SidebarTab::Bookmarks => {
            let e_jump = entity.clone();
            let e_remove = entity.clone();
            render_bookmarks_list(BookmarksListProps {
                theme,
                bookmarks: &state.study.bookmarks,
                on_select: Some(Rc::new(move |passage, window, cx| {
                    e_jump.update(cx, |app, cx| {
                        app.close_overlay(window, cx);
                        app.go_to(passage, cx);
                    });
                })),
                on_remove: Some(Rc::new(move |id, _window, cx| {
                    e_remove.update(cx, |app, cx| {
                        app.state.study.remove_bookmark(&id);
                        let _ = app.state.study.save();
                        cx.notify();
                    });
                })),
            })
            .into_any_element()
        }
        _ => {
            let e_jump = entity.clone();
            let e_delete = entity.clone();
            render_notes_list(NotesListProps {
                theme,
                notes: &state.study.notes,
                on_select: Some(Rc::new(move |passage, window, cx| {
                    e_jump.update(cx, |app, cx| {
                        app.close_overlay(window, cx);
                        app.go_to(passage, cx);
                    });
                })),
                on_delete: Some(Rc::new(move |id, _window, cx| {
                    e_delete.update(cx, |app, cx| {
                        app.state.study.delete_note(&id);
                        let _ = app.state.study.save();
                        cx.notify();
                    });
                })),
            })
            .into_any_element()
        }
    }
}

fn render_sidebar_tab(
    id: &'static str,
    label: &'static str,
    tab: SidebarTab,
    active: SidebarTab,
    theme: crate::theme::Theme,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let is_active = tab == active;
    div()
        .id(id)
        .flex_1()
        .py(px(5.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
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
            d.text_color(theme.text_muted)
                .hover(move |s| s.text_color(theme.text_primary))
        })
        .on_click(cx.listener(move |app, _event, _window, cx| {
            app.state.sidebar_tab = tab;
            cx.notify();
        }))
        .child(label)
}

fn render_books_body(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let active_book_id = state.current.book_id.clone();

    let ot_books: Vec<Book> = state
        .books()
        .iter()
        .filter(|b| b.testament == Testament::Old)
        .cloned()
        .collect();

    let deut_books: Vec<Book> = state
        .books()
        .iter()
        .filter(|b| b.testament == Testament::Deuterocanon)
        .cloned()
        .collect();

    let nt_books: Vec<Book> = state
        .books()
        .iter()
        .filter(|b| b.testament == Testament::New)
        .cloned()
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_section("Old Testament", &ot_books, &active_book_id, state, cx))
        .when(!deut_books.is_empty(), |d| {
            d.child(render_section(
                "Deuterocanon",
                &deut_books,
                &active_book_id,
                state,
                cx,
            ))
        })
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
    let active_chapter = state.current.chapter;
    let expanded_id = state.expanded_book_id.as_deref();

    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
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
            let is_active = book.id.eq_ignore_ascii_case(active_book_id);
            let is_expanded = expanded_id.is_some_and(|e| e.eq_ignore_ascii_case(&book.id));
            let book_id = book.id.clone();
            let elem_id = SharedString::from(format!("book-item-{}", book.id));
            let chapter_count = book.chapter_count;

            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .id(elem_id)
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_sm()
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
                            app.expand_or_open_book(&book_id, cx);
                        }))
                        .child(book.name.clone())
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(chapter_count.to_string()),
                        ),
                )
                .when(is_expanded && chapter_count > 1, |d| {
                    let b_id = book.id.clone();
                    let entity = cx.entity().clone();
                    d.child(
                        div()
                            .px(px(6.0))
                            .pb(px(6.0))
                            .flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .children((1..=chapter_count).map(move |ch_num| {
                                let ch_active = is_active && ch_num == active_chapter;
                                let bid = b_id.clone();
                                let entity = entity.clone();
                                let cid = SharedString::from(format!("ch-{bid}-{ch_num}"));
                                div()
                                    .id(cid)
                                    .w(px(30.0))
                                    .h(px(26.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .when(ch_active, |c| {
                                        c.bg(theme.accent)
                                            .text_color(theme.bg_surface)
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!ch_active, |c| {
                                        c.bg(theme.bg_surface)
                                            .text_color(theme.text_secondary)
                                            .border_1()
                                            .border_color(theme.border)
                                            .hover(move |s| {
                                                s.bg(theme.bg_surface_hover)
                                                    .text_color(theme.text_primary)
                                            })
                                    })
                                    .on_click(move |_event, _window, cx| {
                                        entity.update(cx, |app, cx| {
                                            app.go_to(PassageRef::chapter(bid.clone(), ch_num), cx);
                                        });
                                    })
                                    .child(ch_num.to_string())
                            })),
                    )
                })
        }))
}
