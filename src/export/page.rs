//! Arranges a piece on pages of a given size.

use super::fonts::Fonts;
use super::text::{Line, Para};
use super::{Block, Ink, Piece, Voice};
use crate::theme::ThemeMode;
use crate::ui::chrome::VESPER_JERUSALEM_CROSS_SVG;
use crate::ui::ornaments::drop_cap_ornaments;
use std::ops::Range;

pub type Rgb = [u8; 3];

/// The colours of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paper {
    pub ground: Rgb,
    text: Rgb,
    red: Rgb,
    gold: Rgb,
    soft: Rgb,
}

impl Paper {
    /// For printing.
    pub const WHITE: Paper = Paper {
        ground: [255, 255, 255],
        text: [0x20, 0x1B, 0x16],
        red: [0x8F, 0x24, 0x24],
        gold: [0x9A, 0x70, 0x34],
        soft: [0x6B, 0x60, 0x52],
    };

    /// Text on a painting is all of one colour, as it is in the app.
    const PAINTED: Paper = Paper {
        ground: [0x2A, 0x21, 0x1B],
        text: [0xFB, 0xF6, 0xEC],
        red: [0xFB, 0xF6, 0xEC],
        gold: [0xFB, 0xF6, 0xEC],
        soft: [0xEE, 0xE7, 0xDB],
    };

    /// The paper the reader has chosen.
    pub fn of(mode: ThemeMode) -> Self {
        let theme = mode.theme();
        let rgb = |color: gpui::Hsla| {
            let c = gpui::Rgba::from(color);
            [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
        };
        Self {
            ground: rgb(theme.bg_app),
            text: rgb(theme.text_primary),
            red: rgb(theme.rubric),
            gold: rgb(theme.accent),
            soft: rgb(theme.text_secondary),
        }
    }

    pub fn color(&self, ink: Ink) -> Rgb {
        match ink {
            Ink::Text => self.text,
            Ink::Red => self.red,
            Ink::Numeral => self.gold,
            Ink::Soft => self.soft,
        }
    }
}

/// The size of pages and of what stands on them, in pixels or points.
pub struct Format {
    width: f32,
    /// A page is made no longer than its text needs, within these.
    heights: (f32, f32),
    side: f32,
    top: f32,
    foot: f32,
    /// Sizes for the text, the largest first. A smaller one is taken only where
    /// it saves pages.
    body: &'static [f32],
    /// The largest and smallest size of a saying, and of one on a painting.
    saying: (f32, f32),
    title: f32,
    small: f32,
}

/// For a phone's screen: at least 4:5 and at most 9:16.
pub const PICTURE: Format = Format {
    width: 1080.0,
    heights: (1350.0, 1920.0),
    side: 100.0,
    top: 108.0,
    foot: 138.0,
    body: &[42.0, 39.0, 36.0],
    saying: (72.0, 42.0),
    title: 66.0,
    small: 29.0,
};

/// As wide as A4 and as high as US Letter, so that it is printed on either
/// without being made smaller.
pub const SHEET: Format = Format {
    width: 595.0,
    heights: (792.0, 792.0),
    side: 86.0,
    top: 70.0,
    foot: 74.0,
    body: &[13.5],
    saying: (27.0, 15.0),
    title: 27.0,
    small: 10.5,
};

const LEADING: f32 = 1.52;
/// How far the first line of a paragraph is set in, in ems.
const INDENT: f32 = 1.5;
/// Lines beside an initial.
const CAP_LINES: usize = 3;
const CAP_GAP: f32 = 0.6;
/// Paragraphs are not divided so that a single line of them is alone.
const TOGETHER: usize = 2;

/// Something drawn at a place. Measures go down from the top left corner.
pub enum Item {
    Text { line: Line, x: f32, baseline: f32, size: f32, paper: Paper },
    /// Line work, scaled to a square.
    Ornament { svg: &'static [u8], x: f32, y: f32, size: f32, color: Rgb },
    /// The divider with its flowers.
    Divider { x: f32, y: f32, width: f32 },
}

pub struct Page {
    pub width: f32,
    pub height: f32,
    pub ground: Rgb,
    /// The backing of the piece fills the page.
    pub backed: bool,
    pub items: Vec<Item>,
}

pub fn divider_height(width: f32) -> f32 {
    width / 10.0
}

/// One line and the room it takes.
struct Row {
    line: Line,
    x: f32,
    size: f32,
    leading: f32,
    space: f32,
    /// Place among the lines of its paragraph, and how many there are.
    nth: usize,
    of: usize,
}

struct Setter<'a> {
    fonts: &'a Fonts,
    format: &'a Format,
    paper: Paper,
    piece: &'a Piece,
}

pub fn arrange(piece: &Piece, fonts: &Fonts, format: &Format, paper: Paper) -> Vec<Page> {
    let paper = if piece.backing.is_some() { Paper::PAINTED } else { paper };
    let setter = Setter { fonts, format, paper, piece };
    if (piece.saying || piece.backing.is_some())
        && let Some(page) = setter.saying()
    {
        return vec![page];
    }
    setter.book()
}

impl Setter<'_> {
    fn width(&self) -> f32 {
        self.format.width - 2.0 * self.format.side
    }

