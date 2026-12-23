//! Search: a passage by its reference, or verses by their words, both shown in
//! the reader's favourite translation.

use crate::bible_api::{BibleSource, Loan, SearchFilter, SearchHit, search::in_order, with_loans};
use crate::models::{AppTab, Book, Chapter, PassageRef, Testament, TranslationInfo};
use crate::parallel::{align, counterpart_chapters};
use crate::state::{AppState, Overlay};
use crate::study::{TypedPassage, parse_typed};
use crate::theme::Theme;
use crate::ui::BibleApp;
use crate::ui::app::{books_of, load_chapter};
use crate::ui::flow::{Type, is_rtl, rtl_wrapped};
use crate::ui::kit::{Icon, Layout, Sheet, icon, section_label, segmented, switch};
use crate::ui::study_panels::format_passage_ref;
use gpui::{
    AnyElement, AsyncApp, ClickEvent, Context, Div, FontWeight, IntoElement, ParentElement, SharedString,
    Stateful, Styled, WeakEntity, Window, div, point, prelude::*, px,
};
use std::sync::Arc;
use std::time::Duration;

/// More than anyone reads through; the count beyond it is not exact.
const MAX_HITS: usize = 3000;
/// Results drawn at first, and added with "Show more".
const PAGE: usize = 60;
/// Verses shown when only a book was typed.
const TASTE: usize = 3;

/// A passage typed as a reference, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPassage {
    pub passage: PassageRef,
    pub title: String,
    pub translation: TranslationInfo,
    pub verses: Vec<(u16, String)>,
}

/// The search sheet and the results of the latest search.
#[derive(Debug, Clone, Default)]
pub struct SearchState {
    /// The favourite when the sheet was opened, its books, and which of them
    /// come from another translation.
    translation: Option<TranslationInfo>,
    books: Vec<Book>,
    loans: Vec<Loan>,

    pub filter: SearchFilter,
    /// Whether the filters are showing.
    pub advanced: bool,

    pub passage: Option<FoundPassage>,
    /// Why a typed passage cannot be shown.
    problem: Option<String>,
    pub hits: Vec<SearchHit>,
    shown: usize,
    searching: bool,
    /// The query the results answer.
    pub answered: String,
    /// Only the chapters on the device could be searched.
    partial: bool,
    /// Raised with every keystroke, so that slow answers can be recognised.
    pub(super) turn: u64,
}

impl SearchState {
    fn lender(&self, book_id: &str) -> Option<&TranslationInfo> {
        self.loans.iter().find(|l| l.has(book_id)).map(|l| &l.from)
    }
}

