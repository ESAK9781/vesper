//! Typesetting for Scripture: turns verses into paragraphs and lines of
//! poetry, and wraps them around an illuminated initial.

use crate::models::Verse;
use crate::theme::Theme;
use crate::ui::ornaments::drop_cap_ornaments;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, Hsla, IntoElement,
    ParentElement, Pixels, SharedString, Styled, StyledText, TextRun, Window, div, prelude::*, px,
    svg,
};
use std::ops::Range;
use std::rc::Rc;

/// Lines of text the illuminated initial stands beside.
const CAP_LINES: usize = 3;
const CAP_GAP: f32 = 12.0;
/// Columns narrower than this are set without an initial.
const MIN_WIDTH_FOR_CAP: f32 = 230.0;
/// How far the first line of a paragraph is set in, in ems.
const INDENT: f32 = 1.5;
/// The same as text, an em space and an en space.
const INDENT_SPACES: &str = "\u{2003}\u{2002}";

/// Typeface and measure of a run of text.
#[derive(Debug, Clone, Copy)]
pub struct Type {
    pub font: &'static str,
    pub size: f32,
    pub line_height: f32,
    pub color: Hsla,
}

/// Chapter and number of a verse, in the numbering of its own translation.
pub type VerseId = (u16, u16);

/// How one verse is coloured, and the chapter it is from.
#[derive(Debug, Clone, Copy, Default)]
pub struct VerseInk {
    pub chapter: u16,
    pub background: Option<Hsla>,
    pub underline: Option<Hsla>,
    /// Colour for the words of Jesus.
    pub red: Option<Hsla>,
    /// Colour of the verse number, if numbers are set in the text.
    pub numeral: Option<Hsla>,
    /// Colour of the thin line under a verse that is being memorized. The line
    /// is heavier, in the colour of `underline`, where both are asked for.
    pub memorized: Option<Hsla>,
    /// Part of a psalm, whose title is centred like the lines after it.
    pub psalm: bool,
}

/// Called with the verse that was clicked.
pub type OnVerse = Rc<dyn Fn(VerseId, &mut Window, &mut App)>;

/// A paragraph of prose or a single line of poetry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub text: String,
    /// 0 for prose, otherwise the depth of a line of poetry.
    pub level: u8,
    /// Space before the first line of a paragraph written from the right. Other
    /// paragraphs are set in with spaces.
    lead: f32,
    verses: Vec<(Range<usize>, VerseId)>,
    styles: Vec<(Range<usize>, HighlightStyle)>,
}

impl Block {
    fn push(&mut self, text: &str, verse: VerseId, style: HighlightStyle) {
        if text.is_empty() {
            return;
        }
        let range = self.text.len()..self.text.len() + text.len();
        self.text.push_str(text);
        match self.verses.last_mut() {
            Some((last, v)) if *v == verse && last.end == range.start => last.end = range.end,
            _ => self.verses.push((range.clone(), verse)),
        }
        if style == HighlightStyle::default() {
            return;
        }
        match self.styles.last_mut() {
            Some((last, s)) if *s == style && last.end == range.start => last.end = range.end,
            _ => self.styles.push((range, style)),
        }
    }

    /// Splits at a byte offset, dropping the space between the halves.
    fn split_at(self, at: usize) -> (Block, Block) {
        let head_len = self.text[..at].trim_end().len();
        let tail_start = at + (self.text[at..].len() - self.text[at..].trim_start().len());
        fn cut<T: Clone>(ranges: &[(Range<usize>, T)], from: usize, to: usize) -> Vec<(Range<usize>, T)> {
            ranges
                .iter()
                .filter_map(|(r, t)| {
                    let (start, end) = (r.start.max(from), r.end.min(to));
                    (start < end).then(|| (start - from..end - from, t.clone()))
                })
                .collect()
        }
        let part = |from: usize, to: usize| Block {
            text: self.text[from..to].to_string(),
            level: self.level,
            lead: if from == 0 { self.lead } else { 0.0 },
            verses: cut(&self.verses, from, to),
            styles: cut(&self.styles, from, to),
        };
        (part(0, head_len), part(tail_start, self.text.len()))
    }

