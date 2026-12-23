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

/// Typeface and measure of a run of text.
#[derive(Debug, Clone, Copy)]
pub struct Type {
    pub font: &'static str,
    pub size: f32,
    pub line_height: f32,
    pub color: Hsla,
}

/// How one verse is coloured.
#[derive(Debug, Clone, Copy, Default)]
pub struct VerseInk {
    pub background: Option<Hsla>,
    pub underline: Option<Hsla>,
    /// Colour for the words of Jesus.
    pub red: Option<Hsla>,
    /// Colour of the verse number, if numbers are set in the text.
    pub numeral: Option<Hsla>,
}

/// Called with the number of the verse that was clicked.
pub type OnVerse = Rc<dyn Fn(u16, &mut Window, &mut App)>;

/// A paragraph of prose or a single line of poetry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub text: String,
    /// 0 for prose, otherwise the depth of a line of poetry.
    pub level: u8,
    /// Space before every line, for the rest of a line of poetry that began
    /// beside the initial.
    inset: f32,
    verses: Vec<(Range<usize>, u16)>,
    styles: Vec<(Range<usize>, HighlightStyle)>,
}

impl Block {
    fn push(&mut self, text: &str, verse: u16, style: HighlightStyle) {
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
            inset: self.inset,
            verses: cut(&self.verses, from, to),
            styles: cut(&self.styles, from, to),
        };
        (part(0, head_len), part(tail_start, self.text.len()))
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
                    on_verse(*verse, window, cx);
                }
            })
            .child(text)
            .into_any_element()
    }
}

/// Sets verses as running text. Prose verses join into one block; every line
/// of poetry gets its own.
pub fn blocks<'a>(verses: impl IntoIterator<Item = (&'a Verse, VerseInk)>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for (verse, ink) in verses {
        let base = HighlightStyle {
            background_color: ink.background,
            underline: ink.underline.map(|color| gpui::UnderlineStyle {
                color: Some(color),
                thickness: px(1.0),
                wavy: false,
            }),
            ..Default::default()
        };

        let mut starts: Vec<(usize, u8)> = verse.lines.clone();
        if starts.first().is_none_or(|(at, _)| *at > 0) {
            starts.insert(0, (0, 0));
        }
        for (i, (start, level)) in starts.iter().enumerate() {
            let end = starts.get(i + 1).map_or(verse.text.len(), |next| next.0);
            let joins = i == 0 && *level == 0 && out.last().is_some_and(|b| b.level == 0);
            if joins {
                // The space takes the colour of the verse before it.
                let block = out.last_mut().expect("joins only with a block before it");
                let (number, style) = (
                    block.verses.last().map_or(verse.number, |v| v.1),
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
                block.push(&numeral, verse.number, HighlightStyle { color: Some(color), ..base });
            }
            let line_end = start + verse.text[*start..end].trim_end().len();
            for (range, red) in red_runs(verse, *start..line_end) {
                let style = HighlightStyle {
                    color: ink.red.filter(|_| red),
                    ..base
                };
                block.push(&verse.text[range], verse.number, style);
            }
        }
    }
    out.retain(|b| !b.text.trim().is_empty());
    out
}