impl BibleApp {
    pub(super) fn enter_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |input, cx| {
            input.set_text("", cx);
            input.focus(window, cx);
        });
        self.ready_search(cx);
    }

    /// Finds the tab as it was left. Only when another translation is to be
    /// searched than before, or it has other books, is the search made again.
    pub(super) fn resume_search(&mut self, cx: &mut Context<Self>) {
        let wanted = self.state.favourite();
        let same = self.search.translation.as_ref().is_some_and(|t| t.id == wanted.id)
            && self.search.loans == self.state.loans_for(&wanted.id)
            && !self.search.books.is_empty();
        if self.state.active_tab != AppTab::Search || same {
            return;
        }
        let (filter, advanced) = (std::mem::take(&mut self.search.filter), self.search.advanced);
        self.ready_search(cx);
        (self.search.filter, self.search.advanced) = (filter, advanced);
        self.look(Duration::ZERO, cx);
    }

    fn ready_search(&mut self, cx: &mut Context<Self>) {
        let state = &self.state;
        let info = state.favourite().clone();
        let books = if info.id == state.current_translation().id { state.books().to_vec() } else { Vec::new() };
        let known = !books.is_empty();
        self.search = SearchState {
            loans: state.loans_for(&info.id),
            translation: Some(info.clone()),
            books,
            turn: self.search.turn + 1,
            shown: PAGE,
            ..SearchState::default()
        };
        if !known {
            let source = self.state.bible_repo.source();
            cx.spawn(async move |this, cx| {
                let books = books_of(&source, &info.id, cx).await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(books) = books
                        && app.search.translation.as_ref().is_some_and(|t| t.id == info.id)
                    {
                        app.search.books = with_loans(&books, &app.search.loans);
                        app.look(Duration::ZERO, cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Runs after each keystroke; waits briefly so fast typing stays smooth.
    pub fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.look(Duration::from_millis(140), cx);
    }

    fn look(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().trim().to_string();
        let search = &mut self.search;
        search.turn += 1;
        self.search_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
        let Some(favourite) = search.translation.clone().filter(|_| query.chars().count() >= 2) else {
            search.hits.clear();
            (search.passage, search.problem) = (None, None);
            search.answered.clear();
            search.searching = false;
            return;
        };
        search.searching = true;
        let (turn, filter, loans) = (search.turn, search.filter.clone(), search.loans.clone());
        let typed = parse_typed(&query, &search.books);
        let from = typed
            .as_ref()
            .and_then(|t| search.lender(&t.passage.book_id))
            .unwrap_or(&favourite)
            .clone();
        let book = typed
            .as_ref()
            .and_then(|t| search.books.iter().find(|b| b.id == t.passage.book_id))
            .cloned();
        let source = self.state.bible_repo.source();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            if !is_current(&this, turn, cx) {
                return;
            }
            let words = typed.as_ref().is_none_or(|t| t.book_only);
            let (passage, problem) = match typed {
                Some(typed) => read_typed(&source, typed, book, from, &favourite, cx).await,
                None => (None, None),
            };
            let _ = this.update(cx, |app, cx| {
                if app.search.turn == turn {
                    app.search.passage = passage;
                    app.search.problem = problem;
                    if !words {
                        app.search.hits.clear();
                        app.search.answered = query.clone();
                        app.search.searching = false;
                    }
                    cx.notify();
                }
            });
            if !words {
                return;
            }

            // First the favourite, then the books it takes from others.
            let mut hits = Vec::new();
            let mut partial = false;
            let lent: Vec<_> = loans.into_iter().filter(|l| l.books.iter().any(|b| filter.allows(&b.id))).collect();
            let parts = std::iter::once((favourite.id, None))
                .chain(lent.into_iter().map(|l| (l.from.id.clone(), Some(l))));
            let mut parts = parts.peekable();
            while let Some((id, loan)) = parts.next() {
                if !is_current(&this, turn, cx) {
                    return;
                }
                source.ensure_complete(&id).await;
                if !is_current(&this, turn, cx) {
                    return;
                }
                let (source, text, filter) = (source.clone(), query.clone(), filter.clone());
                let (found, whole) = cx
                    .background_executor()
                    .spawn(async move {
                        let whole = source.load_complete(&id).is_ok();
                        let allows = |book: &str| loan.as_ref().is_none_or(|l| l.has(book));
                        (source.search_translation(&id, &text, &filter, allows, MAX_HITS), whole)
                    })
                    .await;
                partial |= !whole;
                hits.extend(found);
                hits = in_order(hits, MAX_HITS);
                let more = parts.peek().is_some();
                let _ = this.update(cx, |app, cx| {
                    let search = &mut app.search;
                    if search.turn == turn {
                        search.hits = hits.clone();
                        search.partial = partial;
                        search.searching = more;
                        search.shown = PAGE;
                        search.answered = query.clone();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Return goes to a typed reference, or else to the first result.
    pub fn search_submitted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().to_string();
        let typed = parse_typed(&query, &self.search.books);
        // Before the answer is there, the reference alone is enough to go by.
        if let Some(typed) = typed.filter(|_| self.search.problem.is_none()) {
            let from = self.search.lender(&typed.passage.book_id).or(self.search.translation.as_ref());
            if let Some(from) = from.cloned() {
                self.open_found(typed.passage, &from.id, window, cx);
            }
        } else if let Some(hit) = self.search.hits.first().cloned() {
            self.open_hit(&hit, window, cx);
        }
    }

    fn open_hit(&mut self, hit: &SearchHit, window: &mut Window, cx: &mut Context<Self>) {
        let passage = PassageRef::verse(hit.book_id.clone(), hit.chapter, hit.verse);
        self.open_found(passage, &hit.translation_id, window, cx);
    }

    /// Opens a passage found in the translation `from` in the one being read,
    /// or in the favourite if that has the book and the other does not.
    fn open_found(&mut self, passage: PassageRef, from: &str, window: &mut Window, cx: &mut Context<Self>) {
        let favourite = self.search.translation.clone();
        self.close_overlay(window, cx);
        let has_book = self.state.books().iter().any(|b| b.id == passage.book_id);
        if !has_book
            && let Some(favourite) = favourite.filter(|f| f.id != self.state.current_translation().id)
        {
            self.end_detour();
            self.show_reader();
            self.go_next = Some(passage);
            self.open_translation(favourite.id, false, cx);
            return;
        }
        let passage = in_reading(&self.state, passage, from);
        self.go_to(passage, cx);
    }

    /// Changes what is searched, and searches again.
    pub fn filter_search(&mut self, change: impl FnOnce(&mut SearchFilter), cx: &mut Context<Self>) {
        change(&mut self.search.filter);
        self.look(Duration::ZERO, cx);
    }

    // ------------------------------------------------------ The sheet and the tab

    pub(super) fn render_search(&mut self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let body = self.search_page(layout, window, cx);
        Sheet { id: "search", title: "Search".into(), width: 600.0, tall: true, leading: None }
            .render(body, layout, self.state.theme, cx)
    }

    /// The Search tab of a phone.
    pub(super) fn render_search_tab(&mut self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let page = self.search_page(layout, window, cx).w_full().max_w(px(600.0)).pt(px(12.0));
        div().flex_1().min_h_0().w_full().flex().flex_col().items_center().child(page).into_any_element()
    }

    fn search_page(&self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let query = self.search_input.read(cx).text().trim().to_string();
        let asked = query.chars().count() >= 2;
        let side = if layout.phone { 20.0 } else { 22.0 };

        let mut results = div().flex().flex_col();
        if self.search.advanced {
            results = results.child(self.filters(layout, cx));
        }
        if !asked {
            results = results.children(self.recently_read(layout, cx));
        } else {
            let ty = Type {
                font: self.state.typography.font.family_name(),
                size: 16.0,
                line_height: 23.0,
                color: theme.text_primary,
            };
            let room = if layout.phone { layout.width - 40.0 } else { 556.0 };
            let verse_text = |text: &str, room: f32| {
                div()
                    .font_family(ty.font)
                    .text_size(px(ty.size))
                    .line_height(px(ty.line_height))
                    .when(is_rtl(text), |d| d.text_right())
                    .children(rtl_wrapped(text, room, ty, window))
            };
            if let Some(found) = &self.search.passage {
                let rows = found.verses.iter().enumerate().map(|(i, (number, text))| {
                    let to = PassageRef::verse(found.passage.book_id.clone(), found.passage.chapter, *number);
                    let from = found.translation.id.clone();
                    result_row(("passage-verse", i), layout, theme)
                        .py(px(5.0))
                        .flex_row()
                        .gap(px(10.0))
                        .when(found.verses.len() > 1, |d| {
                            d.child(
                                div()
                                    .w(px(24.0))
                                    .flex_shrink_0()
                                    .text_right()
                                    .text_size(px(12.0))
                                    .line_height(px(ty.line_height))
                                    .text_color(theme.rubric)
                                    .child(number.to_string()),
                            )
                        })
                        .child(verse_text(text, room - 34.0).flex_1().min_w_0())
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_found(to.clone(), &from, window, cx);
                        }))
                });
                let rows: Vec<_> = rows.collect();
                let (to, from) = (found.passage.clone(), found.translation.id.clone());
                results = results.child(
                    div()
                        .pb(px(10.0))
                        .child(
                            result_row("go-to-reference", layout, theme)
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(icon(Icon::Book, 18.0, theme.rubric))
                                .child(place(found.title.clone(), Some(&found.translation.code), theme))
                                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                    app.open_found(to.clone(), &from, window, cx);
                                })),
                        )
                        .children(rows),
                );
            }
            let favourite = self.search.translation.as_ref().map(|t| t.id.clone()).unwrap_or_default();
            let hits = &self.search.hits;
            let rows: Vec<_> = hits
                .iter()
                .take(self.search.shown)
                .enumerate()
                .map(|(i, hit)| {
                    let lender = (hit.translation_id != favourite)
                        .then(|| self.search.lender(&hit.book_id).map(|t| t.code.as_str()))
                        .flatten();
                    let found = hit.clone();
                    result_row(("hit", i), layout, theme)
                        .child(place(format!("{} {}:{}", hit.book_name, hit.chapter, hit.verse), lender, theme))
                        .child(verse_text(&hit.text, room))
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_hit(&found, window, cx);
                        }))
                })
                .collect();
            let more = hits.len() > self.search.shown;
            results = results.children(rows).when(more, |d| {
                d.child(
                    result_row("more-hits", layout, theme)
                        .text_size(layout.ui_text())
                        .text_color(theme.text_secondary)
                        .child("Show more")
                        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                            app.search.shown += 2 * PAGE;
                            cx.notify();
                        })),
                )
            });
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(if layout.phone { 16.0 } else { 22.0 }))
                    .child(self.input_box(&self.search_input, layout, Icon::Search)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(side))
                    .py(px(if layout.phone { 0.0 } else { 3.0 }))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(section_label(self.search_status(asked), layout, theme).min_w_0().truncate())
                    .child(self.advanced_toggle(layout, cx)),
            )
            .child(
                div()
                    .id("search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.search_scroll)
                    .pb(px(16.0))
                    .child(results),
            )
    }

    /// What was found and in which translation, in one line.
    fn search_status(&self, asked: bool) -> String {
        let search = &self.search;
        let name = search.translation.as_ref().map(|t| t.name.as_str()).unwrap_or_default();
        if !asked {
            return name.to_string();
        }
        if let Some(problem) = &search.problem
            && search.hits.is_empty()
        {
            return problem.clone();
        }
        let count = search.hits.len();
        if count == 0 {
            return if search.searching {
                format!("Searching {name}…")
            } else if search.passage.is_some() {
                name.to_string()
            } else if search.partial {
                "Nothing found in the chapters on this device".into()
            } else {
                format!("Nothing found in {name}")
            };
        }
        let verses = match count {
            1 => "1 verse".to_string(),
            MAX_HITS.. => format!("Over {MAX_HITS} verses"),
            _ => format!("{count} verses"),
        };
        if search.partial {
            format!("{verses} in the chapters on this device")
        } else {
            format!("{verses} · {name}")
        }
    }

    /// Small, but in colour and telling what it does while a filter is on.
    fn advanced_toggle(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let search = &self.search;
        let active = search.filter.is_active();
        let label = if active && !search.advanced {
            search.filter.summary(&search.books)
        } else {
            "Advanced".into()
        };
        let color = if active { theme.rubric } else { theme.text_muted };
        div()
            .id("search-advanced")
            .h(layout.target())
            .max_w(px(if layout.phone { 210.0 } else { 300.0 }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(layout.small_text())
            .text_color(color)
            .cursor_pointer()
            .hover(move |s| s.text_color(theme.text_primary))
            .child(div().min_w_0().truncate().child(label))
            .child(icon(if search.advanced { Icon::ChevronUp } else { Icon::ChevronDown }, 13.0, color))
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.search.advanced = !app.search.advanced;
                cx.notify();
            }))
    }

    fn filters(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let search = &self.search;
        let filter = &search.filter;
        let mut parts: Vec<(Option<Testament>, SharedString)> = vec![(None, "All".into())];
        for (part, label) in [
            (Testament::Old, "Old"),
            (Testament::Deuterocanon, "Deuterocanon"),
            (Testament::New, "New"),
        ] {
            if search.books.iter().any(|b| b.testament == part) {
                parts.push((Some(part), label.into()));
            }
        }
        let books: Vec<_> = search
            .books
            .iter()
            .filter(|b| filter.testament.is_none_or(|t| b.testament == t))
            .map(|book| {
                let (id, on) = (book.id.clone(), filter.books.contains(&book.id));
                div()
                    .id(SharedString::from(format!("search-in-{id}")))
                    .aria_label(book.name.clone())
                    .h(px(if layout.phone { 36.0 } else { 25.0 }))
                    .px(px(if layout.phone { 10.0 } else { 8.0 }))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .text_size(layout.small_text())
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(theme.rubric_soft).text_color(theme.rubric)
                        } else {
                            d.bg(theme.bg_app)
                                .text_color(theme.text_secondary)
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                        }
                    })
                    .child(book.abbrev.clone())
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.filter_search(|f| f.toggle_book(&id), cx);
                    }))
            })
            .collect();
        div()
            .px(px(if layout.phone { 16.0 } else { 22.0 }))
            .pt(px(4.0))
            .pb(px(12.0))
            .mb(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .when(parts.len() > 2, |d| {
                d.child(segmented("search-part", &parts, filter.testament, layout, theme, cx, |app, part, cx| {
                    app.filter_search(|f| f.set_testament(part), cx);
                }))
            })
            .child(div().flex().flex_wrap().gap(px(5.0)).children(books))
            .child(
                div()
                    .id("search-phrase")
                    .min_h(px(if layout.phone { 40.0 } else { 26.0 }))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .text_size(layout.ui_text())
                    .text_color(theme.text_primary)
                    .child(div().flex_1().child("Exact phrase only"))
                    .child(switch(filter.phrase, theme))
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                        app.filter_search(|f| f.phrase = !f.phrase, cx);
                    })),
            )
            .when(filter.is_active(), |d| {
                d.child(
                    div().flex().child(
                        div()
                            .id("search-everything")
                            .text_size(layout.small_text())
                            .text_color(theme.rubric)
                            .cursor_pointer()
                            .child("Clear filters")
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                app.filter_search(|f| *f = SearchFilter::default(), cx);
                            })),
                    ),
                )
            })
    }

    fn recently_read(&self, layout: Layout, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.state.theme;
        let recent: Vec<_> = self.state.study.history.iter().take(8).cloned().collect();
        let label = if recent.is_empty() { "Try “John 3:16” or “still waters”" } else { "Recently read" };
        let label = div()
            .px(px(if layout.phone { 20.0 } else { 22.0 }))
            .py(px(6.0))
            .child(section_label(label, layout, theme));
        let rows = recent.into_iter().enumerate().map(|(i, entry)| {
            result_row(("recent", i), layout, theme)
                .child(div().text_size(px(15.0)).child(self.state.place_name(&entry.passage)))
                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                    app.close_overlay(window, cx);
                    app.go_to(entry.passage.clone(), cx);
                }))
                .into_any_element()
        });
        std::iter::once(label.into_any_element()).chain(rows).collect()
    }

    /// Opens the search with a query, for screenshots.
    pub fn search_for(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.overlay != Some(Overlay::Search) && self.state.active_tab != AppTab::Search {
            self.open_search(window, cx);
        }
        self.search_input.update(cx, |input, cx| input.set_text(query, cx));
        self.look(Duration::ZERO, cx);
    }

    pub fn show_search_filters(&mut self, on: bool, cx: &mut Context<Self>) {
        self.search.advanced = on;
        cx.notify();
    }
}

