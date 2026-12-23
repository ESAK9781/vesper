//! Sheets over the page: passages, translations, type and paper, search, saved.

use crate::bible_api::SearchHit;
use crate::models::{PassageRef, Testament, TranslationInfo};
use crate::parallel::ParallelMode;
use crate::state::{Overlay, SidebarTab};
use crate::study::parse_reference;
use crate::theme::{ReaderFont, ReadingStyle, ThemeMode};
use crate::ui::BibleApp;
use crate::ui::flow::{Type, is_rtl, rtl_wrapped};
use crate::ui::kit::{
    Icon, Layout, Sheet, contained, heading, icon, icon_button, quiet_button, section_label,
    segmented, switch,
};
use crate::ui::reader::{language_name, max_sides, parallel_mode};
use crate::ui::study_panels::format_passage_ref;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, IntoElement, ParentElement,
    SharedString, Stateful, Styled, Window, div, prelude::*, px, uniform_list,
};
use std::time::Duration;

/// Results of the latest search.
#[derive(Debug, Clone, Default)]
pub struct SearchState {
    pub hits: Vec<SearchHit>,
    pub searching: bool,
    /// The query the results answer.
    pub answered: String,
    /// Raised with every keystroke, so that slow answers can be recognised.
    pub turn: u64,
}

const MAX_HITS: usize = 200;