    /// Text of one ink over as many lines as it needs, each in the middle.
    fn centred(&self, runs: &[(String, Ink)], voice: Voice, size: f32, width: f32) -> Vec<Row> {
        let para = Para::new(runs, voice, self.fonts);
        let size = size * self.scale(voice);
        let lines = para.balanced(width / size, self.fonts);
        self.rows(&para, lines, size, |line, _| (self.format.width - line.width * size) / 2.0)
    }

    fn scale(&self, voice: Voice) -> f32 {
        if voice == Voice::Display { 1.0 } else { self.piece.typeface.scale() }
    }

    fn rows(&self, para: &Para, lines: Vec<Range<usize>>, size: f32, x: impl Fn(&Line, usize) -> f32) -> Vec<Row> {
        let of = lines.len();
        lines
            .into_iter()
            .enumerate()
            .map(|(nth, range)| {
                let line = para.line(range, self.fonts);
                let x = x(&line, nth);
                Row { line, x, size, leading: (size / self.scale(Voice::Reading)) * LEADING, space: 0.0, nth, of }
            })
            .collect()
    }

    /// Places lines below each other from `y`, and says where they end.
    fn put(&self, rows: Vec<Row>, mut y: f32, items: &mut Vec<Item>) -> f32 {
        for row in rows {
            y += row.space;
            items.push(Item::Text {
                // The letters stand in the middle of their line, by eye.
                baseline: y + row.leading / 2.0 + row.size * 0.31,
                line: row.line,
                x: row.x,
                size: row.size,
                paper: self.paper,
            });
            y += row.leading;
        }
        y
    }

    /// A few words in the middle of the page, as large as they fit.
    fn saying(&self) -> Option<Page> {
        let format = self.format;
        let backed = self.piece.backing.is_some();
        let (largest, smallest) = format.saying;
        let height = format.heights.0;
        let room = height - format.top * 1.4 - format.foot * 1.4;
        let gap = format.title * 0.55;
        let ornament = if backed { 0.0 } else { self.width() * 0.44 };
        let title = self.centred(&[(self.piece.title.clone(), Ink::Text)], Voice::Display, format.title * 0.72, self.width());
        let source = self.centred(&[(self.piece.source.clone(), Ink::Soft)], Voice::Reading, format.small, self.width());
        let high = |rows: &[Row]| rows.iter().map(|r| r.space + r.leading).sum::<f32>();
        let below = divider_height(ornament) + gap * if backed { 1.0 } else { 2.0 } + high(&title) + high(&source);

        let mut size = largest;
        let rows = loop {
            let rows = self.centred_blocks(size);
            if high(&rows) + below <= room {
                break rows;
            }
            size *= 0.95;
            if size < smallest * if backed { 0.7 } else { 1.0 } {
                return None;
            }
        };
        let mut items = Vec::new();
        let mut y = format.top * 1.4 + (room - high(&rows) - below) / 2.0;
        y = self.put(rows, y, &mut items) + gap;
        if !backed {
            items.push(Item::Divider { x: (format.width - ornament) / 2.0, y, width: ornament });
            y += divider_height(ornament) + gap;
        }
        y = self.put(title, y, &mut items);
        self.put(source, y, &mut items);
        self.sign(height, None, &mut items);
        Some(Page { width: format.width, height, ground: self.paper.ground, backed, items })
    }