fn is_current(this: &WeakEntity<BibleApp>, turn: u64, cx: &mut AsyncApp) -> bool {
    this.read_with(cx, |app, _| app.search.turn == turn).unwrap_or(false)
}

/// The text of a typed passage, or the reason there is none.
async fn read_typed(
    source: &Arc<BibleSource>,
    typed: TypedPassage,
    book: Option<Book>,
    from: TranslationInfo,
    favourite: &TranslationInfo,
    cx: &mut AsyncApp,
) -> (Option<FoundPassage>, Option<String>) {
    let passage = typed.passage;
    let Some(book) = book else {
        let name = crate::study::canonical_book_name(&passage.book_id).unwrap_or(&passage.book_id);
        return (None, Some(format!("{} doesn’t include {name}", favourite.name)));
    };
    if passage.chapter > book.chapter_count {
        let chapters = if book.chapter_count == 1 { "chapter" } else { "chapters" };
        return (None, Some(format!("{} has {} {chapters}", book.name, book.chapter_count)));
    }
    let Ok(chapter) = load_chapter(source, &from.id, &book.id, passage.chapter, cx).await else {
        return (None, Some("Vesper couldn’t reach the text. Check your connection.".into()));
    };
    let mut verses = verses_of(&chapter, &passage);
    if verses.is_empty() {
        let last = chapter.verses.last().map_or(0, |v| v.number);
        return (None, Some(format!("{} {} has {last} verses", book.name, passage.chapter)));
    }
    if typed.book_only {
        verses.truncate(TASTE);
    }
    let title = format_passage_ref(&passage, Some(&book.name));
    (Some(FoundPassage { passage, title, translation: from, verses }), None)
}