impl BibleApp {
    pub fn render_overlay(&mut self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.state.overlay? {
            Overlay::Passages => self.render_passages(layout, cx),
            Overlay::Translations => self.render_translations(layout, cx),
            Overlay::Appearance => self.render_appearance(layout, cx),
            Overlay::Search => self.render_search(layout, window, cx),
            Overlay::Saved => self.render_saved(layout, cx),
            Overlay::VespersSettings => self.render_vespers_settings(layout, cx),
        })
    }

    fn input_box(&self, input: &Entity<crate::ui::text_input::TextInput>, layout: Layout) -> Div {
        let theme = self.state.theme;
        div()
            .w_full()
            .h(px(if layout.phone { 46.0 } else { 38.0 }))
            .px(px(12.0))
            .flex_shrink_0()
            .rounded(px(10.0))
            .bg(theme.bg_app)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap(px(9.0))
            // Smaller text makes iOS zoom in on focus.
            .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
            .line_height(px(22.0))
            .child(icon(Icon::Search, 17.0, theme.text_muted))
            .child(input.clone())
    }

    // ----------------------------------------------------------------- Passages

    fn render_passages(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let current = self.state.current.clone();
        let picked = self
            .picked_book
            .clone()
            .and_then(|id| self.state.books().iter().find(|b| b.id == id).cloned());

        let tile = |id: SharedString, label: String, active: bool, columns: f32| {
            let room = if layout.phone { layout.width - 32.0 } else { 560.0 - 44.0 };
            let gap = 7.0;
            div()
                .id(id)
                .w(px(((room - gap * (columns - 1.0)) / columns).floor()))
                .h(px(if layout.phone { 48.0 } else { 38.0 }))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(if layout.phone { 15.0 } else { 13.0 }))
                .cursor_pointer()
                .map(|d| {
                    if active {
                        d.bg(theme.rubric)
                            .text_color(theme.on_rubric())
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.bg(theme.bg_app)
                            .text_color(theme.text_primary)
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .active(move |s| s.bg(theme.bg_surface_hover))
                    }
                })
                .child(label)
        };
        let grid = || div().flex().flex_wrap().gap(px(7.0));
        let body = div()
            .id(if picked.is_some() { "chapter-grid" } else { "book-grid" })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(if layout.phone { 16.0 } else { 22.0 }))
            .pt(px(4.0))
            .pb(px(24.0));

        if let Some(book) = picked {
            let columns = if layout.phone { 5.0 } else { 9.0 };
            let here = book.id.eq_ignore_ascii_case(&current.book_id);
            let chapters = grid().children((1..=book.chapter_count).map(|n| {
                let id = book.id.clone();
                tile(format!("chapter-{n}").into(), n.to_string(), here && n == current.chapter, columns)
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.close_overlay(window, cx);
                        app.go_to(PassageRef::chapter(id.clone(), n), cx);
                    }))
            }));
            let back = icon_button("back-to-books", Icon::ChevronLeft, "All books", false, layout, theme)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.picked_book = None;
                    cx.notify();
                }));
            return Sheet {
                id: "passages",
                title: book.name.clone().into(),
                width: 560.0,
                tall: layout.phone,
                leading: Some(back.into_any_element()),
            }
            .render(body.child(chapters), layout, theme, cx);
        }

        let columns = if layout.phone { 5.0 } else { 8.0 };
        let sections = [Testament::Old, Testament::Deuterocanon, Testament::New].map(|testament| {
            let books: Vec<_> = self
                .state
                .books()
                .iter()
                .filter(|b| b.testament == testament)
                .cloned()
                .collect();
            (!books.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(section_label(testament.to_string(), layout, theme))
                    .child(grid().children(books.into_iter().map(|book| {
                        let active = book.id.eq_ignore_ascii_case(&current.book_id);
                        tile(book.id.clone().into(), book.abbrev.clone(), active, columns)
                            .aria_label(book.name.clone())
                            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                if book.chapter_count == 1 {
                                    app.close_overlay(window, cx);
                                    app.go_to(PassageRef::chapter(book.id.clone(), 1), cx);
                                } else {
                                    app.picked_book = Some(book.id.clone());
                                    cx.notify();
                                }
                            }))
                    })))
            })
        });
        Sheet {
            id: "passages",
            title: "Go to".into(),
            width: 560.0,
            tall: layout.phone,
            leading: None,
        }
        .render(
            body.flex().flex_col().gap(px(20.0)).children(sections.into_iter().flatten()),
            layout,
            theme,
            cx,
        )
    }

    // ------------------------------------------------------------- Translations

    /// Translations matching the search: those at hand first, then the rest
    /// by language.
    fn matching_translations(&self, cx: &gpui::App) -> Vec<TranslationInfo> {
        let query = crate::bible_api::fold(self.translation_input.read(cx).text().trim());
        let words: Vec<&str> = query.split_whitespace().collect();
        let state = &self.state;
        let reading = &state.current_translation().id;
        let rank = |t: &TranslationInfo| {
            if t.id == *reading {
                0
            } else if state.parallels.iter().any(|p| p.id == t.id) {
                1
            } else if crate::bible_api::bundled::bundled_translation(&t.id).is_some() {
                2
            } else {
                3
            }
        };
        let mut found: Vec<TranslationInfo> = state
            .catalog_translations
            .iter()
            .filter(|t| {
                if words.is_empty() {
                    return true;
                }
                let text = crate::bible_api::fold(&format!(
                    "{} {} {} {}",
                    t.name,
                    t.code,
                    language_name(t),
                    t.language
                ));
                words.iter().all(|w| text.contains(w))
            })
            .cloned()
            .collect();
        found.sort_by_cached_key(|t| {
            // Most people here read English; the rest follow alphabetically.
            (rank(t), t.language != "eng", language_name(t).to_lowercase(), t.name.to_lowercase())
        });
        found
    }

    fn render_translations(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let found = self.matching_translations(cx);
        let state = &self.state;
        let parallel = state.is_parallel();

        let slot = |label: &'static str, info: &TranslationInfo| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(section_label(label, layout, theme))
                .child(
                    div()
                        .truncate()
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(theme.text_primary)
                        .child(info.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(layout.small_text())
                        .text_color(theme.text_secondary)
                        .child(language_name(info)),
                )
        };
        let mut panel = div()
            .mx(px(if layout.phone { 16.0 } else { 22.0 }))
            .flex_shrink_0()
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(theme.bg_app)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(slot("Reading", state.current_translation()))
                    .when(parallel, |d| {
                        d.child(
                            icon_button("swap", Icon::Swap, "Swap the two", false, layout, theme)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.swap_translations(cx))),
                        )
                    }),
            );
        if parallel {
            for (i, info) in state.parallels.iter().take(max_sides(layout)).enumerate() {
                let id = info.id.clone();
                panel = panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(slot(if i == 0 { "Alongside" } else { "And" }, info))
                        .child(
                            icon_button(("remove-side", i), Icon::Close, "Remove", false, layout, theme)
                                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                    app.toggle_side(&id, cx);
                                })),
                        ),
                );
            }
            let modes = ParallelMode::ALL.map(|m| (m, SharedString::from(m.label())));
            panel = panel.child(segmented(
                "parallel-mode",
                &modes,
                parallel_mode(state, layout),
                layout,
                theme,
                cx,
                |app, mode, cx| {
                    app.state.parallel_mode = Some(mode);
                    app.save_prefs();
                    cx.notify();
                },
            ));
        }

        let status = if state.library_refreshing {
            "Getting the full list…".to_string()
        } else if let Some(problem) = &state.library_status {
            problem.clone()
        } else {
            let use_ = if self.picking_daily {
                "Choose one for the verse of the day."
            } else {
                "Choose one to read, or + to put it alongside."
            };
            format!("{} translations. {use_}", found.len())
        };
        let picking = self.picking_daily;
        let favourite = state.vespers.settings.verse_translation.as_ref();
        let reading = if picking {
            favourite.map(|t| t.id.clone()).unwrap_or_default()
        } else {
            state.current_translation().id.clone()
        };
        let beside: Vec<String> = if parallel && !picking {
            state.parallels.iter().map(|p| p.id.clone()).collect()
        } else {
            Vec::new()
        };
        let count = found.len();
        let rows = uniform_list(
            "translation-list",
            count,
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let info = &found[i];
                        let active = info.id == reading;
                        let alongside = beside.contains(&info.id);
                        translation_row(info, i, active, alongside, picking, layout, theme, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();

        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .children((!self.picking_daily).then_some(panel))
            .children(self.picking_daily.then(|| {
                div().px(px(if layout.phone { 16.0 } else { 22.0 })).flex().child(
                    quiet_button("daily-follow", "Use the translation I’m reading", layout, theme).on_click(
                        cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.choose_daily_translation(None, window, cx);
                        }),
                    ),
                )
            }))
            .child(
                div()
                    .px(px(if layout.phone { 16.0 } else { 22.0 }))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(self.input_box(&self.translation_input, layout))
                    .child(
                        div()
                            .text_size(layout.small_text())
                            .text_color(theme.text_muted)
                            .child(status),
                    ),
            )
            .child(rows);
        Sheet {
            id: "translations",
            title: if self.picking_daily { "Verse of the day" } else { "Translations" }.into(),
            width: 560.0,
            tall: true,
            leading: None,
        }
        .render(body, layout, theme, cx)
    }

    // --------------------------------------------------------------- Appearance

    fn render_appearance(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let typo = self.state.typography;
        let phone = layout.phone;
        let group = |label: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(section_label(label, layout, theme))
        };
        let option = |id: SharedString, active: bool| {
            div()
                .id(id)
                .rounded(px(9.0))
                .border_1()
                .border_color(if active { theme.rubric } else { theme.border })
                .bg(if active { theme.rubric_soft } else { theme.bg_app })
                .text_color(if active { theme.rubric } else { theme.text_primary })
                .cursor_pointer()
        };

        let styles = group("Layout").child(div().flex().flex_col().gap(px(6.0)).children(
            ReadingStyle::ALL.chunks(2).map(|pair| {
                div().flex().gap(px(6.0)).children(pair.iter().map(|&style| {
                    option(style.label().into(), typo.style == style)
                        .flex_1()
                        .min_w_0()
                        .px(px(11.0))
                        .py(px(8.0))
                        .child(
                            div()
                                .text_size(layout.ui_text())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(style.label()),
                        )
                        .child(
                            div()
                                .text_size(px(if phone { 12.0 } else { 11.0 }))
                                .text_color(theme.text_muted)
                                .child(style.description()),
                        )
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.change_typography(|t| t.style = style, cx);
                        }))
                }))
            }),
        ));
        let fonts = group("Typeface").child(div().flex().flex_wrap().gap(px(6.0)).children(
            ReaderFont::ALL.into_iter().map(|font| {
                option(font.label().into(), typo.font == font)
                    .h(px(if phone { 42.0 } else { 32.0 }))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .font_family(font.family_name())
                    .text_size(px(if phone { 16.0 } else { 14.0 }))
                    .child(font.label())
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.change_typography(|t| t.font = font, cx);
                    }))
            }),
        ));
        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .min_h(px(if phone { 44.0 } else { 32.0 }))
                .child(
                    div()
                        .text_size(layout.ui_text())
                        .text_color(theme.text_primary)
                        .child(label),
                )
        };
        let size = row("Text size").child(crate::ui::kit::stepper(
            "text-size",
            format!("{:.0}", typo.font_size_px).into(),
            layout,
            theme,
            cx,
            |app, step, cx| {
                app.change_typography(
                    |t| if step > 0 { t.increase_size() } else { t.decrease_size() },
                    cx,
                );
            },
        ));
        let paper = row("Paper").child(div().flex().gap(px(10.0)).children(
            ThemeMode::ALL.into_iter().map(|mode| {
                let active = self.state.theme_mode == mode;
                div()
                    .id(mode.label())
                    .aria_label(mode.label())
                    .size(px(if phone { 38.0 } else { 28.0 }))
                    .rounded_full()
                    .bg(mode.theme().bg_app)
                    .border_2()
                    .border_color(if active { theme.rubric } else { theme.border })
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.set_paper(mode, cx)))
            }),
        ));
        let red = row("Words of Jesus in red")
            .id("red-letters")
            .cursor_pointer()
            .child(switch(typo.red_letter, theme))
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.change_typography(|t| t.red_letter = !t.red_letter, cx);
            }));

        let labels = phone.then(|| {
            row("Names under the tabs")
                .id("tab-labels")
                .cursor_pointer()
                .child(switch(!self.state.hide_tab_labels, theme))
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.state.hide_tab_labels = !app.state.hide_tab_labels;
                    app.save_prefs();
                    cx.notify();
                }))
        });

        let body = div()
            .id("appearance-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(if phone { 20.0 } else { 16.0 }))
            .pb(px(18.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(styles)
            .child(fonts)
            .child(div().flex().flex_col().gap(px(4.0)).child(size).child(paper).child(red)
            .children(labels))
            .child(
                div()
                    .text_size(layout.small_text())
                    .text_color(theme.text_muted)
                    .child(version_note(cx)),
            );

        // The page stays bright behind these settings, to show their effect.
        let card = div()
            .id("appearance")
            .occlude()
            .absolute()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.bg_surface)
            .border_color(theme.border)
            .shadow_lg()
            .map(|d| {
                if phone {
                    d.left_0()
                        .right_0()
                        .bottom_0()
                        .max_h(px(layout.height * 0.66))
                        .rounded_t(px(18.0))
                        .border_t_1()
                        .pb(layout.insets.bottom)
                } else {
                    d.top(px(56.0))
                        .right(px(14.0))
                        .w(px(340.0))
                        .max_h(px(layout.height - 80.0))
                        .rounded(px(14.0))
                        .border_1()
                }
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(if phone { 20.0 } else { 16.0 }))
                    .pr(px(8.0))
                    .py(px(8.0))
                    .child(heading("Type and paper", 18.0, theme))
                    .child(
                        icon_button("appearance-close", Icon::Close, "Close", false, layout, theme)
                            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                                app.close_overlay(window, cx);
                            })),
                    ),
            )
            .child(body);
        div()
            .id("appearance-layer")
            .absolute()
            .inset_0()
            .occlude()
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.close_overlay(window, cx)))
            .child(card)
            .into_any_element()
    }

    // ------------------------------------------------------------------- Search

    /// Runs after each keystroke; waits briefly so fast typing stays smooth.
    pub fn search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().trim().to_string();
        self.search.turn += 1;
        let turn = self.search.turn;
        if query.chars().count() < 2 {
            self.search = SearchState { turn, ..Default::default() };
            cx.notify();
            return;
        }
        self.search.searching = true;
        cx.notify();
        let source = self.state.bible_repo.source();
        let id = self.state.current_translation().id.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let current = |this: &gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                this.read_with(cx, |app, _| app.search.turn == turn).unwrap_or(false)
            };
            if !current(&this, cx) {
                return;
            }
            source.ensure_complete(&id).await;
            if !current(&this, cx) {
                return;
            }
            let text = query.clone();
            let hits = cx
                .background_executor()
                .spawn(async move {
                    let _ = source.load_complete(&id);
                    source.search_translation(&id, &text, MAX_HITS)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.search.turn == turn {
                    app.search.hits = hits;
                    app.search.searching = false;
                    app.search.answered = query;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Return goes to a typed reference, or else to the first result.
    pub fn search_submitted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = parse_reference(self.search_input.read(cx).text()).or_else(|| {
            let hit = self.search.hits.first()?;
            Some(PassageRef::verse(hit.book_id.clone(), hit.chapter, hit.verse))
        });
        if let Some(passage) = target {
            self.close_overlay(window, cx);
            self.go_to(passage, cx);
        }
    }

    fn render_search(&mut self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let query = self.search_input.read(cx).text().trim().to_string();
        let reference = parse_reference(&query);
        let row = |id: SharedString| {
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
        };
        let title = |text: String| {
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.rubric)
                .child(text)
        };
        let label = |text: String| {
            div()
                .px(px(if layout.phone { 20.0 } else { 22.0 }))
                .py(px(6.0))
                .child(section_label(text, layout, theme))
        };

        let mut results = div().flex().flex_col();
        if let Some(passage) = reference {
            results = results.child(
                row("go-to-reference".into())
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon(Icon::Book, 18.0, theme.rubric))
                    .child(title(format!("Go to {}", format_passage_ref(&passage, None))))
                    .on_click(open_result(passage, cx)),
            );
        }
        if query.chars().count() < 2 {
            let recent: Vec<_> = self.state.study.history.iter().take(8).cloned().collect();
            if recent.is_empty() {
                results = results.child(label("Try “John 3:16” or “still waters”".into()));
            } else {
                results = results.child(label("Recently read".into()));
            }
            for (i, entry) in recent.into_iter().enumerate() {
                let name = entry.label.clone();
                results = results.child(
                    row(format!("recent-{i}").into())
                        .child(div().text_size(px(15.0)).child(name))
                        .on_click(open_result(entry.passage, cx)),
                );
            }
        } else if self.search.searching && self.search.answered.is_empty() {
            results = results.child(label("Searching the whole Bible…".into()));
        } else if self.search.hits.is_empty() && !self.search.searching {
            results = results.child(label(format!(
                "Nothing found in {}",
                self.state.current_translation().name
            )));
        } else {
            let count = self.search.hits.len();
            results = results.child(label(if count >= MAX_HITS {
                format!("First {MAX_HITS} verses")
            } else if count == 1 {
                "1 verse".into()
            } else {
                format!("{count} verses")
            }));
        }
        let ty = Type {
            font: self.state.typography.font.family_name(),
            size: 16.0,
            line_height: 23.0,
            color: theme.text_primary,
        };
        let room = if layout.phone { layout.width - 40.0 } else { 556.0 };
        let hits = std::mem::take(&mut self.search.hits);
        if query.chars().count() >= 2 {
            results = results.children(hits.iter().enumerate().map(|(i, hit)| {
                row(format!("hit-{i}").into())
                    .child(title(format!("{} {}:{}", hit.book_name, hit.chapter, hit.verse)))
                    .child(
                        div()
                            .font_family(ty.font)
                            .text_size(px(ty.size))
                            .line_height(px(ty.line_height))
                            .when(is_rtl(&hit.text), |d| d.text_right())
                            .line_clamp(3)
                            .children(rtl_wrapped(&hit.text, room, ty, window).into_iter().take(3)),
                    )
                    .on_click(open_result(PassageRef::verse(hit.book_id.clone(), hit.chapter, hit.verse), cx))
            }));
        }
        self.search.hits = hits;

        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(if layout.phone { 16.0 } else { 22.0 }))
                    .child(self.input_box(&self.search_input, layout)),
            )
            .child(
                div()
                    .id("search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(16.0))
                    .child(results),
            );
        Sheet {
            id: "search",
            title: "Search".into(),
            width: 600.0,
            tall: true,
            leading: None,
        }
        .render(body, layout, theme, cx)
    }

    // -------------------------------------------------------------------- Saved

    fn render_saved(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let tab = match self.state.sidebar_tab {
            SidebarTab::Notes => SidebarTab::Notes,
            _ => SidebarTab::Bookmarks,
        };
        let options = [
            (SidebarTab::Bookmarks, "Bookmarks".into()),
            (SidebarTab::Notes, "Notes".into()),
        ];
        let tabs = segmented("saved-tab", &options, tab, layout, theme, cx, |app, tab, cx| {
            app.state.sidebar_tab = tab;
            cx.notify();
        });
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px(px(16.0))
            .child(tabs)
            .child(
                div()
                    .id("saved-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(16.0))
                    .child(crate::ui::sidebar::saved_list(&self.state, tab, cx)),
            );
        Sheet {
            id: "saved",
            title: "Saved".into(),
            width: 520.0,
            tall: true,
            leading: None,
        }
        .render(body, layout, theme, cx)
    }
}

