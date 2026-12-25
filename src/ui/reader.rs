//! The Scripture page. Only what is on screen is laid out, so the longest
//! psalm scrolls as smoothly as the shortest.

use crate::memorize::MemoryItemKey;
use crate::models::{Chapter, LanguageCode, PassageRef, Verse};
use crate::parallel::ParallelMode;
use crate::platform::time::Instant;
use crate::state::{AppState, Side, SideText};
use crate::theme::{ReadingStyle, Theme};
use crate::ui::BibleApp;
use crate::ui::animation::{AnimatedValue, Easing, Unfold};
use crate::ui::flow::{Column, OnVerse, Type, VerseId, VerseInk, blocks, paragraphs};
use crate::ui::kit::{Icon, Layout, icon, icon_button, quiet_button};
use crate::ui::ornaments::render_foliate_divider;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight, IntoElement, ListAlignment, ListOffset,
    ListState, ParentElement, Pixels, PlatformInput, Point, ScrollEvent, SharedString, Styled, TouchEvent,
    TouchId, TouchPhase, Window, div, list, prelude::*, px,
};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// Width of the verse number column.
const GUTTER: f32 = 30.0;
/// How long turning a page takes, and jumping to another place.
const TURN: Duration = Duration::from_millis(240);
const FADE: Duration = Duration::from_millis(160);
/// How long a page takes to pale while the next one is fetched.
const PALING: Duration = Duration::from_millis(300);
const UNFOLDING: Duration = Duration::from_millis(220);

/// How the page divides up the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Arrangement {
    parallel: Parallel,
    /// One verse at a time rather than whole paragraphs.
    by_verse: bool,
}

/// Where translations alongside are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parallel {
    /// Not on the page, or only below the verse that was tapped.
    Off,
    /// In columns.
    Columns,
    /// Below each verse or paragraph.
    Interleaved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    /// With the first and last verse, if the page has only a part of the chapter.
    Masthead(Option<(u16, u16)>),
    ColumnTitles,
    Paragraph(Range<usize>),
    Verse(usize),
    Colophon,
}

/// What the current items were made from.
#[derive(Debug, Clone, PartialEq)]
struct PageKey {
    translation: String,
    book: String,
    chapter: u16,
    arrangement: Arrangement,
    sides: usize,
    /// The verses on the page, if not all of them.
    portion: Option<(usize, usize)>,
    /// Changes when only the measurements do.
    measure: (u32, &'static str, ReadingStyle, usize),
}

pub struct ReaderPage {
    pub(super) list: ListState,
    items: Vec<Item>,
    key: Option<PageKey>,
    /// How far the finger now on the page has moved.
    swipe: Option<(f32, f32)>,
    /// The page being left, until the next one has taken its place.
    past: Option<Leaf>,
    turn: Option<Turn>,
    turns: u64,
    drops: Vec<Dropdown>,
}

/// A page that is no longer the current one, as it was.
struct Leaf {
    list: ListState,
    items: Vec<Item>,
    chapter: Arc<Chapter>,
    sides: Vec<Side>,
    since: Instant,
}

impl Leaf {
    /// Pales while the next page is fetched.
    fn opacity(&self, now: Instant) -> f32 {
        let waited = now.saturating_duration_since(self.since).as_secs_f32();
        1.0 - 0.6 * (waited / PALING.as_secs_f32()).min(1.0)
    }
}

#[derive(Debug, Clone, Copy)]
struct Turn {
    id: u64,
    /// The side the new page comes from: 1 right, -1 left, 0 neither.
    from: i32,
    started: Instant,
    /// How far the old page had paled.
    opacity: f32,
}

impl Turn {
    fn duration(self) -> Duration {
        if self.from == 0 { FADE } else { TURN }
    }
}

/// Counterparts opened below the tapped verses.
struct Dropdown {
    verses: (u16, u16),
    open: AnimatedValue,
    /// Has been drawn at its full height.
    settled: bool,
}

/// Called with the translation alongside that was tapped, if it was one, and
/// the verse as that translation numbers it.
type OnTap = Rc<dyn Fn(Option<usize>, VerseId, &mut Window, &mut App)>;

impl Default for ReaderPage {
    fn default() -> Self {
        Self {
            list: new_list(),
            items: Vec::new(),
            key: None,
            swipe: None,
            past: None,
            turn: None,
            turns: 0,
            drops: Vec::new(),
        }
    }
}

#[cfg(test)]
impl ReaderPage {
    pub(super) fn top(&self) -> ListOffset {
        self.list.logical_scroll_top()
    }
}

impl ReaderPage {
    /// Keeps the page on screen until the next one is there.
    pub(super) fn set_aside(&mut self, state: &AppState) {
        let Some(chapter) = state.current_chapter_data.clone() else {
            return;
        };
        let shown = |key: &PageKey| key.book == chapter.book_id && key.chapter == chapter.number;
        if self.items.is_empty() || !self.key.as_ref().is_some_and(shown) {
            return;
        }
        self.past = Some(Leaf {
            list: std::mem::replace(&mut self.list, new_list()),
            items: std::mem::take(&mut self.items),
            chapter,
            sides: state.sides.clone(),
            since: Instant::now(),
        });
        self.turn = None;
    }