    /// Everything in the middle: paragraphs run on, lines of poetry stay.
    fn centred_blocks(&self, size: f32) -> Vec<Row> {
        let mut out = Vec::new();
        // Red marks words of Jesus among others. Alone they need no mark.
        let all_red = self.piece.blocks.iter().flat_map(|b| &b.runs).all(|(_, ink)| *ink != Ink::Text);
        for (i, block) in self.piece.blocks.iter().enumerate() {
            let mut runs = block.runs.clone();
            for (_, ink) in runs.iter_mut().filter(|(_, ink)| all_red && *ink == Ink::Red) {
                *ink = Ink::Text;
            }
            let mut rows = self.centred(&runs, Voice::Reading, size, self.width());
            for row in &mut rows {
                row.leading = size * if size > self.format.title { 1.36 } else { 1.42 };
            }
            if i > 0 && (block.apart || !block.poetry) {
                rows[0].space = size * 0.5;
            }
            out.append(&mut rows);
        }
        out
    }

    /// A title and the text under it, over as many pages as it takes.
    fn book(&self) -> Vec<Page> {
        let format = self.format;
        let (head, head_height) = self.masthead();
        let mut best: Option<(Vec<Vec<Row>>, Vec<Item>, f32)> = None;
        for size in format.body {
            let (rows, cap) = self.body(*size, head_height);
            let pages = self.divide(rows, head_height, format.heights.1);
            if best.as_ref().is_none_or(|(b, _, _)| pages.len() < b.len()) {
                best = Some((pages, cap, *size));
            }
        }
        let (mut pages, cap, size) = best.expect("there is always a size");
        let count = pages.len();
        // Pages all of one height, and no higher than that needs.
        let (least, most) = format.heights;
        let mut height = most;
        while height - 30.0 >= least {
            let rows: Vec<Row> = pages.drain(..).flatten().collect();
            let lower = self.divide(rows, head_height, height - 30.0);
            let fits = lower.len() == count;
            pages = lower;
            if !fits {
                let rows = pages.drain(..).flatten().collect();
                pages = self.divide(rows, head_height, height);
                break;
            }
            height -= 30.0;
        }

        let mut head = Some((head, cap));
        pages
            .into_iter()
            .enumerate()
            .map(|(i, mut rows)| {
                if let Some(first) = rows.first_mut() {
                    first.space = 0.0;
                }
                let mut items = Vec::new();
                let mut y = format.top;
                if let Some((head, mut cap)) = head.take() {
                    // What is shorter than its page stands a little above its middle.
                    let used: f32 = rows.iter().map(|r| r.space + r.leading).sum::<f32>().max(self.cap_height(size, &cap));
                    let free = height - format.foot - format.top - head_height - used;
                    let down = if count == 1 && least < most { (free * 0.42).max(0.0) } else { 0.0 };
                    items.extend(head.into_iter().map(|item| item.lowered(down)));
                    items.extend(cap.drain(..).map(|item| item.lowered(down)));
                    y += head_height + down;
                }
                self.put(rows, y, &mut items);
                self.sign(height, (count > 1).then_some((i + 1, count)), &mut items);
                Page { width: format.width, height, ground: self.paper.ground, backed: false, items }
            })
            .collect()
    }

    fn masthead(&self) -> (Vec<Item>, f32) {
        let format = self.format;
        let mut items = Vec::new();
        let title = self.centred(&[(self.piece.title.clone(), Ink::Text)], Voice::Display, format.title, self.width());
        let mut y = self.put(title, format.top - format.title * 0.3, &mut items) + format.title * 0.12;
        let width = self.width() * 0.5;
        items.push(Item::Divider { x: (format.width - width) / 2.0, y, width });
        y += divider_height(width) + format.title * 0.18;
        for (text, voice, size) in [
            (Some(&self.piece.source), Voice::Reading, format.small),
            (self.piece.subtitle.as_ref(), Voice::Reading, format.body[format.body.len() - 1]),
        ] {
            let Some(text) = text.filter(|t| !t.is_empty()) else { continue };
            let rows = self.centred(&[(text.clone(), Ink::Soft)], voice, size, self.width());
            y = self.put(rows, y, &mut items) + format.small * 0.3;
        }
        (items, y + format.title * 0.5 - format.top)
    }