/// Cuts `within` where the words of Jesus begin and end.
fn red_runs(verse: &Verse, within: Range<usize>) -> Vec<(Range<usize>, bool)> {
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

/// Byte offset at which visual line `line` starts, if the text is that long.
fn line_start(text: &str, line: usize, width: f32, ty: Type, window: &Window) -> Option<usize> {
    let boundary = line.checked_sub(1)?;
    let run = TextRun {
        len: text.len(),
        font: gpui::font(ty.font),
        color: ty.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_text(SharedString::from(text.to_string()), px(ty.size), &[run], Some(px(width)), None)
        .ok()?;
    let layout = shaped.first()?;
    let at = layout.wrap_boundaries().get(boundary)?;
    Some(layout.runs().get(at.run_ix)?.glyphs.get(at.glyph_ix)?.index)
}

fn line_count(text: &str, width: f32, ty: Type, window: &Window) -> usize {
    (1..=CAP_LINES)
        .take_while(|&line| line_start(text, line, width, ty, window).is_some())
        .count()
        + 1
}

/// Indent of a line of poetry, and of the part that did not fit on it.
fn poetry_indents(level: u8, ty: Type) -> (f32, f32) {
    let first = f32::from(level.saturating_sub(1)) * ty.size * 1.3;
    (first, first + ty.size * 2.2)
}

/// Renders blocks as a column `width` wide.
pub struct Column<'a> {
    /// Must be unique on the page.
    pub id: SharedString,
    pub width: f32,
    pub ty: Type,
    pub theme: Theme,
    pub on_verse: Option<&'a OnVerse>,
    /// Starts with an illuminated initial.
    pub initial: bool,
    /// Indents the first line of prose, as in a book.
    pub indent: bool,
}

impl Column<'_> {
    pub fn render(self, mut blocks: Vec<Block>, window: &Window) -> AnyElement {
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
                indent_first_line(first);
            }
            return column
                .children(self.lines(blocks, self.width, 0, window))
                .into_any_element();
        };

        let cap_size = self.ty.line_height * CAP_LINES as f32 - 6.0;
        let beside_width = self.width - cap_size - CAP_GAP;
        let (mut beside, mut below) = (Vec::new(), Vec::new());
        let mut used = 0;
        for block in blocks {
            if used >= CAP_LINES {
                below.push(block);
                continue;
            }
            let room = CAP_LINES - used;
            if block.level == 0 {
                match line_start(&block.text, room, beside_width, self.ty, window) {
                    Some(at) => {
                        let (head, tail) = block.split_at(at);
                        beside.push(head);
                        below.push(tail);
                        used = CAP_LINES;
                    }
                    None => {
                        used += line_count(&block.text, beside_width, self.ty, window);
                        beside.push(block);
                    }
                }
            } else if let Some(at) =
                line_start(&block.text, room, beside_width, self.ty, window)
            {
                // Hanging this line would leave a hole under the initial, so
                // it runs beside it and only the rest hangs.
                let (_, hang) = poetry_indents(block.level, self.ty);
                let (mut head, mut tail) = block.split_at(at);
                (head.level, tail.level) = (0, 0);
                tail.inset = hang;
                beside.push(head);
                below.push(tail);
                used = CAP_LINES;
            } else {
                let (indent, _) = poetry_indents(block.level, self.ty);
                used += line_count(&block.text, beside_width - indent, self.ty, window);
                beside.push(block);
            }
        }
        let count = beside.len();
        column
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .min_h(px(self.ty.line_height * CAP_LINES as f32))
                    .flex()
                    .items_start()
                    .gap(px(CAP_GAP))
                    .child(illuminated_initial(letter, cap_size, self.ty.font, self.theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .children(self.lines(beside, beside_width, 0, window)),
                    ),
            )
            .children(self.lines(below, self.width, count, window))
            .into_any_element()
    }

    fn lines(&self, blocks: Vec<Block>, width: f32, from: usize, window: &Window) -> Vec<AnyElement> {
        blocks
            .into_iter()
            .enumerate()
            .map(|(i, block)| {
                let id = |part: usize| {
                    ElementId::from(SharedString::from(format!("{}-{}-{part}", self.id, from + i)))
                };
                if is_rtl(&block.text) {
                    return self.rtl_lines(block, width, id, window);
                }
                if block.level == 0 {
                    return div()
                        .w_full()
                        .min_w_0()
                        .pl(px(block.inset))
                        .child(block.element(id(0), self.on_verse))
                        .into_any_element();
                }
                // Poetry: what does not fit hangs further in than any new line.
                let (indent, hang) = poetry_indents(block.level, self.ty);
                let line = |block: Block, indent: f32, part: usize| {
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(px(indent))
                        .child(block.element(id(part), self.on_verse))
                };
                match line_start(&block.text, 1, width - indent, self.ty, window) {
                    Some(at) => {
                        let (head, tail) = block.split_at(at);
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .child(line(head, indent, 0))
                            .child(line(tail, hang, 1))
                            .into_any_element()
                    }
                    None => line(block, indent, 0).into_any_element(),
                }
            })
            .collect()
    }
}