    /// Opens a dropdown below `wanted` and closes any other.
    fn unfold(&mut self, wanted: Option<(u16, u16)>, at_once: bool, now: Instant) {
        if wanted.is_some_and(|verses| !self.drops.iter().any(|d| d.verses == verses)) {
            self.drops.extend(wanted.map(|verses| Dropdown {
                verses,
                open: AnimatedValue::new(0.0, UNFOLDING, Easing::EaseOutCubic),
                settled: false,
            }));
        }
        for drop in &mut self.drops {
            drop.settled = drop.open.current() >= 1.0;
            let target = if wanted == Some(drop.verses) { 1.0 } else { 0.0 };
            if at_once {
                drop.open.snap(target);
            } else {
                drop.open.sample_at(now);
                drop.open.set_target_at(target, now);
            }
        }
        self.drops.retain(|d| d.open.target() > 0.0 || d.open.current() > 0.0);
    }
}

fn new_list() -> ListState {
    ListState::new(0, ListAlignment::Top, px(400.0))
}

/// The parallel mode in force: the reader's choice, or what suits the screen.
pub fn parallel_mode(state: &AppState, layout: Layout) -> ParallelMode {
    state.parallel_mode.unwrap_or(if layout.phone {
        ParallelMode::VerseByVerse
    } else {
        ParallelMode::SideBySide
    })
}

/// How many translations fit next to the main one.
pub fn max_sides(layout: Layout) -> usize {
    if layout.phone { 1 } else { 2 }
}

fn arrangement(state: &AppState, layout: Layout) -> Arrangement {
    let parallel = match parallel_mode(state, layout) {
        ParallelMode::SideBySide if state.is_parallel() => Parallel::Columns,
        ParallelMode::VerseByVerse if state.is_parallel() => Parallel::Interleaved,
        _ => Parallel::Off,
    };
    let by_verse = match state.typography.style {
        ReadingStyle::VerseByVerse => true,
        // Numbers in the margin need a line of their own beside other text.
        ReadingStyle::Illuminated => parallel != Parallel::Off,
        ReadingStyle::ClassicParagraph | ReadingStyle::ReadersPure => false,
    };
    Arrangement { parallel, by_verse }
}

impl BibleApp {
    /// Brings the list of items up to date with the state.
    fn lay_out_page(&mut self, layout: Layout) {
        let portion = self.office_portion();
        let state = &self.state;
        let Some(chapter) = state.current_chapter() else {
            return;
        };
        let arrangement = arrangement(state, layout);
        let typo = state.typography;
        let loaded = state
            .sides
            .iter()
            .filter(|s| !matches!(s.text, SideText::Loading))
            .count();
        let key = PageKey {
            translation: state.shown_translation().id.clone(),
            book: chapter.book_id.clone(),
            chapter: chapter.number,
            arrangement,
            sides: state.sides.len(),
            portion: portion.as_ref().map(|p| (p.start, p.end)),
            measure: (
                (typo.font_size_px * 10.0) as u32,
                typo.font.family_name(),
                typo.style,
                loaded,
            ),
        };
        let page = &mut self.page;
        let old = page.key.replace(key.clone());
        let Some(old) = old.filter(|old| *old != key).or_else(|| {
            // First page of the session.
            page.items.is_empty().then(|| key.clone())
        }) else {
            return;
        };
        let same_place =
            old.book == key.book && old.chapter == key.chapter && old.portion == key.portion;
        if same_place
            && !page.items.is_empty()
            && (old.arrangement, old.sides, &old.translation)
                == (key.arrangement, key.sides, &key.translation)
        {
            page.list.remeasure();
            return;
        }

        let (list, items) = match &page.past {
            Some(past) if page.items.is_empty() => (&past.list, &past.items),
            _ => (&page.list, &page.items),
        };
        let top = list.logical_scroll_top();
        let top_verse = match items.get(top.item_ix) {
            Some(Item::Paragraph(range)) => Some(range.start),
            Some(Item::Verse(index)) => Some(*index),
            _ => None,
        };
        let shown = portion.clone().unwrap_or(0..chapter.verses.len());
        page.items = vec![Item::Masthead(portion.map(|p| {
            (chapter.verses[p.start].number, chapter.verses[p.end - 1].number)
        }))];
        if arrangement.parallel == Parallel::Columns {
            page.items.push(Item::ColumnTitles);
        }
        if arrangement.by_verse {
            page.items.extend(shown.map(Item::Verse));
        } else {
            let within = |p: Range<usize>| Item::Paragraph(p.start + shown.start..p.end + shown.start);
            page.items.extend(paragraphs(&chapter.verses[shown.clone()]).into_iter().map(within));
        }
        page.items.push(Item::Colophon);
        page.list.reset(page.items.len());
        if !same_place {
            page.drops.clear();
        }
        if let Some(past) = &page.past {
            let follows = |step| {
                state
                    .neighbour_of(&past.chapter.book_id, past.chapter.number, step)
                    .is_some_and(|p| p.book_id == key.book && p.chapter == key.chapter)
            };
            let now = Instant::now();
            page.turns += 1;
            page.turn = Some(Turn {
                id: page.turns,
                from: [1, -1].into_iter().find(|step| follows(*step)).unwrap_or(0),
                started: now,
                opacity: past.opacity(now),
            });
        }

        // Keep the reader's place when only the arrangement changed, and open
        // at the verse when one was asked for.
        let wanted = state
            .current
            .verse
            .filter(|_| !same_place)
            .and_then(|n| chapter.verses.iter().position(|v| v.number == n))
            .or(top_verse.filter(|_| same_place));
        if let Some(verse) = wanted {
            self.scroll_to_verse(verse);
        }
    }

    pub fn scroll_to_verse(&mut self, index: usize) {
        let page = &self.page;
        let item = page.items.iter().position(|item| match item {
            Item::Paragraph(range) => range.contains(&index),
            Item::Verse(i) => *i == index,
            _ => false,
        });
        // Chapter openings show their title.
        if let Some(item) = item.filter(|_| index > 0) {
            page.list.scroll_to(ListOffset {
                item_ix: item,
                offset_in_item: px(-24.0),
            });
        }
    }