    /// Cuts the text into lines beginning at `starts`.
    fn cut(self, starts: &[usize]) -> Vec<Block> {
        let mut lines = Vec::new();
        let mut rest = self;
        for at in starts.iter().rev() {
            let (head, tail) = rest.split_at(*at);
            lines.push(tail);
            rest = head;
        }
        lines.push(rest);
        lines.reverse();
        lines
    }

    fn holds(&self, verse: VerseId) -> bool {
        self.verses.iter().any(|(_, v)| *v == verse)
    }

    /// A line written from the right, as pieces of one verse and style each.
    /// GPUI colours text in the order it stands from the left, which would
    /// mark the wrong words here.
    fn pieces(&self) -> Vec<Piece<'_>> {
        let mut cuts: Vec<usize> = (self.verses.iter().map(|v| &v.0))
            .chain(self.styles.iter().map(|s| &s.0))
            .flat_map(|range| [range.start, range.end])
            .chain([0, self.text.len()])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        fn at<T: Copy>(ranges: &[(Range<usize>, T)], byte: usize) -> Option<T> {
            ranges.iter().find(|(range, _)| range.contains(&byte)).map(|(_, value)| *value)
        }
        cuts.windows(2)
            .map(|cut| Piece {
                text: &self.text[cut[0]..cut[1]],
                verse: at(&self.verses, cut[0]),
                style: at(&self.styles, cut[0]).unwrap_or_default(),
            })
            .collect()
    }

    fn element(self, id: ElementId, on_verse: Option<&OnVerse>) -> AnyElement {
        let text = StyledText::new(self.text).with_highlights(self.styles);
        let Some(on_verse) = on_verse.cloned() else {
            return text.into_any_element();
        };
        // GPUI's InteractiveText misses taps: it needs a redraw between press
        // and release, and a finger delivers both at once.
        let layout = text.layout().clone();
        let verses = self.verses;
        div()
            .id(id)
            .cursor_pointer()
            .on_click(move |event: &ClickEvent, window, cx| {
                let Ok(at) = layout.index_for_position(event.position()) else {
                    return;
                };
                if let Some((_, verse)) = verses.iter().find(|(range, _)| range.contains(&at)) {
                    cx.stop_propagation();
                    on_verse(*verse, window, cx);
                }
            })
            .child(text)
            .into_any_element()
    }
}

struct Piece<'a> {
    text: &'a str,
    verse: Option<VerseId>,
    style: HighlightStyle,
}

/// Sets verses as running text. Prose verses join into one block; every line
/// of poetry gets its own.
pub fn blocks<'a>(verses: impl IntoIterator<Item = (&'a Verse, VerseInk)>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for (verse, ink) in verses {
        let id = (ink.chapter, verse.number);
        let base = HighlightStyle {
            background_color: ink.background,
            underline: ink.underline.or(ink.memorized).map(|color| gpui::UnderlineStyle {
                color: Some(color),
                thickness: px(if ink.underline.is_some() && ink.memorized.is_some() { 2.0 } else { 1.0 }),
                wavy: false,
            }),
            ..Default::default()
        };

        let mut starts: Vec<(usize, u8)> = verse.lines.clone();
        if starts.first().is_none_or(|(at, _)| *at > 0) {
            starts.insert(0, (0, 0));
        }
        if ink.psalm && !verse.lines.is_empty() {
            starts[0].1 = starts[0].1.max(1);
        }
        for (i, (start, level)) in starts.iter().enumerate() {
            let end = starts.get(i + 1).map_or(verse.text.len(), |next| next.0);
            let joins = i == 0 && *level == 0 && out.last().is_some_and(|b| b.level == 0);
            if joins {
                // The space takes the colour of the verse before it.
                let block = out.last_mut().expect("joins only with a block before it");
                let (number, style) = (
                    block.verses.last().map_or(id, |v| v.1),
                    block
                        .styles
                        .last()
                        .filter(|s| s.0.end == block.text.len())
                        .map(|s| HighlightStyle { color: None, ..s.1 })
                        .unwrap_or_default(),
                );
                block.push(" ", number, style);
            } else {
                out.push(Block {
                    level: *level,
                    ..Block::default()
                });
            }
            let block = out.last_mut().expect("just pushed");
            if i == 0
                && let Some(color) = ink.numeral
            {
                let numeral = format!("{}\u{a0}", superscript(verse.number));
                block.push(&numeral, id, HighlightStyle { color: Some(color), ..base });
            }
            let line_end = start + verse.text[*start..end].trim_end().len();
            for (range, red) in red_runs(verse, *start..line_end) {
                let style = HighlightStyle {
                    color: ink.red.filter(|_| red),
                    ..base
                };
                block.push(&verse.text[range], id, style);
            }
        }
    }
    out.retain(|b| !b.text.trim().is_empty());
    out
}