fn translation_row(
    info: &TranslationInfo,
    index: usize,
    active: bool,
    alongside: bool,
    picking_daily: bool,
    layout: Layout,
    theme: crate::theme::Theme,
    cx: &mut Context<BibleApp>,
) -> Stateful<Div> {
    let (chosen, side_id) = (info.clone(), info.id.clone());
    let entity = cx.entity();
    div()
        .id(("translation", index))
        .w_full()
        .h(px(if layout.phone { 60.0 } else { 50.0 }))
        .pl(px(if layout.phone { 20.0 } else { 22.0 }))
        .pr(px(if layout.phone { 12.0 } else { 16.0 }))
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .when(active || alongside, |d| d.bg(theme.rubric_soft))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
                        .line_height(px(21.0))
                        .text_color(if active { theme.rubric } else { theme.text_primary })
                        .child(info.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(layout.small_text())
                        .line_height(px(17.0))
                        .text_color(theme.text_muted)
                        .child(format!("{} · {}", language_name(info), info.code)),
                ),
        )
        .map(|d| {
            if active {
                d.child(div().px(px(10.0)).child(icon(Icon::Check, 18.0, theme.rubric)))
            } else if picking_daily {
                d
            } else {
                d.child(
                    icon_button(
                        ("alongside", index),
                        if alongside { Icon::Columns } else { Icon::Plus },
                        if alongside { "Remove from alongside" } else { "Read alongside" },
                        alongside,
                        layout,
                        theme,
                    )
                    .on_click(contained(move |_, cx| {
                        entity.update(cx, |app, cx| app.toggle_side(&side_id, cx));
                    })),
                )
            }
        })
        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
            if picking_daily {
                app.choose_daily_translation(Some(chosen.clone()), window, cx);
            } else {
                app.switch_translation(chosen.id.clone(), cx);
            }
        }))
}

fn open_result(
    passage: PassageRef,
    cx: &mut Context<BibleApp>,
) -> impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(move |app, _: &ClickEvent, window, cx| {
        app.close_overlay(window, cx);
        app.go_to(passage.clone(), cx);
    })
}

/// The version, and what became of the last update if that needs saying.
fn version_note(cx: &App) -> String {
    let version = concat!("Vesper ", env!("CARGO_PKG_VERSION"));
    #[cfg(not(target_family = "wasm"))]
    {
        use crate::update::{MOVE_HINT, UpdateState, state};
        match state(cx) {
            UpdateState::NeedsMove => return format!("{version}. {MOVE_HINT}"),
            UpdateState::Failed(why) => return format!("{version}. {why}"),
            UpdateState::Ready { version: next } => {
                return format!("{version}. {next} opens the next time you start Vesper.");
            }
            _ => {}
        }
    }
    let _ = cx;
    version.into()
}