    /// Turns the page when a finger moves clearly sideways. What follows the
    /// finger's release is only the glide, which must not turn another page.
    fn on_swipe(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.touch_phase == TouchPhase::Started {
            self.page.swipe = Some((0.0, 0.0));
        }
        let Some((x, y)) = &mut self.page.swipe else {
            return;
        };
        let delta = event.delta.pixel_delta(window.line_height());
        *x += f32::from(delta.x);
        *y += f32::from(delta.y);
        let (x, y) = (*x, *y);
        match event.touch_phase {
            TouchPhase::Cancelled => self.page.swipe = None,
            TouchPhase::Ended => {
                self.page.swipe = None;
                if x.abs() > 60.0 && x.abs() > 2.0 * y.abs() {
                    self.turn_chapter(if x < 0.0 { 1 } else { -1 }, cx);
                    window.defer(cx, stop_glide);
                }
            }
            _ => {}
        }
    }

    pub fn render_reader(
        &mut self,
        layout: Layout,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.lay_out_page(layout);
        let theme = self.state.theme;
        let now = Instant::now();
        let on_tap = self.state.is_parallel() && parallel_mode(&self.state, layout) == ParallelMode::OnTap;
        let wanted = self.state.current.selected_range().filter(|_| on_tap);
        self.page.unfold(wanted, cx.reduce_motion(), now);
        let over = |turn: Turn| now.saturating_duration_since(turn.started) >= turn.duration();
        if self.page.turn.is_some_and(over) {
            (self.page.turn, self.page.past) = (None, None);
        }
        if self.state.chapter_error.is_some() {
            self.page.past = None;
        }

        let pane = div()
            .id("reader-pane")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(theme.bg_app)
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.close_verse_menu(window, cx)));
        let sheet = |list_state: &ListState, past: bool, cx: &mut Context<Self>| {
            let rows = list(
                list_state.clone(),
                cx.processor(move |app: &mut Self, index: usize, window, cx| {
                    app.render_item(index, past, layout, width, window, cx)
                }),
            )
            .size_full();
            div().id(if past { "past-leaf" } else { "leaf" }).absolute().inset_0().child(rows)
        };
        let past = self.page.past.as_ref().map(|past| sheet(&past.list, true, cx));
        if self.state.current_chapter().is_none() {
            return match past {
                Some(past) => pane.child(past.with_animation(
                    ("paling", self.page.turns),
                    Animation::new(PALING),
                    |page, t| page.opacity(1.0 - 0.6 * t),
                )),
                None => pane.child(self.render_no_text(layout, cx)),
            }
            .into_any_element();
        }