/// Cuts `within` where the words of Jesus begin and end.
pub(crate) fn red_runs(verse: &Verse, within: Range<usize>) -> Vec<(Range<usize>, bool)> {
    let mut out = Vec::new();
    let mut at = within.start;
    for (start, end) in &verse.red {
        let (start, end) = ((*start).max(at), (*end).min(within.end));
        if start >= end {
            continue;
        }
        if at < start {
            out.push((at..start, false));
        }
        out.push((start..end, true));
        at = end;
    }
    if at < within.end {
        out.push((at..within.end, false));
    }
    out
}

pub fn superscript(n: u16) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    n.to_string()
        .bytes()
        .map(|b| DIGITS[usize::from(b - b'0')])
        .collect()
}

/// Divides a chapter into paragraphs of comfortable length, as index ranges.
/// The translation's own paragraphs are kept; ones too long to read easily,
/// and chapters printed without any, are divided at the ends of sentences.
pub fn paragraphs(verses: &[Verse]) -> Vec<Range<usize>> {
    const TOO_LONG: usize = 9;
    const SHORTEST: usize = 4;
    const LONGEST: usize = 7;

    let mut starts: Vec<usize> = (0..verses.len())
        .filter(|&i| i == 0 || verses[i].paragraph)
        .collect();
    starts.push(verses.len());

    let mut out = Vec::new();
    for pair in starts.windows(2) {
        let (mut start, end) = (pair[0], pair[1]);
        while end - start > TOO_LONG {
            let cut = (start + SHORTEST..=start + LONGEST)
                .find(|&i| ends_sentence(&verses[i - 1].text))
                .unwrap_or(start + LONGEST);
            out.push(start..cut);
            start = cut;
        }
        if start < end {
            out.push(start..end);
        }
    }
    out
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '”', '’', '»', '“', ')', '\''])
        .ends_with(['.', '!', '?', '。', '؟', '।'])
}

