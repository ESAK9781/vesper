//! The prayer library: every prayer that comes with the app, to look through,
//! to read in place, and to add to Vespers or the memory deck with one tap.
//! Also the shorter list, in the settings of Vespers, of those said there.

use crate::memorize::prayers::{BuiltinPrayer, CATEGORIES, builtin_prayers, search_prayers};
use crate::state::{Overlay, SettingsTab};
use crate::theme::Theme;
use crate::ui::BibleApp;
use crate::ui::animation::{AnimatedValue, Unfold};
use crate::ui::kit::{
    Icon, Layout, TRANSPARENT, contained, icon, icon_button, quiet_button, segmented,
};
use crate::ui::settings::{note, side};
use crate::vespers::{Part, prayer_by_key};
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, IntoElement, ListAlignment,
    ListState, ParentElement, SharedString, Stateful, Styled, Window, div, list, prelude::*, px,
};
use std::rc::Rc;

/// The languages prayers come in, most used first.
const LANGUAGES: [(&str, &str); 4] =
    [("eng", "English"), ("lat", "Latin"), ("deu", "German"), ("grc", "Greek")];

pub(super) fn language_name(code: &str) -> &'static str {
    LANGUAGES.iter().find(|(c, _)| *c == code).map_or("English", |(_, name)| name)
}

/// The id and language of a prayer.
type Key = (&'static str, &'static str);

/// A prayer whose text is unfolded beneath its row, or folding away.
struct Unfolded {
    row: Key,
    /// The language it is read in, at first that of the row.
    pub(super) language: &'static str,
    fold: AnimatedValue,
}

/// Where the reader is within the library.
pub struct PrayerPlace {
    pub(super) language: &'static str,
    choosing_language: bool,
    category: Option<&'static str>,
    /// What was last looked for, and found.
    query: Option<(String, &'static str, Option<&'static str>)>,
    found: Rc<[&'static BuiltinPrayer]>,
    rows: ListState,
    open: Option<Unfolded>,
    closing: Option<Unfolded>,
    /// The reader is asked whether to forget this one.
    forgetting: Option<Key>,
    /// The settings page that led here.
    from: Option<SettingsTab>,
}

impl Default for PrayerPlace {
    fn default() -> Self {
        Self {
            language: "eng",
            choosing_language: false,
            category: None,
            query: None,
            found: Rc::from([]),
            rows: ListState::new(0, ListAlignment::Top, px(300.0)),
            open: None,
            closing: None,
            forgetting: None,
            from: None,
        }
    }
}

impl PrayerPlace {
    fn unfold(&mut self, row: Key) {
        let was = self.open.take().map(|mut open| {
            open.fold.set_target(0.0);
            open
        });
        if was.as_ref().is_some_and(|w| w.row == row) {
            self.closing = was;
            return;
        }
        let mut fold = match self.closing.take() {
            Some(closing) if closing.row == row => closing.fold,
            _ => AnimatedValue::for_panel(0.0),
        };
        fold.set_target(1.0);
        self.closing = was;
        self.open = Some(Unfolded { row, language: row.1, fold });
    }