impl Column<'_> {
    /// Hebrew, Arabic and other scripts written from the right. GPUI wraps by
    /// position from the left, which would put the end of a sentence on the
    /// first line, so the lines are divided here.
    fn rtl_lines(
        &self,
        block: Block,
        width: f32,
        id: impl Fn(usize) -> ElementId,
        window: &Window,
    ) -> AnyElement {
        let (first, hang) = match block.level {
            0 => (0.0, 0.0),
            level => poetry_indents(level, self.ty),
        };
        let mut lines = Vec::new();
        let mut rest = Some(block);
        while let Some(block) = rest.take() {
            let indent = if lines.is_empty() { first } else { hang };
            let line = match logical_break(&block.text, width - indent, self.ty, window) {
                Some(at) => {
                    let (head, tail) = block.split_at(at);
                    rest = Some(tail);
                    head
                }
                None => block,
            };
            lines.push(
                div()
                    .w_full()
                    .min_w_0()
                    .pr(px(indent))
                    .flex()
                    .justify_end()
                    .whitespace_nowrap()
                    .child(line.element(id(lines.len()), self.on_verse)),
            );
        }
        div().w_full().min_w_0().flex().flex_col().children(lines).into_any_element()
    }
}

/// Whether text runs from right to left, judged by its first letter.
pub fn is_rtl(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(|c| {
        matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    })
}

/// Where the first line of a text ends, in reading order.
fn logical_break(text: &str, width: f32, ty: Type, window: &Window) -> Option<usize> {
    let measure = |part: &str| {
        let run = TextRun {
            len: part.len(),
            font: gpui::font(ty.font),
            color: ty.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let part = SharedString::from(part.to_string());
        f32::from(window.text_system().shape_line(part, px(ty.size), &[run], None).width)
    };
    let space = measure(" ");
    let mut used = 0.0;
    let mut at = 0;
    for word in text.split_inclusive(' ') {
        let wide = measure(word.trim_end_matches(' '));
        if at > 0 && used + wide > width {
            return Some(at);
        }
        used += wide + space;
        at += word.len();
    }
    None
}

/// Divides text from the right into lines, in reading order. Other text comes
/// back whole, for GPUI to wrap.
pub fn rtl_wrapped(text: &str, width: f32, ty: Type, window: &Window) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text;
    if is_rtl(text) {
        while let Some(at) = logical_break(rest, width, ty, window) {
            lines.push(rest[..at].trim_end().to_string());
            rest = &rest[at..];
        }
    }
    lines.push(rest.to_string());
    lines
}

fn indent_first_line(block: &mut Block) {
    const INDENT: &str = "\u{2003}";
    block.text.insert_str(0, INDENT);
    for (range, _) in &mut block.verses {
        *range = range.start + INDENT.len()..range.end + INDENT.len();
    }
    for (range, _) in &mut block.styles {
        *range = range.start + INDENT.len()..range.end + INDENT.len();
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
        assert_eq!(set[0].verses, [(0..5, 1), (5..9, 2)]);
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
        assert_eq!(head.verses, [(0..12, 1), (12..17, 2)]);
        assert_eq!(tail.verses, [(0..6, 2)]);
    }

    #[test]
    fn initial_is_taken_out_of_the_text() {
        let mut set = plain(&[verse(1, "“In the beginning God created"), verse(2, "And")]);
        assert_eq!(take_initial(&mut set).as_deref(), Some("I"));
        assert_eq!(set[0].text, "N THE BEGINNING God created And");
        assert_eq!(set[0].verses, [(0..28, 1), (28..31, 2)]);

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
