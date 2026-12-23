//! The Scripture page. Only what is on screen is laid out, so the longest
//! psalm scrolls as smoothly as the shortest.

use crate::models::{Chapter, LanguageCode, PassageRef};
use crate::parallel::ParallelMode;
use crate::state::{AppState, SideText};
use crate::theme::{ReadingStyle, Theme};
use crate::ui::BibleApp;
use crate::ui::flow::{Column, OnVerse, Type, VerseInk, blocks, paragraphs};
use crate::ui::kit::{Icon, Layout, icon, icon_button, quiet_button};
use crate::ui::ornaments::render_foliate_divider;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, IntoElement, ListAlignment, ListOffset,
    ListState, ParentElement, PlatformInput, Point, ScrollEvent, SharedString, Styled, TouchEvent,
    TouchId, TouchPhase, Window, div, list, prelude::*, px,
};
use std::ops::Range;
use std::rc::Rc;

/// Width of the verse number column.
const GUTTER: f32 = 30.0;

/// How the page divides up the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrangement {
    Paragraphs,
    Verses,
    /// Translations in columns.
    Columns,
    /// Each verse followed by its counterparts.
    Interleaved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Masthead,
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
    /// Changes when only the measurements do.
    measure: (u32, &'static str, bool, usize),
}

pub struct ReaderPage {
    list: ListState,
    items: Vec<Item>,
    key: Option<PageKey>,
    /// How far the finger now on the page has moved.
    swipe: Option<(f32, f32)>,
}

impl Default for ReaderPage {
    fn default() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(400.0)),
            items: Vec::new(),
            key: None,
            swipe: None,
        }
    }
}

#[cfg(test)]
impl ReaderPage {
    pub(super) fn top(&self) -> ListOffset {
        self.list.logical_scroll_top()
    }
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
    if state.is_parallel() {
        match parallel_mode(state, layout) {
            ParallelMode::SideBySide => return Arrangement::Columns,
            ParallelMode::VerseByVerse => return Arrangement::Interleaved,
            ParallelMode::OnTap => {}
        }
    }
    match state.typography.style {
        ReadingStyle::VerseByVerse => Arrangement::Verses,
        _ => Arrangement::Paragraphs,
    }
}