        let page = sheet(&self.page.list, false, cx);
        let pane = pane.when(layout.phone, |d| d.on_scroll(cx.listener(Self::on_swipe)));
        let Some(turn) = self.page.turn else {
            return pane.child(page).into_any_element();
        };
        // On a phone the pages pass by whole, on a wide window they only shift.
        let way = turn.from as f32 * if layout.phone { width } else { 90.0 };
        let motion = |name: &'static str| {
            let easing = Easing::EaseOutCubic;
            ((name, turn.id), Animation::new(turn.duration()).with_easing(move |t| easing.apply(t)))
        };
        let (old_id, old_motion) = motion("page-leaves");
        let (new_id, new_motion) = motion("page-comes");
        pane.children(past.map(|past| {
            past.with_animation(old_id, old_motion, move |page, t| {
                page.left(px(-way * t)).right(px(way * t)).opacity(turn.opacity * (1.0 - 1.6 * t).max(0.0))
            })
        }))
        .child(page.with_animation(new_id, new_motion, move |page, t| {
            let left = way * (1.0 - t);
            page.left(px(left)).right(px(-left)).opacity(((t - 0.25) / 0.75).max(0.0))
        }))
        .into_any_element()
    }

    fn render_no_text(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let (title, detail) = match &self.state.chapter_error {
            Some(message) => ("This chapter isn’t here yet", message.clone()),
            None => ("", String::new()),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .px(px(28.0))
            .when(self.state.chapter_error.is_some(), |d| {
                d.child(crate::ui::kit::heading(title, 22.0, theme))
                    .child(
                        div()
                            .max_w(px(420.0))
                            .text_center()
                            .text_size(layout.ui_text())
                            .text_color(theme.text_secondary)
                            .child(detail),
                    )
                    .child(
                        quiet_button("retry-chapter", "Try again", layout, theme)
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.load_passage(cx))),
                    )
            })
    }

    fn render_item(
        &mut self,
        index: usize,
        past: bool,
        layout: Layout,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let leaf = self.page.past.as_ref().filter(|_| past);
        let (items, chapter, sides) = match leaf {
            Some(leaf) => (&leaf.items, Some(&leaf.chapter), &leaf.sides),
            None => (&self.page.items, self.state.current_chapter_data.as_ref(), &self.state.sides),
        };
        let (Some(item), Some(chapter)) = (items.get(index).cloned(), chapter.cloned()) else {
            return div().into_any_element();
        };
        let entity = cx.entity();
        let on_tap: OnTap = Rc::new(move |side, verse, window: &mut Window, cx: &mut App| {
            let extend = window.modifiers().shift;
            entity.update(cx, |app, cx| {
                if !past {
                    app.tap_verse_in(side, verse, extend, cx);
                    // A dropdown sees to this itself; see `keep_above_card`.
                    let unfolds = app.state.is_parallel() && parallel_mode(&app.state, layout) == ParallelMode::OnTap;
                    if layout.phone && !unfolds && app.state.current.verse.is_some() {
                        keep_tap_above_card(app.page.list.clone(), window.mouse_position().y, window, cx);
                    }
                }
            });
        });
        let sheet = PageSheet::new(&self.state, &chapter, sides, !past, layout, width);
        let body = match item {
            Item::Masthead(portion) => {
                let place = PassageRef::chapter(chapter.book_id.clone(), chapter.number);
                let share = self.share_chapter_button("share-chapter", layout, cx);
                sheet.masthead(portion, share, self.chapter_star("chapter-star", place, layout, cx)).into_any_element()
            }
            Item::ColumnTitles => sheet.column_titles().into_any_element(),
            Item::Paragraph(range) => {
                let drops = self.dropdowns(&sheet, range.clone(), &on_tap, window);
                sheet.paragraph(range, &on_tap, drops, window)
            }
            Item::Verse(i) => {
                let drops = self.dropdowns(&sheet, i..i + 1, &on_tap, window);
                let row = sheet.verse(i, &on_tap, window);
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(row)
                    .children(drops.into_iter().map(|(_, drop)| drop))
                    .into_any_element()
            }
            Item::Colophon => self.render_colophon(&chapter, layout, cx).into_any_element(),
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(body)
            .into_any_element()
    }

    /// What is unfolded below verses of `range`, with the verse it comes after.
    fn dropdowns(
        &self,
        sheet: &PageSheet,
        range: Range<usize>,
        on_tap: &OnTap,
        window: &mut Window,
    ) -> Vec<(VerseId, AnyElement)> {
        if !sheet.live {
            return Vec::new();
        }
        let verses = &sheet.chapter.verses[range];
        let mut out = Vec::new();
        for drop in &self.page.drops {
            let (_, end) = drop.verses;
            if !verses.iter().any(|v| v.number == end) {
                continue;
            }
            let width = sheet.measure();
            let content = sheet.counterparts(drop.verses, width, on_tap, window);
            let open = drop.open.current();
            let mut unfold = Unfold::new(content, px(width), open);
            if drop.open.is_animating() {
                window.request_animation_frame();
            }
            if drop.open.target() > 0.0 && !drop.settled {
                let (list, phone) = (self.page.list.clone(), sheet.layout.phone);
                unfold = unfold.on_placed(move |bounds, window, cx| {
                    keep_above_card(list, bounds, phone, window, cx);
                });
            }
            out.push(((sheet.chapter.number, end), unfold.into_any_element()));
        }
        out
    }

    fn render_colophon(&self, chapter: &Chapter, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let label = |passage: &PassageRef| {
            let book = self.state.books().iter().find(|b| b.id == passage.book_id);
            format!("{} {}", book.map_or("", |b| &b.name), passage.chapter)
        };
        let turn = |step: i32, cx: &mut Context<Self>| {
            let Some(passage) = self.state.neighbour_of(&chapter.book_id, chapter.number, step) else {
                return div().into_any_element();
            };
            let (name, glyph) = if step < 0 {
                ("previous-chapter", Icon::ChevronLeft)
            } else {
                ("next-chapter", Icon::ChevronRight)
            };
            div()
                .id(name)
                .h(layout.target())
                .px(px(10.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .font_family(self.state.typography.font.family_name())
                .text_size(px(16.0))
                .text_color(theme.text_secondary)
                .cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover).text_color(theme.text_primary))
                .when(step < 0, |d| d.child(icon(glyph, 16.0, theme.text_muted)))
                .child(label(&passage))
                .when(step > 0, |d| d.child(icon(glyph, 16.0, theme.text_muted)))
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.turn_chapter(step, cx)))
                .into_any_element()
        };
        let in_office = self.state.office_place.is_some();
        // Clear of the verse card and the floating buttons.
        let foot = if layout.phone { 110.0 } else { 90.0 };
        div()
            .w_full()
            .max_w(px(560.0))
            .px(px(16.0))
            .pt(px(30.0))
            .pb(px(foot))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(20.0))
            .child(render_foliate_divider((layout.width - 110.0).min(250.0)))
            .when(!self.state.within_vespers(), |d| {
                let place = PassageRef::chapter(chapter.book_id.clone(), chapter.number);
                d.child(
                    div()
                        .max_w_full()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(self.ribbon_at_end(&place, layout, cx))
                        .child(self.chapter_star("chapter-star-at-end", place, layout, cx))
                        .child(self.share_chapter_button("share-chapter-at-end", layout, cx)),
                )
            })
            .when(in_office, |d| d.child(self.office_onward(theme.rubric, cx)))
            .when(!in_office, |d| {
                d.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(turn(-1, cx))
                        .child(turn(1, cx)),
                )
            })
    }

    /// Chapter buttons within reach of the thumb.
    pub fn render_thumb_buttons(&self, layout: Layout, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !layout.phone || self.state.current.verse.is_some() || self.state.office_place.is_some() {
            return None;
        }
        let theme = self.state.theme;
        let button = |step: i32, glyph, label, cx: &mut Context<Self>| {
            self.state.neighbour(step).map(|_| {
                icon_button(label, glyph, label, false, layout, theme)
                    .rounded_full()
                    .bg(theme.bg_surface.opacity(0.94))
                    .border_1()
                    .border_color(theme.border)
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.turn_chapter(step, cx);
                    }))
            })
        };
        Some(
            div()
                .absolute()
                .bottom(px(14.0))
                .left(px(14.0))
                .right(px(14.0))
                .flex()
                .justify_between()
                .child(div().children(button(-1, Icon::ChevronLeft, "Previous chapter", cx)))
                .child(div().children(button(1, Icon::ChevronRight, "Next chapter", cx)))
                .into_any_element(),
        )
    }
}