fn verses_of(chapter: &Chapter, passage: &PassageRef) -> Vec<(u16, String)> {
    let range = passage.selected_range();
    chapter
        .verses
        .iter()
        .filter(|v| range.is_none_or(|(start, end)| (start..=end).contains(&v.number)))
        .map(|v| (v.number, v.text.clone()))
        .collect()
}

/// The same place in the translation being read, which may count chapters and
/// verses differently.
pub(super) fn in_reading(state: &AppState, passage: PassageRef, from: &str) -> PassageRef {
    let to = &state.bible_repo.translation_of(&passage.book_id).id;
    if from == to {
        return passage;
    }
    let chapters = counterpart_chapters(from, to, &passage.book_id, passage.chapter);
    let source = state.bible_repo.source();
    let texts: Option<(Chapter, Vec<Chapter>)> = source
        .load_chapter_local(from, &passage.book_id, passage.chapter)
        .zip(chapters.iter().map(|c| source.load_chapter_local(to, &passage.book_id, *c)).collect());
    if let (Some((start, end)), Some((main, others))) = (passage.selected_range(), &texts) {
        let rows = align(from, main, to, others);
        let mut there = main
            .verses
            .iter()
            .zip(rows)
            .filter(|(v, _)| (start..=end).contains(&v.number))
            .flat_map(|(_, row)| row)
            .map(|(c, v)| (others[c].number, others[c].verses[v].number));
        if let Some((chapter, first)) = there.next() {
            let last = there.filter(|(c, _)| *c == chapter).map(|(_, v)| v).max();
            return match last.filter(|l| *l > first && end > start) {
                Some(last) => PassageRef::verse_range(passage.book_id, chapter, first, last),
                None => PassageRef::verse(passage.book_id, chapter, first),
            };
        }
    }
    match chapters.first() {
        Some(chapter) if *chapter != passage.chapter => PassageRef::chapter(passage.book_id, *chapter),
        _ => passage,
    }
}

fn result_row(id: impl Into<gpui::ElementId>, layout: Layout, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .px(px(if layout.phone { 20.0 } else { 22.0 }))
        .py(px(9.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .active(move |s| s.bg(theme.bg_surface_hover))
}

/// Where a verse stands, with the translation if it needs saying.
fn place(text: String, code: Option<&str>, theme: Theme) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(7.0))
        .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.rubric).child(text))
        .children(code.map(|code| div().text_size(px(12.0)).text_color(theme.text_muted).child(code.to_string())))
}