    /// The text as lines, and the initial they stand beside.
    fn body(&self, size: f32, head: f32) -> (Vec<Row>, Vec<Item>) {
        let format = self.format;
        let measure = self.width();
        let scaled = size * self.piece.typeface.scale();
        let mut blocks = self.piece.blocks.clone();
        let letter = if self.piece.initial { take_initial(&mut blocks) } else { None };
        let cap = size * LEADING * CAP_LINES as f32 - size * 0.3;
        let beside = measure - cap - size * CAP_GAP;

        let mut out: Vec<Row> = Vec::new();
        let mut before_poetry = false;
        for (i, block) in blocks.iter().enumerate() {
            let para = Para::new(&block.runs, Voice::Reading, self.fonts);
            let used = out.len();
            let narrow = |line: usize| letter.is_some() && used + line < CAP_LINES;
            let indent = !block.poetry && !block.apart && i > 0;
            let lead = |line: usize| if indent && line == 0 { INDENT * scaled } else { 0.0 };
            let mut rows = if block.poetry {
                let wide = if narrow(0) { beside } else { measure };
                let lines = para.balanced(wide / scaled, self.fonts);
                // Centred on the page; those beside the initial are moved below.
                self.rows(&para, lines, scaled, |line, _| (format.width - line.width * scaled) / 2.0)
            } else {
                let lines = para.lines(|n| (if narrow(n) { beside } else { measure } - lead(n)) / scaled, self.fonts);
                self.rows(&para, lines, scaled, |line, n| {
                    if para.rtl {
                        format.width - format.side - lead(n) - line.width * scaled
                    } else {
                        format.side + lead(n) + if narrow(n) { measure - beside } else { 0.0 }
                    }
                })
            };
            if let Some(first) = rows.first_mut()
                && i > 0
                && (block.apart || block.poetry != before_poetry)
            {
                first.space = size * LEADING * 0.45;
            }
            before_poetry = block.poetry;
            out.append(&mut rows);
        }

        let Some(letter) = letter else {
            return (out, Vec::new());
        };
        let mut x = format.side;
        let poetry = blocks.first().is_some_and(|b| b.poetry);
        let count = out.len().min(CAP_LINES);
        if poetry {
            // The initial stays close to lines of poetry, and both are centred.
            let widest = out[..count].iter().map(|r| r.line.width * scaled).fold(0.0, f32::max).min(beside);
            x = (format.width - cap - size * CAP_GAP - widest) / 2.0;
            let middle = x + cap + size * CAP_GAP + widest / 2.0;
            for row in &mut out[..count] {
                row.x = middle - row.line.width * scaled / 2.0;
            }
        }
        // A short text still leaves room for all of the initial.
        if let Some(last) = out.last_mut().filter(|_| count < CAP_LINES) {
            last.leading += size * LEADING * (CAP_LINES - count) as f32;
        }
        let top = format.top + head + size * 0.16;
        let (gold, red) = drop_cap_ornaments(&letter);
        let initial = Para::new(&[(letter, Ink::Red)], Voice::Bold, self.fonts);
        let line = initial.line(0..initial.text.len(), self.fonts);
        let big = cap * 0.56 * self.piece.typeface.scale();
        let items = vec![
            Item::Ornament { svg: gold, x, y: top, size: cap, color: self.paper.gold },
            Item::Ornament { svg: red, x, y: top, size: cap, color: self.paper.red },
            Item::Text {
                x: x + (cap - line.width * big) / 2.0,
                baseline: top + cap / 2.0 + big * 0.325,
                line,
                size: big,
                paper: self.paper,
            },
        ];
        (out, items)
    }

    fn cap_height(&self, size: f32, cap: &[Item]) -> f32 {
        if cap.is_empty() { 0.0 } else { size * LEADING * CAP_LINES as f32 }
    }

    /// Divides lines over pages of `height`.
    fn divide(&self, rows: Vec<Row>, head: f32, height: f32) -> Vec<Vec<Row>> {
        let room = height - self.format.top - self.format.foot;
        let mut pages: Vec<Vec<Row>> = vec![Vec::new()];
        let mut left = room - head;
        let mut rest = std::collections::VecDeque::from(rows);
        while let Some(row) = rest.pop_front() {
            let page = pages.last_mut().expect("starts with one");
            let space = if page.is_empty() { 0.0 } else { row.space };
            if space + row.leading <= left || page.is_empty() {
                left -= space + row.leading;
                page.push(row);
                continue;
            }
            // Nobody is left alone: neither the first line of a paragraph at the
            // foot of a page nor the last one at the head of the next.
            let back = if row.nth == 0 {
                0
            } else if row.nth < TOGETHER {
                row.nth
            } else if row.nth + 1 == row.of {
                1 + usize::from(row.nth == TOGETHER)
            } else {
                0
            };
            rest.push_front(row);
            // Never so many that a page would stay empty.
            for _ in 0..if back < page.len() { back } else { 0 } {
                rest.push_front(page.pop().expect("counted"));
            }
            pages.push(Vec::new());
            left = room;
        }
        pages
    }