/// Moves the page up when the verse card would cover what was just tapped.
fn keep_tap_above_card(list: ListState, tapped: Pixels, window: &mut Window, cx: &mut App) {
    /// The card, and the line that was tapped.
    const CARD: f32 = 200.0 + 40.0;
    window.defer(cx, move |window, _| {
        let hidden = tapped - (list.viewport_bounds().bottom() - px(CARD));
        if hidden >= px(1.0) {
            list.scroll_by(hidden);
            window.refresh();
        }
    });
}

/// Scrolls along while a dropdown opens, so that its foot stays clear of the
/// verse card, unless that would push the verse itself off the page.
fn keep_above_card(list: ListState, drop: Bounds<Pixels>, phone: bool, window: &mut Window, cx: &mut App) {
    const VERSE_ROOM: f32 = 90.0;
    let card = px(if phone { 236.0 } else { 196.0 });
    // The list is busy until it has been laid out.
    window.defer(cx, move |window, _| {
        let page = list.viewport_bounds();
        let hidden = drop.bottom() - (page.bottom() - card);
        let by = hidden.min(drop.top() - page.top() - px(VERSE_ROOM));
        if by >= px(1.0) {
            list.scroll_by(by);
            window.refresh();
        }
    });
}

/// How a piece of one translation is set.
struct Setting {
    ty: Type,
    width: f32,
    initial: bool,
    indent: bool,
    numerals: bool,
}

/// Everything needed to set one item of a chapter.
struct PageSheet<'a> {
    state: &'a AppState,
    chapter: &'a Chapter,
    sides: &'a [Side],
    /// Not a page that is being left.
    live: bool,
    layout: Layout,
    /// Width of the pane.
    width: f32,
    theme: Theme,
    ty: Type,
    arrangement: Arrangement,
    /// What is being memorized from the main text, then from each side.
    memorized: Vec<Vec<&'a MemoryItemKey>>,
}

impl<'a> PageSheet<'a> {
    fn new(
        state: &'a AppState,
        chapter: &'a Chapter,
        sides: &'a [Side],
        live: bool,
        layout: Layout,
        width: f32,
    ) -> Self {
        let typo = state.typography;
        let translations = std::iter::once(state.shown_translation()).chain(sides.iter().map(|s| &s.info));
        Self {
            state,
            chapter,
            sides,
            live,
            layout,
            width,
            theme: state.theme,
            ty: Type {
                font: typo.font.family_name(),
                size: typo.font_size_px,
                line_height: typo.line_height_px(),
                color: state.theme.text_primary,
            },
            arrangement: arrangement(state, layout),
            memorized: translations.map(|t| state.memorized_in(t, &chapter.book_id)).collect(),
        }
    }

    fn style(&self) -> ReadingStyle {
        self.state.typography.style
    }

    fn padding(&self) -> f32 {
        if self.layout.phone { 20.0 } else { 36.0 }
    }

    fn has_margin(&self) -> bool {
        !self.layout.phone && !self.arrangement.by_verse && self.style() == ReadingStyle::Illuminated
    }

    /// Width of the text block: about sixty-five characters.
    fn measure(&self) -> f32 {
        let margins = if self.has_margin() { 2.0 * 48.0 } else { 0.0 };
        (self.width - 2.0 * self.padding() - margins)
            .min(self.ty.size * 34.5)
            .max(200.0)
    }

    /// How many translations alongside are on the page.
    fn shown_sides(&self) -> usize {
        match self.arrangement.parallel {
            Parallel::Off => 0,
            _ => self.sides.len().min(max_sides(self.layout)),
        }
    }

    fn gutter(&self) -> f32 {
        if self.arrangement.by_verse { GUTTER } else { 0.0 }
    }

    /// Total width of the columns, the gap between them, and the width of one.
    fn columns(&self) -> (f32, f32, f32) {
        let count = (self.shown_sides() + 1) as f32;
        let gap = if self.layout.phone { 16.0 } else { 36.0 };
        let gaps = (count - 1.0) * gap;
        let total = (self.width - 2.0 * self.padding())
            .min(count * self.ty.size * 26.0 + gaps + self.gutter());
        (total, gap, (total - self.gutter() - gaps) / count)
    }

    /// Type for the main text or a translation alongside.
    fn type_of(&self, side: Option<usize>) -> Type {
        let (factor, leading, color) = match (self.arrangement.parallel, side) {
            (Parallel::Columns, _) => (if self.layout.phone { 0.84 } else { 0.96 }, 0.95, self.ty.color),
            (_, Some(_)) => (0.9, 1.0, self.theme.text_secondary),
            _ => (1.0, 1.0, self.ty.color),
        };
        Type {
            size: self.ty.size * factor,
            line_height: (self.ty.line_height * factor * leading).round(),
            color,
            ..self.ty
        }
    }

    /// The ink for one verse. `row` is the main verse it belongs to.
    fn ink(&self, side: Option<usize>, row: usize, (chapter, number): VerseId) -> VerseInk {
        let (state, theme) = (self.state, self.theme);
        let main = PassageRef::verse(
            self.chapter.book_id.clone(),
            self.chapter.number,
            self.chapter.verses[row].number,
        );
        let within = |passage: &PassageRef, number: u16| {
            self.live && passage.selected_range().is_some_and(|(s, e)| (s..=e).contains(&number))
        };
        let picked = state.side_pick.as_ref().zip(state.picked_side());
        let selected = match (&picked, side) {
            (Some((pick, at)), Some(side)) => {
                *at == side && pick.passage.chapter == chapter && within(&pick.passage, number)
            }
            (None, None) => within(&state.current, number),
            _ => false,
        };
        // The same verse in the other translations is only tinted.
        let beside = !selected && self.shown_sides() > 0 && within(&state.current, main.verse.unwrap_or(0));
        let has_note = side.is_none() && state.study.note_for_passage(&main).is_some();
        VerseInk {
            chapter,
            background: (state.study.get_highlight(&main).map(|c| theme.highlight_bg(c)))
                .or(selected.then_some(theme.bg_accent_soft))
                .or(beside.then_some(theme.bg_accent_soft.opacity(0.45))),
            underline: if selected {
                Some(theme.rubric)
            } else {
                has_note.then_some(theme.accent.opacity(0.85))
            },
            red: state.typography.red_letter.then_some(theme.rubric),
            numeral: None,
            psalm: self.chapter.book_id == "PSA",
            memorized: self.memorized[side.map_or(0, |s| s + 1)]
                .iter()
                .any(|key| key.covers_verse(&self.chapter.book_id, chapter, number))
                .then_some(theme.text_muted.opacity(0.8)),
        }
    }