impl BibleApp {
    /// Brings the list of items up to date with the state.
    fn lay_out_page(&mut self, layout: Layout) {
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
            translation: state.current_translation().id.clone(),
            book: chapter.book_id.clone(),
            chapter: chapter.number,
            arrangement,
            sides: state.sides.len(),
            measure: (
                (typo.font_size_px * 10.0) as u32,
                typo.font.family_name(),
                typo.style == ReadingStyle::ClassicParagraph,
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
        let same_place = old.book == key.book && old.chapter == key.chapter;
        if same_place
            && !page.items.is_empty()
            && (old.arrangement, old.sides, &old.translation)
                == (key.arrangement, key.sides, &key.translation)
        {
            page.list.remeasure();
            return;
        }

        let top = page.list.logical_scroll_top();
        let top_verse = match page.items.get(top.item_ix) {
            Some(Item::Paragraph(range)) => Some(range.start),
            Some(Item::Verse(index)) => Some(*index),
            _ => None,
        };
        let count = chapter.verses.len();
        page.items = vec![Item::Masthead];
        match arrangement {
            Arrangement::Paragraphs => {
                page.items
                    .extend(paragraphs(&chapter.verses).into_iter().map(Item::Paragraph));
            }
            _ => {
                if arrangement == Arrangement::Columns {
                    page.items.push(Item::ColumnTitles);
                }
                page.items.extend((0..count).map(Item::Verse));
            }
        }
        page.items.push(Item::Colophon);
        page.list.reset(page.items.len());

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
        let pane = div()
            .id("reader-pane")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.bg_app);

        if self.state.current_chapter().is_none() {
            return pane.child(self.render_no_text(layout, cx)).into_any_element();
        }
        let page = list(
            self.page.list.clone(),
            cx.processor(move |app: &mut Self, index: usize, window, cx| {
                app.render_item(index, layout, width, window, cx)
            }),
        )
        .size_full();
        pane.when(layout.phone, |d| d.on_scroll(cx.listener(Self::on_swipe)))
            .child(page)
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
        layout: Layout,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(item) = self.page.items.get(index).cloned() else {
            return div().into_any_element();
        };
        let Some(chapter) = self.state.current_chapter_data.clone() else {
            return div().into_any_element();
        };
        let entity = cx.entity();
        let on_verse: OnVerse = Rc::new(move |verse, window: &mut Window, cx: &mut App| {
            let extend = window.modifiers().shift;
            entity.update(cx, |app, cx| app.tap_verse(verse, extend, cx));
        });
        let sheet = PageSheet::new(&self.state, &chapter, layout, width);
        let body = match item {
            Item::Masthead => sheet.masthead().into_any_element(),
            Item::ColumnTitles => sheet.column_titles().into_any_element(),
            Item::Paragraph(range) => sheet.paragraph(range, &on_verse, window),
            Item::Verse(i) => sheet.verse(i, &on_verse, window),
            Item::Colophon => self.render_colophon(layout, cx).into_any_element(),
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(body)
            .into_any_element()
    }

    fn render_colophon(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let label = |passage: &PassageRef| {
            let book = self.state.books().iter().find(|b| b.id == passage.book_id);
            format!("{} {}", book.map_or("", |b| &b.name), passage.chapter)
        };
        let turn = |step: i32, cx: &mut Context<Self>| {
            let Some(passage) = self.state.neighbour(step) else {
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

/// Everything needed to set one item of a chapter.
struct PageSheet<'a> {
    state: &'a AppState,
    chapter: &'a Chapter,
    layout: Layout,
    /// Width of the pane.
    width: f32,
    theme: Theme,
    ty: Type,
    arrangement: Arrangement,
}

impl<'a> PageSheet<'a> {
    fn new(state: &'a AppState, chapter: &'a Chapter, layout: Layout, width: f32) -> Self {
        let typo = state.typography;
        Self {
            state,
            chapter,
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
        }
    }

    fn padding(&self) -> f32 {
        if self.layout.phone { 20.0 } else { 36.0 }
    }

    fn has_margin(&self) -> bool {
        !self.layout.phone && self.state.typography.style == ReadingStyle::Illuminated
    }

    /// Width of the text block: about sixty-five characters.
    fn measure(&self) -> f32 {
        let margins = if self.has_margin() { 2.0 * 48.0 } else { 0.0 };
        (self.width - 2.0 * self.padding() - margins)
            .min(self.ty.size * 34.5)
            .max(200.0)
    }

    fn sides(&self) -> usize {
        self.state.sides.len().min(max_sides(self.layout))
    }

    /// Total width of the columns and the gap between them.
    fn columns(&self) -> (f32, f32) {
        let count = (self.sides() + 1) as f32;
        let gap = if self.layout.phone { 16.0 } else { 36.0 };
        let total = (self.width - 2.0 * self.padding())
            .min(count * self.ty.size * 26.0 + (count - 1.0) * gap + GUTTER);
        (total, gap)
    }

    fn ink(&self, number: u16) -> VerseInk {
        let state = self.state;
        let selected = state
            .current
            .selected_range()
            .is_some_and(|(s, e)| (s..=e).contains(&number));
        let highlight = state
            .study
            .get_verse_highlight(&self.chapter.book_id, self.chapter.number, number)
            .map(|c| self.theme.highlight_bg(c));
        let verse = PassageRef::verse(self.chapter.book_id.clone(), self.chapter.number, number);
        let has_note = state.study.note_for_passage(&verse).is_some();
        VerseInk {
            background: highlight.or(selected.then_some(self.theme.bg_accent_soft)),
            underline: if selected {
                Some(self.theme.rubric)
            } else {
                has_note.then_some(self.theme.accent.opacity(0.6))
            },
            red: state.typography.red_letter.then_some(self.theme.rubric),
            numeral: None,
        }
    }

    fn masthead(&self) -> impl IntoElement {
        let (theme, chapter) = (self.theme, self.chapter);
        let phone = self.layout.phone;
        let font = self.ty.font;
        // Only scripts with capitals are letterspaced; Arabic or Hindi would
        // come apart.
        let mut spaced = chapter.book_name.to_uppercase();
        if spaced.chars().any(char::is_uppercase) {
            spaced = spaced.chars().flat_map(|c| [c, '\u{2009}']).collect();
        }
        let translation = self.state.current_translation();
        let edition = format!("{} · {}", translation.name, language_name(translation));
        let small = |text: String, color| {
            div().font_family(font).text_size(px(12.5)).text_color(color).child(text)
        };
        div()
            .w_full()
            .px(px(self.padding()))
            .pt(px(if phone { 26.0 } else { 44.0 }))
            .pb(px(if phone { 22.0 } else { 30.0 }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.0))
            .child(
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
            .child(
                div()
                    .font_family(font)
                    .text_size(px(if phone { 28.0 } else { 32.0 }))
                    .line_height(px(if phone { 36.0 } else { 42.0 }))
                    .text_center()
                    .text_color(theme.text_primary)
                    .child(format!("{} {}", chapter.book_name, chapter.number)),
            )
            .child(render_foliate_divider((self.width - 90.0).min(290.0)))
            // Columns are headed by their own titles.
            .when(self.arrangement != Arrangement::Columns, |d| {
                d.child(small(edition, theme.text_muted).text_center())
            })
            .when_some(chapter.subtitle.clone(), |d, subtitle| {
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

    fn paragraph(&self, range: Range<usize>, on_verse: &OnVerse, window: &Window) -> AnyElement {
        let verses = &self.chapter.verses[range.clone()];
        let first = range.start == 0;
        let style = self.state.typography.style;
        let numerals = style == ReadingStyle::ClassicParagraph
            || (style == ReadingStyle::Illuminated && self.layout.phone);
        let initial = first && style != ReadingStyle::ClassicParagraph;
        let set = blocks(verses.iter().enumerate().map(|(i, verse)| {
            let mut ink = self.ink(verse.number);
            // The initial takes the place of the first number.
            if numerals && !(initial && i == 0) {
                ink.numeral = Some(self.theme.accent);
            }
            (verse, ink)
        }));
        let measure = self.measure();
        let label = match (verses.first(), verses.last()) {
            (Some(a), Some(b)) if a.number != b.number => format!("{}–{}", a.number, b.number),
            (Some(a), _) => a.number.to_string(),
            _ => String::new(),
        };
        let poetry = set.last().is_some_and(|b| b.level > 0);
        div()
            .relative()
            .w(px(measure))
            .pb(px(self.ty.line_height * if poetry { 0.6 } else { 0.35 }))
            .when(self.has_margin(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(-56.0))
                        .top_0()
                        .w(px(42.0))
                        .text_right()
                        .font_family(self.ty.font)
                        .text_size(px(12.0))
                        .line_height(px(self.ty.line_height))
                        .text_color(self.theme.text_muted)
                        .child(label),
                )
            })
            .child(
                Column {
                    id: SharedString::from(format!("p{}", range.start)),
                    width: measure,
                    ty: self.ty,
                    theme: self.theme,
                    on_verse: Some(on_verse),
                    initial,
                    indent: !first,
                }
                .render(set, window),
            )
            .into_any_element()
    }

    /// Titles above side-by-side columns.
    fn column_titles(&self) -> impl IntoElement {
        let (total, gap) = self.columns();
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
        let own = self.state.current_translation();
        div()
            .w(px(total))
            .pl(px(GUTTER))
            .pb(px(12.0))
            .flex()
            .gap(px(gap))
            .child(title(&own.name, None))
            .children(self.state.sides.iter().take(self.sides()).map(|side| {
                // Say so when the counterpart is numbered differently.
                let place = match &side.text {
                    SideText::Ready { chapters, .. }
                        if chapters.iter().any(|c| c.number != self.chapter.number) =>
                    {
                        let numbers: Vec<String> =
                            chapters.iter().map(|c| c.number.to_string()).collect();
                        Some(format!("{} {}", chapters[0].book_name, numbers.join(", ")))
                    }
                    SideText::Loading => Some("Opening…".into()),
                    SideText::Missing => Some("Doesn’t include this book".into()),
                    SideText::Failed => Some("Couldn’t be loaded".into()),
                    _ => None,
                };
                title(&side.info.name, place)
            }))
    }

    /// One verse on its own row, with any counterparts.
    fn verse(&self, index: usize, on_verse: &OnVerse, window: &Window) -> AnyElement {
        let theme = self.theme;
        let verse = &self.chapter.verses[index];
        let ink = self.ink(verse.number);
        let selected = ink.underline == Some(theme.rubric);
        // The row carries the background, so the text need not.
        let text_ink = VerseInk {
            red: ink.red,
            ..VerseInk::default()
        };
        let columns = self.arrangement == Arrangement::Columns;
        let (total, gap) = if columns {
            self.columns()
        } else {
            ((self.measure() + GUTTER).min(self.width - 40.0), 0.0)
        };
        let count = if columns { self.sides() + 1 } else { 1 };
        let column_width = (total - GUTTER - gap * (count - 1) as f32) / count as f32;
        let scale = match (columns, self.layout.phone) {
            (true, true) => 0.84,
            (true, false) => 0.96,
            _ => 1.0,
        };
        let scaled = |factor: f32, color| Type {
            size: self.ty.size * factor,
            line_height: (self.ty.line_height * factor * if columns { 0.95 } else { 1.0 }).round(),
            color,
            ..self.ty
        };
        let main_type = scaled(scale, theme.text_primary);
        let set = |name: String, set, ty: Type, width: f32| {
            Column {
                id: name.into(),
                width,
                ty,
                theme,
                on_verse: None,
                initial: index == 0 && (columns || self.arrangement == Arrangement::Verses) && !self.layout.phone,
                indent: false,
            }
            .render(set, window)
        };

        let main = set(
            format!("v{index}"),
            blocks([(verse, text_ink)]),
            main_type,
            column_width,
        );
        let counterparts: Vec<AnyElement> = if matches!(self.arrangement, Arrangement::Verses) {
            Vec::new()
        } else {
            self.state
                .sides
                .iter()
                .take(self.sides())
                .enumerate()
                .map(|(s, side)| {
                    let found = side.verses(index);
                    if found.is_empty() {
                        return div().flex_1().min_w_0().into_any_element();
                    }
                    let ty = if columns {
                        main_type
                    } else {
                        scaled(0.9, theme.text_secondary)
                    };
                    let text = set(
                        format!("v{index}s{s}"),
                        blocks(found.into_iter().map(|(_, v)| (v, text_ink))),
                        ty,
                        column_width,
                    );
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(!columns, |d| d.pt(px(4.0)))
                        .child(text)
                        .into_any_element()
                })
                .collect()
        };

        let number = verse.number;
        let on_verse = on_verse.clone();
        let breathe = if verse.paragraph && index > 0 { 12.0 } else { 0.0 };
        let base_padding = if self.arrangement == Arrangement::Interleaved { 8.0 } else { 4.0 };
        let row = div()
            .id(("verse", index))
            .w(px(total + 16.0))
            .px(px(8.0))
            .py(px(base_padding))
            .rounded(px(8.0))
            .flex()
            .items_start()
            .cursor_pointer()
            .when_some(ink.background, |d, bg| d.bg(bg))
            .when(ink.background.is_none() && !self.layout.phone, |d| {
                d.hover(move |s| s.bg(theme.bg_surface.opacity(0.7)))
            })
            .on_click(move |_: &ClickEvent, window, cx| on_verse(number, window, cx))
            .child(
                div()
                    .w(px(GUTTER))
                    .flex_shrink_0()
                    .font_family(self.ty.font)
                    .text_size(px(12.5))
                    .line_height(px(main_type.line_height))
                    .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(if selected || ink.underline.is_none() {
                        theme.rubric
                    } else {
                        // Has a note.
                        theme.accent
                    })
                    .when(ink.underline.is_some() && !selected, |d| d.underline())
                    .child(number.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .map(|d| if columns { d.gap(px(gap)) } else { d.flex_col() })
                    .child(div().when(columns, |d| d.flex_1()).min_w_0().child(main))
                    .children(counterparts),
            );
        div().pt(px(breathe)).child(row).into_any_element()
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