fn plain_run(len: usize, ty: Type) -> TextRun {
    TextRun {
        len,
        font: gpui::font(ty.font),
        color: ty.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn text_width(text: &str, ty: Type, window: &Window) -> f32 {
    let text = SharedString::from(text.to_string());
    let run = plain_run(text.len(), ty);
    f32::from(window.text_system().shape_line(text, px(ty.size), &[run], None).width)
}

/// Byte offsets at which the lines after the first one start.
fn line_starts(text: &str, width: f32, ty: Type, window: &Window) -> Vec<usize> {
    if is_rtl(text) {
        return RtlWords::measure(text, ty, window).line_starts(width, 0.0);
    }
    let run = plain_run(text.len(), ty);
    let shaped = window
        .text_system()
        .shape_text(SharedString::from(text.to_string()), px(ty.size), &[run], Some(px(width)), None)
        .unwrap_or_default();
    let Some(layout) = shaped.first() else {
        return Vec::new();
    };
    layout
        .wrap_boundaries()
        .iter()
        .filter_map(|at| Some(layout.runs().get(at.run_ix)?.glyphs.get(at.glyph_ix)?.index))
        .collect()
}

/// Like [`line_starts`], for a centred line of poetry: what does not fit is
/// divided into lines of about the same length, not a full one and a scrap.
fn balanced_starts(text: &str, width: f32, ty: Type, window: &Window) -> Vec<usize> {
    const STEPS: u8 = 10;
    let starts = line_starts(text, width, ty, window);
    if starts.is_empty() {
        return starts;
    }
    let narrowest = text_width(text, ty, window) / (starts.len() + 1) as f32;
    (0..STEPS)
        .map(|step| narrowest + (width - narrowest) * f32::from(step) / f32::from(STEPS))
        .map(|narrow| line_starts(text, narrow, ty, window))
        .find(|narrow| narrow.len() == starts.len())
        .unwrap_or(starts)
}

/// Renders blocks as a column `width` wide.
pub struct Column {
    /// Must be unique on the page.
    pub id: SharedString,
    pub width: f32,
    pub ty: Type,
    pub theme: Theme,
    pub on_verse: Option<OnVerse>,
    /// Starts with an illuminated initial.
    pub initial: bool,
    /// Indents the first line of prose, as in a book.
    pub indent: bool,
}

impl Column {
    pub fn render(self, blocks: Vec<Block>, window: &Window) -> AnyElement {
        self.render_with(blocks, Vec::new(), window)
    }

    /// Also shows each of `inserts` below the line its verse ends on. The
    /// lines themselves stay as they are.
    pub fn render_with(
        self,
        mut blocks: Vec<Block>,
        inserts: Vec<(VerseId, AnyElement)>,
        window: &Window,
    ) -> AnyElement {
        let column = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .font_family(self.ty.font)
            .text_size(px(self.ty.size))
            .line_height(px(self.ty.line_height))
            .text_color(self.ty.color);

        let cap = (self.initial && self.width >= MIN_WIDTH_FOR_CAP)
            .then(|| take_initial(&mut blocks))
            .flatten();
        let Some(letter) = cap else {
            if self.indent
                && let Some(first) = blocks.first_mut()
                && first.level == 0
            {
                indent_first_line(first, self.ty);
            }
            return column
                .children(self.rows(blocks, inserts, window))
                .into_any_element();
        };

        let cap_size = self.ty.line_height * CAP_LINES as f32 - 6.0;
        let beside_width = self.width - cap_size - CAP_GAP;
        let (mut beside, mut below) = (Vec::new(), Vec::new());
        let mut used = 0;
        for block in blocks {
            if used >= CAP_LINES {
                below.push(block);
            } else if block.level > 0 {
                let starts = balanced_starts(&block.text, beside_width, self.ty, window);
                for line in block.cut(&starts) {
                    if used < CAP_LINES { beside.push(line) } else { below.push(line) }
                    used += 1;
                }
            } else {
                let starts = line_starts(&block.text, beside_width, self.ty, window);
                let room = CAP_LINES - used;
                used += starts.len() + 1;
                match starts.get(room - 1) {
                    Some(at) => {
                        let (head, tail) = block.split_at(*at);
                        beside.push(head);
                        below.push(tail);
                    }
                    None => beside.push(block),
                }
            }
        }

        // The initial stays close to lines of poetry, and both are centred.
        let poetry = beside.iter().all(|b| b.level > 0);
        let text_width = if poetry {
            beside
                .iter()
                .map(|line| text_width(&line.text, self.ty, window).ceil() + 1.0)
                .fold(0.0, f32::max)
                .min(beside_width)
        } else {
            beside_width
        };
        let (here, later): (Vec<_>, Vec<_>) = inserts
            .into_iter()
            .partition(|(verse, _)| !below.iter().any(|b| b.holds(*verse)));
        let count = beside.len();
        column
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .min_h(px(self.ty.line_height * CAP_LINES as f32))
                    .flex()
                    .items_start()
                    .when(poetry, |d| d.justify_center())
                    .gap(px(CAP_GAP))
                    .child(illuminated_initial(letter, cap_size, self.ty.font, self.theme))
                    .child(
                        div().w(px(text_width)).flex_shrink_0().flex().flex_col().children(
                            beside.into_iter().enumerate().map(|(i, block)| self.row(block, i, window)),
                        ),
                    ),
            )
            .children(here.into_iter().map(|(_, insert)| insert))
            .children(self.rows_from(count, below, later, window))
            .into_any_element()
    }

    fn rows(&self, blocks: Vec<Block>, inserts: Vec<(VerseId, AnyElement)>, window: &Window) -> Vec<AnyElement> {
        self.rows_from(0, blocks, inserts, window)
    }

    fn rows_from(
        &self,
        first: usize,
        blocks: Vec<Block>,
        inserts: Vec<(VerseId, AnyElement)>,
        window: &Window,
    ) -> Vec<AnyElement> {
        let verses: Vec<VerseId> = inserts.iter().map(|(verse, _)| *verse).collect();
        let blocks = self.divide(blocks, &verses, window);
        let mut after: Vec<(usize, AnyElement)> = inserts
            .into_iter()
            .filter_map(|(verse, insert)| {
                Some((blocks.iter().rposition(|b| b.holds(verse))?, insert))
            })
            .collect();
        let mut out = Vec::new();
        for (i, block) in blocks.into_iter().enumerate() {
            out.push(self.row(block, first + i, window));
            out.extend(after.extract_if(.., |(at, _)| *at == i).map(|(_, insert)| insert));
        }
        out
    }

    /// Divides blocks into pieces that can be drawn as they are: single lines
    /// of poetry and of scripts written from the right, and prose for GPUI to
    /// wrap, cut only below the lines on which `verses` end.
    fn divide(&self, blocks: Vec<Block>, verses: &[VerseId], window: &Window) -> Vec<Block> {
        let (width, ty) = (self.width, self.ty);
        let mut out = Vec::new();
        for block in blocks {
            let starts = if block.level > 0 {
                balanced_starts(&block.text, width, ty, window)
            } else if is_rtl(&block.text) {
                RtlWords::measure(&block.text, ty, window).line_starts(width, block.lead)
            } else {
                let ends: Vec<usize> = (block.verses.iter())
                    .filter(|(_, verse)| verses.contains(verse))
                    .map(|(range, _)| range.end)
                    .collect();
                if ends.is_empty() {
                    Vec::new()
                } else {
                    let mut cuts: Vec<usize> = line_starts(&block.text, width, ty, window);
                    let below = |end: &usize| cuts.iter().copied().find(|at| at >= end);
                    cuts = ends.iter().filter_map(below).collect();
                    cuts.dedup();
                    cuts
                }
            };
            out.extend(block.cut(&starts));
        }
        out
    }

    fn row(&self, block: Block, index: usize, window: &Window) -> AnyElement {
        let id = ElementId::from(SharedString::from(format!("{}-{index}", self.id)));
        let row = div().w_full().min_w_0();
        let poetry = block.level > 0;
        if is_rtl(&block.text) {
            return row
                .id(id)
                .flex()
                .flex_row_reverse()
                .whitespace_nowrap()
                .pr(px(block.lead))
                .when(poetry, |d| d.justify_center())
                .children(self.rtl_pieces(&block, window))
                .into_any_element();
        }
        row.when(poetry, |d| d.flex().justify_center().whitespace_nowrap())
            .child(block.element(id, self.on_verse.as_ref()))
            .into_any_element()
    }

    fn rtl_pieces(&self, block: &Block, window: &Window) -> Vec<AnyElement> {
        let space = text_width(" ", self.ty, window);
        let spaces = |text: &str| px(text.chars().count() as f32 * space);
        (block.pieces().into_iter().enumerate())
            .map(|(i, Piece { text, verse, style })| {
                // Spaces at the edges could end up on the wrong side.
                let word = text.trim();
                let (before, after) = match text.split_once(word) {
                    Some(around) if !word.is_empty() => around,
                    _ => (text, ""),
                };
                let whole = 0..word.len();
                let text_style = HighlightStyle { background_color: None, ..style };
                let shown = StyledText::new(word.to_string()).with_highlights([(whole, text_style)]);
                let on_verse = self.on_verse.clone().zip(verse);
                div()
                    .id(i)
                    .flex_shrink_0()
                    .pr(spaces(before))
                    .pl(spaces(after))
                    .when_some(style.background_color, |d, color| d.bg(color))
                    .when_some(on_verse, |d, (on_verse, verse)| {
                        d.cursor_pointer().on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_verse(verse, window, cx);
                        })
                    })
                    .child(shown)
                    .into_any_element()
            })
            .collect()
    }
}