    /// The foot of a page: where it is from and, of several, which one it is.
    fn sign(&self, height: f32, number: Option<(usize, usize)>, items: &mut Vec<Item>) {
        let format = self.format;
        let size = format.small;
        let baseline = height - format.foot * 0.42;
        let set = |text: &str, ink| {
            let voice = if ink == Ink::Soft { Voice::Display } else { Voice::Reading };
            Para::new(&[(text.to_string(), ink)], voice, self.fonts)
        };
        let whole = |para: &Para| para.line(0..para.text.len(), self.fonts);
        let mut text = |line: Line, x: f32, baseline: f32| {
            items.push(Item::Text { line, x, baseline, size, paper: self.paper });
        };
        let name = whole(&set("Vesper", Ink::Soft));
        let width = name.width * size;
        let mut mark = None;
        if let Some(backing) = &self.piece.backing {
            text(name, (format.width - width) / 2.0, baseline);
            // The painter is always named.
            let para = set(&backing.credit, Ink::Soft);
            let mut y = baseline - size * 1.5;
            for range in para.balanced(self.width() / size, self.fonts).into_iter().rev() {
                let line = para.line(range, self.fonts);
                let x = (format.width - line.width * size) / 2.0;
                text(line, x, y);
                y -= size * 1.35;
            }
        } else {
            let cross = size * 0.86;
            let x = (format.width - width - cross * 1.4) / 2.0;
            text(name, x + cross * 1.4, baseline);
            mark = Some((x, baseline - size * 0.72, cross));
        }
        if let Some((page, count)) = number {
            // The title may be long; it gives way to the middle.
            let para = set(&self.piece.title, Ink::Soft);
            let line = whole(&para);
            if line.width * size < self.width() * 0.38 {
                text(line, format.side, baseline);
            }
            let line = whole(&set(&format!("{page} / {count}"), Ink::Soft));
            let x = format.width - format.side - line.width * size;
            text(line, x, baseline);
        }
        if let Some((x, y, size)) = mark {
            items.push(Item::Ornament { svg: VESPER_JERUSALEM_CROSS_SVG, x, y, size, color: self.paper.red });
        }
    }
}

impl Item {
    fn lowered(mut self, by: f32) -> Self {
        match &mut self {
            Item::Text { baseline: y, .. } | Item::Ornament { y, .. } | Item::Divider { y, .. } => *y += by,
        }
        self
    }
}

/// Takes the first letter out of the text for an initial, and sets the words
/// after it in capitals. A text that opens with a quotation mark, or in a script
/// without capitals, keeps all it has.
fn take_initial(blocks: &mut [Block]) -> Option<String> {
    const LEAD_WORDS: usize = 3;
    let block = blocks.first_mut()?;
    // The initial takes the place of the first number.
    let first = block.runs.iter().position(|(_, ink)| *ink != Ink::Numeral)?;
    let letter = block.runs[first].0.chars().next()?;
    if !(letter.is_uppercase() || letter.is_lowercase()) {
        return None;
    }
    block.runs.drain(..first);
    block.runs[0].0.drain(..letter.len_utf8());
    let mut words = 0;
    for (run, _) in &mut block.runs {
        let mut raised = String::with_capacity(run.len());
        for c in run.chars() {
            words += usize::from(c.is_whitespace());
            if words < LEAD_WORDS { raised.extend(c.to_uppercase()) } else { raised.push(c) }
        }
        *run = raised;
    }
    Some(letter.to_uppercase().to_string())
}

/// All the text on a page, for tests: every line from top to bottom.
#[cfg(test)]
impl Page {
    pub fn lines(&self) -> Vec<&str> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Text { line, .. } => Some(line.text.as_str()),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(runs: &[(&str, Ink)]) -> Block {
        Block { runs: runs.iter().map(|(t, i)| (t.to_string(), *i)).collect(), ..Block::default() }
    }

    #[test]
    fn the_initial_takes_the_place_of_the_first_number() {
        let mut blocks = [block(&[("¹\u{a0}", Ink::Numeral), ("In the beginning God", Ink::Text)])];
        assert_eq!(take_initial(&mut blocks).as_deref(), Some("I"));
        assert_eq!(blocks[0].text(), "N THE BEGINNING God");
    }

    #[test]
    fn nothing_is_lost_where_there_is_no_initial() {
        for text in ["“Let not your heart", "בראשית ברא", "¹"] {
            let mut blocks = [block(&[("¹\u{a0}", Ink::Numeral), (text, Ink::Text)])];
            assert_eq!(take_initial(&mut blocks), None);
            assert_eq!(blocks[0].text(), format!("¹\u{a0}{text}"));
        }
        assert_eq!(take_initial(&mut []), None);
    }
}