    /// The verses of one translation for a stretch of the main text, each with
    /// the main verse it belongs to.
    fn verses(&self, side: Option<usize>, rows: Range<usize>) -> Vec<(usize, u16, &'a Verse)> {
        let (chapter, sides) = (self.chapter, self.sides);
        match side {
            None => rows.map(|row| (row, chapter.number, &chapter.verses[row])).collect(),
            Some(side) => rows
                .flat_map(|row| sides[side].verses(row).into_iter().map(move |(c, v)| (row, c, v)))
                .collect(),
        }
    }

    /// Sets a stretch of one translation as running text.
    fn flowing(
        &self,
        side: Option<usize>,
        rows: Range<usize>,
        setting: Setting,
        on_tap: &OnTap,
        drops: Vec<(VerseId, AnyElement)>,
        window: &Window,
    ) -> AnyElement {
        let set = blocks(self.verses(side, rows.clone()).into_iter().enumerate().map(
            |(i, (row, chapter, verse))| {
                let mut ink = self.ink(side, row, (chapter, verse.number));
                // The initial takes the place of the first number.
                if setting.numerals && !(setting.initial && i == 0) {
                    ink.numeral = Some(self.theme.accent);
                }
                (verse, ink)
            },
        ));
        let id = format!("p{}{}", rows.start, side_name(side));
        self.column(id, side, setting, on_tap).render_with(set, drops, window)
    }

    fn column(&self, id: String, side: Option<usize>, setting: Setting, on_tap: &OnTap) -> Column {
        let on_tap = on_tap.clone();
        let on_verse: OnVerse = Rc::new(move |verse, window, cx| on_tap(side, verse, window, cx));
        Column {
            id: id.into(),
            width: setting.width,
            ty: setting.ty,
            theme: self.theme,
            on_verse: Some(on_verse),
            initial: setting.initial,
            indent: setting.indent,
        }
    }