/// Whether text runs from right to left, judged by its first letter.
pub fn is_rtl(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(|c| {
        matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    })
}

/// The words of a text written from the right, with their widths. GPUI wraps
/// by position from the left, which would put the end of a sentence on the
/// first line, so such text is divided into lines here.
struct RtlWords {
    /// Where each word ends, with the space after it, and its width without.
    words: Vec<(usize, f32)>,
    space: f32,
}

impl RtlWords {
    fn measure(text: &str, ty: Type, window: &Window) -> Self {
        let mut end = 0;
        let words = text
            .split_inclusive(' ')
            .map(|word| {
                end += word.len();
                (end, text_width(word.trim_end_matches(' '), ty, window))
            })
            .collect();
        Self { words, space: text_width(" ", ty, window) }
    }

    /// Where the lines after the first one start, in reading order. The first
    /// one begins `lead` further in.
    fn line_starts(&self, width: f32, lead: f32) -> Vec<usize> {
        let mut starts = Vec::new();
        let (mut used, mut from) = (lead, 0);
        for (i, (_, wide)) in self.words.iter().enumerate() {
            if i > from && used + wide > width {
                starts.push(self.words[i - 1].0);
                (used, from) = (0.0, i);
            }
            used += wide + self.space;
        }
        starts
    }
}