    /// Moves the list so that a text opening at its foot can be seen.
    fn follow_opening(&self) {
        let Some(open) = self.open.as_ref().filter(|o| o.fold.is_animating()) else {
            return;
        };
        let at = self.found.iter().position(|p| (p.id, p.language) == open.row);
        if let Some(row) = at.and_then(|i| self.rows.bounds_for_item(i)) {
            let room = self.rows.viewport_bounds();
            let by = (row.bottom() - room.bottom()).min(row.top() - room.top());
            if by > px(0.0) {
                self.rows.scroll_by(by);
            }
        }
    }
}

/// How wide the rows are: the sheet without its border and the list of pages.
fn page_width(layout: Layout) -> f32 {
    if layout.phone { layout.width } else { (layout.width - 48.0).min(820.0) - 178.0 }
}

/// Says whether a prayer is used for something, and changes that.
fn use_button(
    id: impl Into<ElementId>,
    label: &'static str,
    on: bool,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    let color = if on { theme.rubric } else { theme.text_secondary };
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .map(|d| {
            if on {
                d.bg(theme.rubric_soft).border_color(theme.rubric.opacity(0.35))
            } else {
                d.bg(TRANSPARENT).border_color(theme.border)
            }
        })
        .map(|d| {
            if layout.phone {
                d.w(px(66.0)).h(px(46.0)).flex_col().gap(px(1.0)).text_size(px(11.5))
            } else {
                d.w(px(92.0)).h(px(30.0)).gap(px(5.0)).text_size(layout.small_text())
            }
        })
        .line_height(px(15.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .cursor_pointer()
        .hover(move |s| s.border_color(theme.rubric.opacity(0.6)))
        .active(move |s| s.bg(theme.bg_surface_hover))
        .child(icon(
            if on { Icon::Check } else { Icon::Plus },
            if layout.phone { 17.0 } else { 14.0 },
            color,
        ))
        .child(label)
}

impl BibleApp {
    /// Readies the library as it is entered, keeping the language chosen.
    pub(super) fn enter_prayers(&mut self, cx: &mut Context<Self>) {
        self.prayers = PrayerPlace { language: self.prayers.language, ..PrayerPlace::default() };
        self.prayer_input.update(cx, |input, cx| input.set_text("", cx));
    }

    /// Goes one step back within the library, or to the page that led to it.
    /// Returns whether there was one.
    pub(super) fn leave_prayers(&mut self, cx: &mut Context<Self>) -> bool {
        if self.state.overlay != Some(Overlay::Settings(SettingsTab::Prayers)) {
            return false;
        }
        if self.prayers.choosing_language {
            self.prayers.choosing_language = false;
        } else if let Some(from) = self.prayers.from.take() {
            self.state.overlay = Some(Overlay::Settings(from));
            self.enter_settings(from, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// Opens the library from another page of the settings.
    fn add_prayers(&mut self, from: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(Overlay::Settings(SettingsTab::Prayers), window, cx);
        self.prayers.from = Some(from);
    }

    /// Looks for prayers in one language, for screenshots and tests.
    pub fn find_prayers(
        &mut self,
        query: &str,
        category: Option<&'static str>,
        language: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.prayers.language = language;
        self.prayers.category = category;
        self.prayer_input.update(cx, |input, cx| input.set_text(query, cx));
        cx.notify();
    }

    /// Unfolds the text of a prayer at once. Returns whether it is listed.
    pub fn show_prayer(&mut self, id: &'static str, language: &'static str, cx: &mut Context<Self>) -> bool {
        self.look_for_prayers(cx);
        let at = self.prayers.found.iter().position(|p| p.id == id);
        if let Some(i) = at {
            let row = (id, self.prayers.found[i].language);
            let mut fold = AnimatedValue::for_panel(0.0);
            fold.snap(1.0);
            self.prayers.closing = None;
            self.prayers.open = Some(Unfolded { row, language, fold });
            self.prayers.rows.scroll_to(gpui::ListOffset { item_ix: i, offset_in_item: px(0.0) });
        }
        cx.notify();
        at.is_some()
    }

    /// Asks whether to forget a prayer, for screenshots.
    pub fn forget_prayer(&mut self, key: (&'static str, &'static str), cx: &mut Context<Self>) {
        self.settings.confirming = true;
        self.prayers.forgetting = Some(key);
        cx.notify();
    }

    /// Brings what is listed up to date with what is looked for.
    fn look_for_prayers(&mut self, cx: &mut Context<Self>) {
        let text = self.prayer_input.read(cx).text().trim().to_string();
        let place = &mut self.prayers;
        let query = (text, place.language, place.category);
        if place.query.as_ref() != Some(&query) {
            place.found = search_prayers(&query.0, query.1, query.2).into();
            place.rows.reset(place.found.len());
            place.open = None;
            place.closing = None;
            place.query = Some(query);
        }
    }

    /// Adds a prayer to the deck or removes it, asking first if that would
    /// lose what the reader has learned.
    fn toggle_memorized(&mut self, key: Key, cx: &mut Context<Self>) {
        let asked = self.settings.confirming && self.prayers.forgetting == Some(key);
        self.settings.confirming = false;
        self.prayers.forgetting = None;
        match self.state.memorized_prayer(key.0, key.1) {
            None => self.state.memorize_prayer(key.0, key.1),
            Some(item) if item.review.last_reviewed_at.is_some() && !asked => {
                self.settings.confirming = true;
                self.prayers.forgetting = Some(key);
            }
            Some(item) => {
                let id = item.key.storage_id();
                self.state.remove_memorize_item_by_storage_id(&id);
            }
        }
        cx.notify();
    }

    pub(super) fn prayers_page(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        self.look_for_prayers(cx);
        self.prayers.follow_opening();
        let theme = self.state.theme;
        let place = &self.prayers;
        let vespers = &self.state.vespers.settings;
        let silent = !vespers.prayers.is_empty()
            && !vespers.has(Part::Prayer)
            && !vespers.has(Part::OpeningPrayer);

        let search = div()
            .px(px(side(layout)))
            .flex()
            .gap(px(8.0))
            .child(div().flex_1().min_w_0().child(self.input_box(&self.prayer_input, layout, Icon::Search)))
            .child(
                quiet_button("prayer-language", language_name(place.language), layout, theme)
                    .h(px(if layout.phone { 46.0 } else { 38.0 }))
                    .gap(px(6.0))
                    .child(icon(
                        if place.choosing_language { Icon::ChevronUp } else { Icon::ChevronDown },
                        14.0,
                        theme.text_muted,
                    ))
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                        app.prayers.choosing_language = !app.prayers.choosing_language;
                        cx.notify();
                    })),
            );
        let languages = LANGUAGES.map(|(code, name)| (code, SharedString::from(name)));
        let top = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(9.0))
            .child(search)
            .when(place.choosing_language, |d| {
                d.child(div().px(px(side(layout))).child(segmented(
                    "prayer-languages",
                    &languages,
                    place.language,
                    layout,
                    theme,
                    cx,
                    |app, language, cx| {
                        app.prayers.language = language;
                        app.prayers.choosing_language = false;
                        cx.notify();
                    },
                )))
            })
            .child(self.category_chips(layout, cx))
            .when(silent, |d| {
                d.child(
                    note("Prayers are turned off in the Vespers settings.", layout, theme)
                        .px(px(side(layout))),
                )
            });

        let rows = if place.found.is_empty() {
            self.no_prayers(layout, cx).into_any_element()
        } else {
            list(
                place.rows.clone(),
                cx.processor(move |app: &mut Self, i: usize, window, cx| {
                    app.prayer_row(i, layout, window, cx)
                }),
            )
            .size_full()
            .into_any_element()
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(4.0))
            .when(!layout.phone && place.from.is_some(), |d| {
                d.child(self.back_row("Vespers", layout, cx))
            })
            .child(top)
            .child(div().flex_1().min_h_0().child(rows))
            .into_any_element()
    }

    /// The kinds of prayer: on a phone in one line that moves sideways, and
    /// all in sight on a wide screen, where a mouse could not move it.
    fn category_chips(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let chosen = self.prayers.category;
        let all = std::iter::once((None, "All"));
        div()
            .id("prayer-categories")
            .w_full()
            .when(layout.phone, |d| d.overflow_x_scroll())
            .child(
                div()
                    .px(px(side(layout)))
                    .flex()
                    .gap(px(6.0))
                    .map(|d| if layout.phone { d.flex_shrink_0() } else { d.flex_wrap() })
                    .children(
                    all.chain(CATEGORIES.iter().map(|(key, name)| (Some(*key), *name))).map(
                        |(key, name)| {
                            let on = key == chosen;
                            div()
                                .id(name)
                                .h(px(if layout.phone { 44.0 } else { 28.0 }))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .h(px(if layout.phone { 34.0 } else { 28.0 }))
                                        .px(px(12.0))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .whitespace_nowrap()
                                        .text_size(layout.small_text())
                                        .font_weight(FontWeight::MEDIUM)
                                        .map(|d| {
                                            if on {
                                                d.bg(theme.rubric).text_color(theme.on_rubric())
                                            } else {
                                                d.bg(theme.bg_app)
                                                    .text_color(theme.text_secondary)
                                                    .hover(move |s| s.bg(theme.bg_surface_hover))
                                            }
                                        })
                                        .child(name),
                                )
                                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                    // Tapped again, a kind is let go.
                                    app.prayers.category = key.filter(|_| !on);
                                    cx.notify();
                                }))
                        },
                    ),
                ),
            )
    }

    fn no_prayers(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let place = &self.prayers;
        let query = place.query.as_ref().map_or("", |q| q.0.as_str());
        let kind = CATEGORIES.iter().find(|(key, _)| Some(*key) == place.category).map(|(_, n)| *n);
        let text = match (query.is_empty(), kind) {
            (false, Some(kind)) => format!("Nothing matches “{query}” under {kind}."),
            (false, None) => format!("Nothing matches “{query}”."),
            (true, _) => format!("Nothing of this kind in {} yet.", language_name(place.language)),
        };
        div()
            .px(px(side(layout)))
            .pt(px(8.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.0))
            .child(
                div().text_size(layout.ui_text()).text_color(theme.text_secondary).child(text),
            )
            .when(kind.is_some(), |d| {
                d.child(quiet_button("every-prayer", "Look through all prayers", layout, theme).on_click(
                    cx.listener(|app, _: &ClickEvent, _, cx| {
                        app.prayers.category = None;
                        cx.notify();
                    }),
                ))
            })
    }

    /// A prayer with what it is used for, and its text if that is open.
    fn prayer_row(
        &mut self,
        i: usize,
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.state.theme;
        let Some(&listed) = self.prayers.found.get(i) else {
            return div().into_any_element();
        };
        let row = (listed.id, listed.language);
        let place = &mut self.prayers;
        if place.closing.as_mut().is_some_and(|c| c.fold.sample(window) <= 0.0) {
            place.closing = None;
        }
        let is_open = place.open.as_ref().is_some_and(|o| o.row == row);
        let unfolded = place.open.as_mut().into_iter().chain(&mut place.closing).find(|u| u.row == row);
        let (language, open) = match unfolded {
            Some(unfolded) => (unfolded.language, unfolded.fold.sample(window)),
            None => (listed.language, 0.0),
        };
        let prayer = version(listed.id, language).unwrap_or(listed);
        let key = (prayer.id, prayer.language);
        let said = self.state.vespers.settings.has_prayer(key.0, key.1);
        let learned = self.state.memorized_prayer(key.0, key.1).is_some();
        let forgetting =
            learned && self.settings.confirming && self.prayers.forgetting == Some(key);

        // Longer than any row has room for, but for the shortest words.
        let mut words = prayer.text.split_whitespace();
        let mut opening = words.by_ref().take(24).collect::<Vec<_>>().join(" ");
        if words.next().is_some() {
            opening.push('…');
        }
        if prayer.language != self.prayers.language {
            opening = format!("{} · {opening}", language_name(prayer.language));
        }
        let head = div()
            .id(("prayer", i))
            .min_h(px(if layout.phone { 64.0 } else { 50.0 }))
            .py(px(if layout.phone { 9.0 } else { 6.0 }))
            .pl(px(side(layout) - 6.0))
            .pr(px(side(layout)))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                app.prayers.unfold(row);
                cx.notify();
            }))
            .child(icon(
                if is_open { Icon::ChevronDown } else { Icon::ChevronRight },
                14.0,
                if is_open { theme.rubric } else { theme.text_muted },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
                            .line_height(px(if layout.phone { 21.0 } else { 19.0 }))
                            .text_color(if is_open { theme.rubric } else { theme.text_primary })
                            .child(prayer.title),
                    )
                    .when(!is_open, |d| d.child(note(opening, layout, theme).truncate())),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap(px(6.0))
                    .child({
                        let app = cx.entity();
                        use_button(("say", i), "Vespers", said, layout, theme).on_click(contained(
                            move |_, cx| {
                                app.update(cx, |app, cx| {
                                    app.change_vespers(|v| v.settings.toggle_prayer(key.0, key.1), cx);
                                })
                            },
                        ))
                    })
                    .child({
                        let app = cx.entity();
                        use_button(("learn", i), "Memorize", learned, layout, theme).on_click(
                            contained(move |_, cx| {
                                app.update(cx, |app, cx| app.toggle_memorized(key, cx))
                            }),
                        )
                    }),
            );
        div()
            .w_full()
            .when(i > 0, |d| {
                d.child(div().mx(px(side(layout))).h(px(1.0)).bg(theme.border.opacity(0.6)))
            })
            .child(head)
            .when(forgetting, |d| {
                d.child(div().px(px(side(layout))).pb(px(12.0)).child(self.confirmation(
                    "Stop memorizing this prayer?",
                    "What you have learned of it so far is forgotten.",
                    "Stop",
                    layout,
                    cx,
                    move |app, _, cx| app.toggle_memorized(key, cx),
                )))
            })
            .when(open > 0.0, |d| {
                let text = self.prayer_text(prayer, layout, cx);
                d.child(Unfold::new(text, px(page_width(layout)), open))
            })
            .into_any_element()
    }

    /// What unfolds beneath a row: the prayer itself, and where it is from.
    fn prayer_text(
        &self,
        prayer: &'static BuiltinPrayer,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.state.theme;
        let typography = self.state.typography;
        let size = typography.font_size_px;
        let languages: Vec<_> = LANGUAGES
            .iter()
            .filter(|(code, _)| version(prayer.id, code).is_some())
            .map(|(code, name)| (*code, SharedString::from(*name)))
            .collect();
        let source = if prayer.subtitle.contains(prayer.source) || prayer.source == "Traditional text" {
            prayer.subtitle.to_string()
        } else {
            format!("{} · {}", prayer.subtitle, prayer.source)
        };
        div()
            .w_full()
            .pl(px(side(layout) + if layout.phone { 0.0 } else { 15.0 }))
            .pr(px(side(layout)))
            .pt(px(4.0))
            .pb(px(22.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .when(languages.len() > 1, |d| {
                d.child(segmented(
                    "prayer-version",
                    &languages,
                    prayer.language,
                    layout,
                    theme,
                    cx,
                    |app, language, cx| {
                        if let Some(open) = &mut app.prayers.open {
                            open.language = language;
                        }
                        cx.notify();
                    },
                ))
            })
            .child(
                div()
                    .max_w(px(size * 30.0))
                    .flex()
                    .flex_col()
                    .gap(px(size * 0.6))
                    .font_family(typography.font.family_name())
                    .text_size(px(size))
                    .line_height(px(typography.line_height_px()))
                    .text_color(theme.text_primary)
                    .children(prayer.text.split("\n\n").map(|paragraph| {
                        // Parted a little, so that a line that wraps is not taken for two.
                        div().flex().flex_col().gap(px(size * 0.22)).children(paragraph.lines())
                    })),
            )
            .child(
                div()
                    .max_w(px(size * 30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(note(source, layout, theme).min_w_0())
                    .child(self.share_prayer_button(prayer, layout, cx)),
            )
    }

    // ----------------------------------------------------------------- Vespers

    /// The prayers said in Vespers, in their order, for its settings.
    pub(super) fn prayer_rotation(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        // One that this version does not know stays, but cannot be shown.
        let chosen: Vec<(usize, &'static BuiltinPrayer)> = self
            .state
            .vespers
            .settings
            .prayers
            .iter()
            .enumerate()
            .filter_map(|(at, key)| Some((at, prayer_by_key(key)?)))
            .collect();
        let count = chosen.len();
        let rows = (0..count).map(|i| {
            let (at, prayer) = chosen[i];
            let mv = |id: &'static str, glyph, label, to: Option<usize>, cx: &mut Context<Self>| {
                icon_button((id, i), glyph, label, false, layout, theme).map(|d| match to {
                    Some(to) => d.on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.change_vespers(|v| v.settings.prayers.swap(at, to), cx);
                    })),
                    None => d.opacity(0.25).cursor_default(),
                })
            };
            let before = i.checked_sub(1).map(|i| chosen[i].0);
            let after = chosen.get(i + 1).map(|c| c.0);
            div()
                .min_h(px(if layout.phone { 50.0 } else { 38.0 }))
                .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(layout.ui_text())
                                .text_color(theme.text_primary)
                                .child(prayer.title),
                        )
                        .when(prayer.language != "eng", |d| {
                            d.child(
                                note(language_name(prayer.language), layout, theme).flex_shrink_0(),
                            )
                        }),
                )
                .child(mv("prayer-up", Icon::ArrowUp, "Earlier", before, cx))
                .child(mv("prayer-down", Icon::ArrowDown, "Later", after, cx))
                .child(
                    icon_button(("prayer-remove", i), Icon::Close, "Remove", false, layout, theme)
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.change_vespers(
                                |v| v.settings.toggle_prayer(prayer.id, prayer.language),
                                cx,
                            );
                        })),
                )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(note(
                if count == 0 { "None yet." } else { "Said in turn, from the top." },
                layout,
                theme,
            ))
            .child(div().flex().flex_col().children(rows))
            .child(
                div().flex().child(
                    quiet_button("add-prayers", "Add prayers", layout, theme)
                        .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.add_prayers(SettingsTab::Vespers, window, cx);
                        })),
                ),
            )
    }
}