    fn masthead(&self, portion: Option<(u16, u16)>, share: impl IntoElement, star: impl IntoElement) -> impl IntoElement {
        let (theme, chapter) = (self.theme, self.chapter);
        let (phone, short) = (self.layout.phone, self.layout.short());
        let font = self.ty.font;
        // Only scripts with capitals are letterspaced; Arabic or Hindi would
        // come apart.
        let mut spaced = chapter.book_name.to_uppercase();
        if spaced.chars().any(char::is_uppercase) {
            spaced = spaced.chars().flat_map(|c| [c, '\u{2009}']).collect();
        }
        let translation = self.state.shown_translation();
        let edition = format!("{} · {}", translation.name, language_name(translation));
        // Which ribbon goes along from here.
        let ribbon = (!self.state.within_vespers())
            .then(|| self.state.followed_ribbon(&chapter.book_id, chapter.number))
            .flatten()
            .map(|ribbon| ribbon.label.clone());
        let small = |text: String, color| {
            div().font_family(font).text_size(px(12.5)).text_color(color).child(text)
        };
        div()
            .w_full()
            .px(px(self.padding()))
            .pt(px(if short { 14.0 } else if phone { 26.0 } else { 44.0 }))
            .pb(px(if short { 16.0 } else if phone { 22.0 } else { 30.0 }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.0))
            // It says what the title does; a short screen has more text instead.
            .when(!short, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .items_center()
                        .gap(px(9.0))
                        .child(small(spaced, theme.text_muted))
                        .child(small("❦".into(), theme.accent))
                        .child(
                            small(format!("CHAPTER {}", to_roman(chapter.number)), theme.rubric)
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                )
            })
            .child(
                div()
                    .max_w_full()
                    // The title stays in the middle between its two buttons.
                    .flex()
                    .items_center()
                    .child(share)
                    .child(
                        div()
                            .min_w_0()
                            .font_family(font)
                            .text_size(px(if phone { 28.0 } else { 32.0 }))
                            .line_height(px(if phone { 36.0 } else { 42.0 }))
                            .text_center()
                            .text_color(theme.text_primary)
                            .child(match portion {
                        Some((a, b)) if a < b => format!("{} {}:{a}–{b}", chapter.book_name, chapter.number),
                        Some((a, _)) => format!("{} {}:{a}", chapter.book_name, chapter.number),
                        None => format!("{} {}", chapter.book_name, chapter.number),
                    }),
                    )
                    .child(star),
            )
            .child(render_foliate_divider((self.width - 90.0).min(290.0)))
            // Columns are headed by their own titles.
            .when(self.arrangement.parallel != Parallel::Columns, |d| {
                d.child(small(edition, theme.text_muted).text_center())
            })
            .children(ribbon.map(|label| {
                div()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon(Icon::RibbonFilled, 13.0, theme.rubric))
                    .child(small(label, theme.rubric).min_w_0().truncate())
            }))
            .when_some(chapter.subtitle.clone().filter(|_| portion.is_none_or(|(first, _)| first == 1)), |d, subtitle| {
                d.child(
                    div()
                        .pt(px(8.0))
                        .max_w(px(460.0))
                        .font_family(font)
                        .italic()
                        .text_center()
                        .text_size(px(self.ty.size * 0.92))
                        .line_height(px(self.ty.size * 1.45))
                        .text_color(theme.text_secondary)
                        .child(subtitle),
                )
            })
    }

    fn paragraph(
        &self,
        range: Range<usize>,
        on_tap: &OnTap,
        drops: Vec<(VerseId, AnyElement)>,
        window: &Window,
    ) -> AnyElement {
        let first = range.start == 0;
        let style = self.style();
        let classic = style == ReadingStyle::ClassicParagraph;
        let columns = self.arrangement.parallel == Parallel::Columns;
        let (width, gap, column) = if columns {
            self.columns()
        } else {
            (self.measure(), 0.0, self.measure())
        };
        let setting = |side: Option<usize>| Setting {
            ty: self.type_of(side),
            width: column,
            initial: first && !classic && (columns || side.is_none()),
            // Without an initial, a book sets in every paragraph alike.
            indent: classic || !first,
            numerals: classic || (style == ReadingStyle::Illuminated && self.layout.phone),
        };
        let poetry = self.chapter.verses[range.clone()].last().is_some_and(|v| !v.lines.is_empty());
        let space = match (classic, poetry, self.arrangement.parallel) {
            (_, _, Parallel::Interleaved) => 0.8,
            (true, false, _) => 0.0,
            (false, false, _) => 0.35,
            (_, true, _) => 0.6,
        };
        let numbers = &self.chapter.verses[range.clone()];
        let label = match (numbers.first(), numbers.last()) {
            (Some(a), Some(b)) if a.number != b.number => format!("{}–{}", a.number, b.number),
            (Some(a), _) => a.number.to_string(),
            _ => String::new(),
        };
        let main = self.flowing(None, range.clone(), setting(None), on_tap, drops, window);
        let sides = (0..self.shown_sides()).map(|s| {
            let text = self.flowing(Some(s), range.clone(), setting(Some(s)), on_tap, Vec::new(), window);
            div().w(px(column)).min_w_0().when(!columns, |d| d.pt(px(self.ty.line_height * 0.2))).child(text)
        });
        div()
            .relative()
            .w(px(width))
            .pb(px(self.ty.line_height * space))
            .when(self.has_margin(), |d| {
                d.child(
                    div()
                        .absolute()
                        // Wide enough for 121–123 on one line.
                        .left(px(-70.0))
                        .top_0()
                        .w(px(56.0))
                        .text_right()
                        .font_family(self.ty.font)
                        .text_size(px(12.0))
                        .line_height(px(self.ty.line_height))
                        .text_color(self.theme.text_muted)
                        .child(label),
                )
            })
            .flex()
            .map(|d| if columns { d.items_start().gap(px(gap)) } else { d.flex_col() })
            .child(div().w(px(column)).min_w_0().child(main))
            .children(sides)
            .into_any_element()
    }

    /// The tapped verses in the translations alongside, to unfold below them.
    fn counterparts(&self, (start, end): (u16, u16), width: f32, on_tap: &OnTap, window: &Window) -> AnyElement {
        const PADDING: f32 = 16.0;
        let theme = self.theme;
        let chosen = |v: &Verse| (start..=end).contains(&v.number);
        let verses = &self.chapter.verses;
        let first = verses.iter().position(chosen).unwrap_or(0);
        let rows = first..verses.iter().rposition(chosen).map_or(first, |last| last + 1);
        let texts = self.sides.iter().enumerate().map(|(s, side)| {
            let text = if self.verses(Some(s), rows.clone()).is_empty() {
                div()
                    .text_size(self.layout.ui_text())
                    .text_color(theme.text_muted)
                    .child(side_status(side).unwrap_or("No matching verse"))
                    .into_any_element()
            } else {
                let setting = Setting {
                    ty: Type { color: theme.text_primary, ..self.type_of(Some(s)) },
                    width: width - 2.0 * PADDING - 2.0,
                    initial: false,
                    indent: false,
                    numerals: rows.len() > 1,
                };
                self.flowing(Some(s), rows.clone(), setting, on_tap, Vec::new(), window)
            };
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(self.layout.small_text())
                        .line_height(px(18.0))
                        .text_color(theme.rubric)
                        .child(side.info.name.clone()),
                )
                .child(text)
        });
        div()
            .w(px(width))
            .pt(px(5.0))
            .pb(px(9.0))
            .child(
                div()
                    .id(("counterparts", usize::from(end)))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w_full()
                    .px(px(PADDING))
                    .py(px(11.0))
                    .rounded(px(10.0))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .children(texts),
            )
            .into_any_element()
    }

    /// Titles above side-by-side columns.
    fn column_titles(&self) -> impl IntoElement {
        let (total, gap, _) = self.columns();
        let theme = self.theme;
        let title = |name: &str, place: Option<String>| {
            div()
                .flex_1()
                .min_w_0()
                .pb(px(8.0))
                .border_b_1()
                .border_color(theme.border)
                .font_family(self.ty.font)
                .text_size(px(if self.layout.phone { 13.0 } else { 14.0 }))
                .line_height(px(19.0))
                .child(div().text_color(theme.rubric).child(name.to_string()))
                .children(place.map(|p| div().text_color(theme.text_muted).child(p)))
        };
        let own = self.state.shown_translation();
        div()
            .w(px(total))
            .pl(px(self.gutter()))
            .pb(px(12.0))
            .flex()
            .gap(px(gap))
            .child(title(&own.name, None))
            .children(self.sides.iter().take(self.shown_sides()).map(|side| {
                // Say so when the counterpart is numbered differently.
                let place = match &side.text {
                    SideText::Ready { chapters, .. }
                        if chapters.iter().any(|c| c.number != self.chapter.number) =>
                    {
                        let numbers: Vec<String> =
                            chapters.iter().map(|c| c.number.to_string()).collect();
                        Some(format!("{} {}", chapters[0].book_name, numbers.join(", ")))
                    }
                    _ => side_status(side).map(String::from),
                };
                title(&side.info.name, place)
            }))
    }

    /// One verse on its own row, with any counterparts.
    fn verse(&self, index: usize, on_tap: &OnTap, window: &Window) -> AnyElement {
        const CELL_PADDING: f32 = 7.0;
        let theme = self.theme;
        let verse = &self.chapter.verses[index];
        let parallel = self.arrangement.parallel;
        let columns = parallel == Parallel::Columns;
        let ruled = parallel != Parallel::Off && self.style() == ReadingStyle::VerseByVerse;
        let (total, gap, width) = if columns {
            self.columns()
        } else {
            let total = (self.measure() + GUTTER).min(self.width - 2.0 * self.padding());
            (total, 0.0, total - GUTTER)
        };
        let cell = |side: Option<usize>| {
            let wide = div().flex_shrink_0().w(px(width));
            let found = self.verses(side, index..index + 1);
            let Some((_, chapter, first)) = found.first() else {
                return wide.into_any_element();
            };
            let first = (*chapter, first.number);
            let alone = found.len() == 1;
            let ink = self.ink(side, index, first);
            let set = blocks(found.iter().map(|(row, chapter, verse)| {
                let ink = self.ink(side, *row, (*chapter, verse.number));
                // The cell carries the background of its only verse.
                (*verse, if alone { VerseInk { background: None, underline: None, ..ink } } else { ink })
            }));
            let setting = Setting {
                ty: self.type_of(side),
                width,
                initial: index == 0
                    && match parallel {
                        Parallel::Off => !self.layout.phone,
                        Parallel::Columns => !ruled,
                        Parallel::Interleaved => !ruled && side.is_none(),
                    },
                indent: false,
                numerals: false,
            };
            let name = format!("v{index}{}", side_name(side));
            let text = self.column(name.clone(), side, setting, on_tap).render(set, window);
            let background = ink.background.filter(|_| alone);
            let on_tap = on_tap.clone();
            wide.child(
                div()
                    .id(SharedString::from(format!("cell-{name}")))
                    .mx(px(-CELL_PADDING))
                    .px(px(CELL_PADDING))
                    .py(px(if columns { 4.0 } else { 3.0 }))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .when_some(background, |d, bg| d.bg(bg))
                    .when(background.is_none() && !self.layout.phone, |d| {
                        d.hover(move |s| s.bg(theme.bg_surface.opacity(0.7)))
                    })
                    .on_click(move |_: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        on_tap(side, first, window, cx);
                    })
                    .child(text),
            )
            .into_any_element()
        };

        let ink = self.ink(None, index, (self.chapter.number, verse.number));
        let selected = ink.underline == Some(theme.rubric);
        let noted = ink.underline.is_some() && !selected;
        let breathe = if verse.paragraph && index > 0 && !ruled { 12.0 } else { 0.0 };
        div()
            .w(px(total))
            .mt(px(breathe))
            .py(px(match parallel {
                Parallel::Interleaved => 6.0,
                _ if ruled => 3.0,
                _ => 0.0,
            }))
            .when(ruled, |d| d.border_b_1().border_color(theme.border.opacity(0.7)))
            .flex()
            .items_start()
            .child(
                div()
                    .w(px(GUTTER))
                    .pt(px(if columns { 4.0 } else { 3.0 }))
                    .flex_shrink_0()
                    .font_family(self.ty.font)
                    .text_size(px(12.5))
                    .line_height(px(self.type_of(None).line_height))
                    .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(if noted { theme.accent } else { theme.rubric })
                    .when(noted, |d| d.underline())
                    .child(verse.number.to_string()),
            )
            .child(
                div()
                    .flex()
                    .map(|d| if columns { d.gap(px(gap)) } else { d.flex_col() })
                    .child(cell(None))
                    .children((0..self.shown_sides()).map(|s| cell(Some(s)))),
            )
            .into_any_element()
    }
}