/// Divides text from the right into lines, in reading order. Other text comes
/// back whole, for GPUI to wrap.
pub fn rtl_wrapped(text: &str, width: f32, ty: Type, window: &Window) -> Vec<String> {
    let starts = if is_rtl(text) { line_starts(text, width, ty, window) } else { Vec::new() };
    let mut lines = Vec::new();
    let mut from = 0;
    for at in starts {
        lines.push(text[from..at].trim_end().to_string());
        from = at;
    }
    lines.push(text[from..].to_string());
    lines
}

fn indent_first_line(block: &mut Block, ty: Type) {
    if is_rtl(&block.text) {
        block.lead = INDENT * ty.size;
        return;
    }
    block.text.insert_str(0, INDENT_SPACES);
    let by = INDENT_SPACES.len();
    for range in block.verses.iter_mut().map(|v| &mut v.0).chain(block.styles.iter_mut().map(|s| &mut s.0)) {
        *range = range.start + by..range.end + by;
    }
}

/// Removes the first letter for use as an initial, and sets the words after
/// it in capitals. Leaves scripts without capitals alone.
fn take_initial(blocks: &mut [Block]) -> Option<String> {
    const LEAD_WORDS: usize = 3;
    let block = blocks.first_mut()?;
    let opening = block
        .text
        .find(|c: char| !matches!(c, '"' | '“' | '„' | '«' | '‘' | '‹' | '(') && !c.is_whitespace())?;
    let first = block.text[opening..].chars().next()?;
    if !(first.is_uppercase() || first.is_lowercase()) {
        return None;
    }
    let from = opening + first.len_utf8();
    let to = block.text[from..]
        .match_indices(char::is_whitespace)
        .nth(LEAD_WORDS - 1)
        .map_or(block.text.len(), |(i, _)| from + i);
    let lead = block.text[from..to].to_uppercase();
    let new_len = lead.len();
    block.text.replace_range(..to, &lead);

    let moved = |at: usize| {
        if at >= to { at - to + new_len } else { at.saturating_sub(from).min(new_len) }
    };
    // Offsets inside the capitals may fall within a letter that grew.
    let settle = |text: &str, mut at: usize| {
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let text = block.text.clone();
    for (range, _) in &mut block.verses {
        *range = settle(&text, moved(range.start))..settle(&text, moved(range.end));
    }
    for (range, _) in &mut block.styles {
        *range = settle(&text, moved(range.start))..settle(&text, moved(range.end));
    }
    block.verses.retain(|(r, _)| !r.is_empty());
    block.styles.retain(|(r, _)| !r.is_empty());
    Some(first.to_uppercase().to_string())
}

/// Two layers of botanical line work, gold vines and rubric blossoms, around
/// a serif letter. The motif follows the letter.
pub fn illuminated_initial(letter: String, size: f32, font: &'static str, theme: Theme) -> impl IntoElement {
    let (gold, rubric) = drop_cap_ornaments(&letter);
    let layer = |art: &'static [u8], color: Hsla| {
        svg().data(art).absolute().top_0().left_0().size(px(size)).text_color(color)
    };
    let letter_size: Pixels = px((size * 0.56).round());
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .mt(px(3.0))
        .flex()
        .items_center()
        .justify_center()
        .child(layer(gold, theme.accent))
        .child(layer(rubric, theme.rubric))
        .child(
            div()
                .font_family(font)
                .text_size(letter_size)
                .line_height(letter_size)
                .font_weight(FontWeight::BOLD)
                .text_color(theme.rubric)
                .child(letter),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verse(number: u16, text: &str) -> Verse {
        Verse {
            number,
            text: text.into(),
            ..Verse::default()
        }
    }

    fn plain(verses: &[Verse]) -> Vec<Block> {
        blocks(verses.iter().map(|v| (v, VerseInk::default())))
    }

    #[test]
    fn prose_runs_on_and_poetry_keeps_its_lines() {
        let mut poem = verse(3, "He makes me lie down. He leads me.");
        poem.lines = vec![(0, 1), (22, 2)];
        let set = plain(&[verse(1, "One."), verse(2, "Two."), poem, verse(4, "Four.")]);
        let lines: Vec<_> = set.iter().map(|b| (b.text.as_str(), b.level)).collect();
        assert_eq!(
            lines,
            [("One. Two.", 0), ("He makes me lie down.", 1), ("He leads me.", 2), ("Four.", 0)]
        );
        assert_eq!(set[0].verses, [(0..5, (0, 1)), (5..9, (0, 2))]);
    }

    #[test]
    fn numerals_and_red_letters_are_coloured() {
        let red = gpui::red();
        let mut v = verse(12, "He said, Come.");
        v.red = vec![(9, 14)];
        let ink = VerseInk { red: Some(red), numeral: Some(gpui::blue()), ..Default::default() };
        let block = &blocks([(&v, ink)])[0];
        assert_eq!(block.text, "¹²\u{a0}He said, Come.");
        let (range, style) = block.styles.last().unwrap();
        assert_eq!((&block.text[range.clone()], style.color), ("Come.", Some(red)));
    }

    #[test]
    fn splitting_keeps_verses_with_their_text() {
        let block = plain(&[verse(1, "Alpha beta."), verse(2, "Gamma delta.")]).remove(0);
        let (head, tail) = block.split_at(18);
        assert_eq!((head.text.as_str(), tail.text.as_str()), ("Alpha beta. Gamma", "delta."));
        assert_eq!(head.verses, [(0..12, (0, 1)), (12..17, (0, 2))]);
        assert_eq!(tail.verses, [(0..6, (0, 2))]);
    }

    #[test]
    fn cutting_drops_the_spaces_between_lines() {
        let block = plain(&[verse(1, "Alpha beta."), verse(2, "Gamma delta.")]).remove(0);
        let lines = block.clone().cut(&[6, 18]);
        let text: Vec<_> = lines.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(text, ["Alpha", "beta. Gamma", "delta."]);
        assert!(lines[1].holds((0, 1)) && lines[1].holds((0, 2)) && !lines[2].holds((0, 1)));
        assert_eq!(block.clone().cut(&[]), [block]);
    }

    #[test]
    fn a_verse_being_learned_is_underlined() {
        let mut poem = verse(3, "He makes me lie down. He leads me.");
        poem.lines = vec![(0, 1), (22, 1)];
        let ink = VerseInk { chapter: 23, memorized: Some(gpui::blue()), ..Default::default() };
        let set = blocks([(&poem, ink)]);
        assert_eq!(set[0].text, "He makes me lie down.");
        assert_eq!(set[1].text, "He leads me.");
        let line = |ink: VerseInk| {
            let line = blocks([(&poem, ink)])[1].styles[0].1.underline.unwrap();
            (line.color.unwrap(), line.thickness)
        };
        assert_eq!(line(ink), (gpui::blue(), px(1.0)));
        assert_eq!(line(VerseInk { underline: Some(gpui::red()), ..ink }), (gpui::red(), px(2.0)));
    }

    #[test]
    fn indents_move_the_verses_along() {
        let ty = Type { font: "", size: 20.0, line_height: 30.0, color: gpui::black() };
        let mut block = plain(&[verse(1, "One."), verse(2, "Two.")]).remove(0);
        indent_first_line(&mut block, ty);
        assert_eq!(&block.text[block.verses[1].0.clone()], "Two.");
        let mut hebrew = plain(&[verse(1, "בראשית ברא")]).remove(0);
        indent_first_line(&mut hebrew, ty);
        assert_eq!((hebrew.text.as_str(), hebrew.lead), ("בראשית ברא", 30.0));
        let (head, tail) = hebrew.split_at("בראשית ".len());
        assert_eq!((head.lead, tail.lead), (30.0, 0.0));
    }

    #[test]
    fn lines_from_the_right_break_in_reading_order() {
        let words = RtlWords { words: vec![(3, 30.0), (6, 30.0), (9, 30.0), (12, 90.0)], space: 5.0 };
        assert_eq!(words.line_starts(70.0, 0.0), [6, 9]);
        assert_eq!(words.line_starts(70.0, 20.0), [3, 9]);
        assert!(words.line_starts(500.0, 0.0).is_empty());
    }

    #[test]
    fn a_line_from_the_right_falls_into_pieces_of_one_verse_and_style() {
        let ink = VerseInk { numeral: Some(gpui::blue()), ..Default::default() };
        let set = blocks([(&verse(1, "אחד שנים"), ink), (&verse(2, "שלשה"), ink)]);
        let pieces: Vec<_> = set[0].pieces().iter().map(|p| (p.text, p.verse, p.style.color)).collect();
        assert_eq!(
            pieces,
            [
                ("¹\u{a0}", Some((0, 1)), ink.numeral),
                ("אחד שנים ", Some((0, 1)), None),
                ("²\u{a0}", Some((0, 2)), ink.numeral),
                ("שלשה", Some((0, 2)), None),
            ]
        );
    }

    #[test]
    fn the_title_of_a_psalm_belongs_to_the_poem() {
        let mut v = verse(1, "A Psalm of David. The LORD is my shepherd;");
        v.lines = vec![(18, 1)];
        let levels = |psalm| {
            let set = blocks([(&v, VerseInk { psalm, ..Default::default() })]);
            set.iter().map(|b| b.level).collect::<Vec<_>>()
        };
        assert_eq!((levels(true), levels(false)), (vec![1, 1], vec![0, 1]));
    }

    #[test]
    fn initial_is_taken_out_of_the_text() {
        let mut set = plain(&[verse(1, "“In the beginning God created"), verse(2, "And")]);
        assert_eq!(take_initial(&mut set).as_deref(), Some("I"));
        assert_eq!(set[0].text, "N THE BEGINNING God created And");
        assert_eq!(set[0].verses, [(0..28, (0, 1)), (28..31, (0, 2))]);

        // Capitals can be longer than the letters they replace.
        let mut set = plain(&[verse(1, "Daß weiß ich"), verse(2, "Und")]);
        assert_eq!(take_initial(&mut set).as_deref(), Some("D"));
        assert_eq!(set[0].text, "ASS WEISS ICH Und");
        assert_eq!(&set[0].text[set[0].verses[1].0.clone()], "Und");

        assert_eq!(take_initial(&mut plain(&[verse(1, "בראשית ברא")])), None);
        assert_eq!(take_initial(&mut []), None);
    }

    #[test]
    fn direction_follows_the_first_letter() {
        assert!(is_rtl("¹\u{a0}בְּרֵאשִׁית"));
        assert!(is_rtl("«فِي ٱلْبَدْءِ"));
        assert!(!is_rtl("¹\u{a0}In principio"));
        assert!(!is_rtl("起初"));
    }

    #[test]
    fn long_passages_break_at_sentences() {
        let mut verses: Vec<Verse> = (1..=20).map(|n| verse(n, "and so,")).collect();
        verses[4].text = "It was so.".into();
        assert_eq!(paragraphs(&verses), [0..5, 5..12, 12..20]);
        verses[2].paragraph = true;
        assert_eq!(paragraphs(&verses)[0], 0..2);
        assert!(paragraphs(&[]).is_empty());
    }
}