fn version(id: &str, language: &str) -> Option<&'static BuiltinPrayer> {
    builtin_prayers().iter().find(|p| p.id == id && p.language == language)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext, size};

    fn library(
        cx: &mut TestAppContext,
        width: f32,
    ) -> (gpui::Entity<BibleApp>, &mut VisualTestContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        cx.simulate_resize(size(px(width), px(800.0)));
        app.update_in(cx, |app, window, cx| {
            app.state.vespers = Default::default();
            app.state.memorize_data = Default::default();
            app.open_overlay(Overlay::Settings(SettingsTab::Prayers), window, cx);
        });
        cx.run_until_parked();
        (app, cx)
    }

    /// The middle of the button for one use in the row `i`.
    fn button(app: &BibleApp, i: usize, from_right: f32) -> gpui::Point<gpui::Pixels> {
        let row = app.prayers.rows.bounds_for_item(i).expect("the row is on the page");
        gpui::point(row.right() - px(from_right), row.top() + px(30.0))
    }

    #[gpui::test]
    fn one_tap_adds_without_opening(cx: &mut TestAppContext) {
        for width in [390.0, 1000.0] {
            let (app, cx) = library(cx, width);
            app.update(cx, |app, cx| app.find_prayers("hail mary", None, "eng", cx));
            cx.run_until_parked();
            for on in [true, false] {
                let (learn, say) =
                    app.read_with(cx, |app, _| (button(app, 0, 60.0), button(app, 0, 140.0)));
                cx.simulate_click(learn, Default::default());
                cx.simulate_click(say, Default::default());
                app.read_with(cx, |app, _| {
                    let vespers = &app.state.vespers.settings;
                    assert_eq!(vespers.has_prayer("hail-mary", "eng"), on, "at {width}");
                    assert_eq!(app.state.memorized_prayer("hail-mary", "eng").is_some(), on);
                    assert!(app.prayers.open.is_none(), "the text stays folded");
                });
            }
            let row = app.read_with(cx, |app, _| button(app, 0, 260.0));
            cx.simulate_click(row, Default::default());
            app.read_with(cx, |app, _| {
                assert_eq!(app.prayers.open.as_ref().unwrap().row, ("hail-mary", "eng"));
                assert_eq!(app.state.overlay, Some(Overlay::Settings(SettingsTab::Prayers)));
            });
            cx.simulate_click(row, Default::default());
            app.read_with(cx, |app, _| assert!(app.prayers.open.is_none()));
        }
    }

    #[gpui::test]
    fn one_text_is_open_at_a_time(cx: &mut TestAppContext) {
        let (app, cx) = library(cx, 390.0);
        app.update(cx, |app, _| {
            let place = &mut app.prayers;
            place.unfold(("lords-prayer", "eng"));
            place.unfold(("glory-be", "eng"));
            assert_eq!(place.open.as_ref().unwrap().row.0, "glory-be");
            place.unfold(("glory-be", "eng"));
            assert!(place.open.is_none());
        });
    }

    #[gpui::test]
    fn asks_before_what_was_learned_is_lost(cx: &mut TestAppContext) {
        let (app, cx) = library(cx, 390.0);
        app.update_in(cx, |app, _, cx| {
            let key = ("glory-be", "eng");
            app.toggle_memorized(key, cx);
            let item = app.state.memorize_data.deck.items.iter_mut().next().unwrap();
            item.review.last_reviewed_at = Some(chrono::Utc::now());
            app.toggle_memorized(key, cx);
            assert!(app.state.memorized_prayer(key.0, key.1).is_some(), "asked first");
            // Another prayer asks for itself.
            app.toggle_memorized(("psalm-23", "eng"), cx);
            app.toggle_memorized(key, cx);
            assert!(app.state.memorized_prayer(key.0, key.1).is_some());
            app.toggle_memorized(key, cx);
            assert!(app.state.memorized_prayer(key.0, key.1).is_none());
        });
    }

    #[gpui::test]
    fn vespers_leads_to_the_library_and_back(cx: &mut TestAppContext) {
        let (app, cx) = library(cx, 390.0);
        app.update_in(cx, |app, window, cx| {
            app.add_prayers(SettingsTab::Vespers, window, cx);
            app.prayers.choosing_language = true;
            assert!(app.settings_back(true, cx));
            assert!(!app.prayers.choosing_language);
            assert!(app.settings_back(true, cx));
            assert_eq!(app.state.overlay, Some(Overlay::Settings(SettingsTab::Vespers)));
        });
    }
}