fn side_name(side: Option<usize>) -> String {
    side.map_or(String::new(), |s| format!("s{s}"))
}

/// Why a translation alongside has no text, if it has none.
fn side_status(side: &Side) -> Option<&'static str> {
    match side.text {
        SideText::Ready { .. } => None,
        SideText::Loading => Some("Opening…"),
        SideText::Missing => Some("Doesn’t include this book"),
        SideText::Failed => Some("Couldn’t be loaded"),
    }
}

pub fn language_name(info: &crate::models::TranslationInfo) -> String {
    if info.language_name.trim().is_empty() {
        LanguageCode(info.language.clone()).display_name()
    } else {
        info.language_name.clone()
    }
}

fn to_roman(mut n: u16) -> String {
    const TABLE: [(u16, &str); 9] = [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (value, symbol) in TABLE {
        while n >= value {
            out.push_str(symbol);
            n -= value;
        }
    }
    out
}

/// Ends the glide after a swipe. While it runs, the next tap would only stop it
/// instead of reaching the new page.
pub(super) fn stop_glide(window: &mut Window, cx: &mut App) {
    for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
        let touch = TouchEvent {
            id: TouchId(u64::MAX),
            phase,
            position: Point::default(),
            predicted_position: None,
            force: None,
        };
        window.dispatch_event(PlatformInput::Touch(touch), cx);
    }
}
