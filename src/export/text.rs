//! Shapes text and divides it into lines, in any script and direction. All
//! measures are in ems, so that a text is measured once for every size.

use super::fonts::Fonts;
use super::{Ink, Voice};
use crate::ui::flow::is_rtl;
use harfrust::{Direction, FontRef, ShapeOptions, UnicodeBuffer};
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

/// One glyph of a line, in ems from the start of its baseline; `y` goes up.
#[derive(Debug, Clone)]
pub struct Glyph {
    pub face: usize,
    pub id: u16,
    pub x: f32,
    pub y: f32,
    pub ink: Ink,
    /// The letters it stands for, in the text of its line. Glyphs of one letter,
    /// such as a consonant and its points, share a range and follow each other.
    pub text: Range<usize>,
}

/// A line as it stands on the page, from left to right.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub text: String,
    pub width: f32,
    pub glyphs: Vec<Glyph>,
}

/// A stretch of text that is not divided, unless it is too wide for any line.
#[derive(Debug, Clone)]
struct Word {
    range: Range<usize>,
    /// Without the space after it, and with it.
    width: f32,
    advance: f32,
}

/// A paragraph, or a line of poetry, ready to be divided.
pub struct Para {
    pub text: String,
    pub rtl: bool,
    inks: Vec<(Range<usize>, Ink)>,
    faces: Vec<(Range<usize>, usize)>,
    words: Vec<Word>,
}

impl Para {
    pub fn new(runs: &[(String, Ink)], voice: Voice, fonts: &Fonts) -> Self {
        let mut text = String::new();
        let mut inks: Vec<(Range<usize>, Ink)> = Vec::new();
        for (run, ink) in runs {
            let from = text.len();
            for c in run.chars() {
                let c = match c {
                    // A break inside a run would have no place on a line.
                    '\n' | '\t' => ' ',
                    // The typewriter's apostrophe is no letter of a book face.
                    '\'' if text.ends_with(char::is_alphanumeric) || text.ends_with(['.', ',', '!', '?']) => '’',
                    '\'' => '‘',
                    c => c,
                };
                text.push(c);
            }
            match inks.last_mut() {
                Some((last, i)) if i == ink => last.end = text.len(),
                _ => inks.push((from..text.len(), *ink)),
            }
        }
        inks.retain(|(range, _)| !range.is_empty());
        let mut faces: Vec<(Range<usize>, usize)> = Vec::new();
        for (range, _) in &inks {
            let mut last = None;
            for (at, grapheme) in text[range.clone()].grapheme_indices(true) {
                let face = fonts.face_for(grapheme, voice, last);
                last = Some(face);
                let (from, to) = (range.start + at, range.start + at + grapheme.len());
                match faces.last_mut() {
                    Some((r, f)) if *f == face && r.end == from => r.end = to,
                    _ => faces.push((from..to, face)),
                }
            }
        }
        let rtl = is_rtl(&text);
        let mut para = Self { text, rtl, inks, faces, words: Vec::new() };
        let mut from = 0;
        for to in break_points(&para.text) {
            let word = para.measure(from..to, fonts);
            para.words.push(word);
            from = to;
        }
        para
    }

    fn measure(&self, range: Range<usize>, fonts: &Fonts) -> Word {
        let trimmed = self.text[range.clone()].trim_end_matches(' ').len();
        let width = self.line(range.start..range.start + trimmed, fonts).width;
        let spaces = range.len() - trimmed;
        let space = if spaces > 0 { self.line(range.end - 1..range.end, fonts).width } else { 0.0 };
        Word { range, width, advance: width + space * spaces as f32 }
    }

    /// Divides the text into lines, given how wide each may be. What is too
    /// wide by itself is divided between letters rather than cut off.
    pub fn lines(&self, wide: impl Fn(usize) -> f32, fonts: &Fonts) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        let (mut from, mut used) = (0, 0.0);
        let mut place = |word: &Word, out: &mut Vec<Range<usize>>| {
            if word.range.start > from && used + word.width > wide(out.len()) + 0.001 {
                out.push(from..word.range.start);
                (from, used) = (word.range.start, 0.0);
            }
            used += word.advance;
        };
        for word in &self.words {
            if word.width <= wide(out.len()).min(wide(out.len() + 1)) {
                place(word, &mut out);
                continue;
            }
            for (at, letter) in self.text[word.range.clone()].grapheme_indices(true) {
                let start = word.range.start + at;
                place(&self.measure(start..start + letter.len(), fonts), &mut out);
            }
        }
        if from < self.text.len() {
            out.push(from..self.text.len());
        }
        out
    }

    /// Like [`Para::lines`], for centred text: lines of about the same length,
    /// not full ones and a scrap.
    pub fn balanced(&self, width: f32, fonts: &Fonts) -> Vec<Range<usize>> {
        const STEPS: u8 = 14;
        let full = self.lines(|_| width, fonts);
        if full.len() < 2 {
            return full;
        }
        let total: f32 = self.words.iter().map(|w| w.advance).sum();
        let narrowest = (total / full.len() as f32).min(width);
        (0..STEPS)
            .map(|step| narrowest + (width - narrowest) * f32::from(step) / f32::from(STEPS))
            .map(|narrow| self.lines(|_| narrow, fonts))
            .find(|lines| lines.len() == full.len())
            .unwrap_or(full)
    }

    /// Shapes one line, without the space at its end.
    pub fn line(&self, range: Range<usize>, fonts: &Fonts) -> Line {
        let trimmed = self.text[range.clone()].trim_end_matches(' ').len();
        let range = range.start..range.start + trimmed.max(usize::from(trimmed == 0 && !range.is_empty()));
        let text = &self.text[range.clone()];
        let mut line = Line { text: text.to_string(), ..Line::default() };
        if text.is_empty() {
            return line;
        }
        let level = if self.rtl { Level::rtl() } else { Level::ltr() };
        let bidi = BidiInfo::new(text, Some(level));
        for para in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(para, para.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let mut pieces = self.pieces(range.start + run.start..range.start + run.end);
                if rtl {
                    pieces.reverse();
                }
                for (piece, face, ink) in pieces {
                    self.shape(piece, range.start, face, ink, rtl, fonts, &mut line);
                }
            }
        }
        line
    }

    /// Cuts a stretch where its typeface or its colour changes.
    fn pieces(&self, range: Range<usize>) -> Vec<(Range<usize>, usize, Ink)> {
        let mut out = Vec::new();
        for (faced, face) in &self.faces {
            for (inked, ink) in &self.inks {
                let start = range.start.max(faced.start).max(inked.start);
                let end = range.end.min(faced.end).min(inked.end);
                if start < end {
                    out.push((start..end, *face, *ink));
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn shape(
        &self,
        piece: Range<usize>,
        line_start: usize,
        face: usize,
        ink: Ink,
        rtl: bool,
        fonts: &Fonts,
        line: &mut Line,
    ) {
        let source = &fonts.faces[face];
        let Ok(font) = FontRef::from_index(&source.data, 0) else {
            return;
        };
        let mut buffer = UnicodeBuffer::new();
        // Letters join over a change of colour.
        buffer.set_pre_context(&self.text[line_start..piece.start]);
        buffer.push_str(&self.text[piece.clone()]);
        let after = line_start + line.text.len();
        buffer.set_post_context(self.text.get(piece.end..after).unwrap_or_default());
        buffer.guess_segment_properties();
        buffer.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        let shaped = source.shaper.shaper(&font).build().shape(buffer, ShapeOptions::new());

        let em = 1.0 / source.units;
        let mut clusters: Vec<u32> = shaped.glyph_infos().iter().map(|g| g.cluster).collect();
        clusters.sort_unstable();
        clusters.dedup();
        let offset = piece.start - line_start;
        for (info, at) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let next = clusters.partition_point(|c| *c <= info.cluster);
            let end = clusters.get(next).map_or(piece.len(), |c| *c as usize);
            line.glyphs.push(Glyph {
                face,
                id: info.glyph_id as u16,
                x: line.width + at.x_offset as f32 * em,
                y: at.y_offset as f32 * em,
                ink,
                text: offset + info.cluster as usize..offset + end,
            });
            line.width += at.x_advance as f32 * em;
        }
    }
}

/// Where a text may be divided, each time after the space or the mark that
/// allows it. The end is always one.
fn break_points(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut before: Option<char> = None;
    for (at, grapheme) in text.grapheme_indices(true) {
        let c = grapheme.chars().next().unwrap_or(' ');
        if let Some(before) = before
            && may_divide(before, c)
        {
            out.push(at);
        }
        before = Some(grapheme.chars().find(|c| is_wide(*c) || !is_mark(*c)).unwrap_or(c));
    }
    if !text.is_empty() {
        out.push(text.len());
    }
    out
}

fn is_mark(c: char) -> bool {
    matches!(u32::from(c), 0x0300..=0x036F | 0x0591..=0x05C7 | 0x064B..=0x065F)
}

/// Chinese and Japanese, which may be divided between any two characters.
fn is_wide(c: char) -> bool {
    matches!(u32::from(c), 0x2E80..=0x312F | 0x31F0..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Scripts of South East Asia, which put no space between words. Without a
/// dictionary they are divided between syllables, as GPUI does.
fn is_unspaced(c: char) -> bool {
    matches!(u32::from(c), 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF)
}

fn may_divide(before: char, after: char) -> bool {
    const NOT_FIRST: &str = "、。，．・」』）】〕〉》！？：；ー々”’…)]}!?,.;:»";
    const NOT_LAST: &str = "「『（【〔〈《“‘([{«";
    if after == ' ' || after == '\u{a0}' || before == '\u{a0}' {
        return false;
    }
    match before {
        ' ' | '\u{200b}' | '\u{0f0b}' | '\u{1361}' => return true,
        '-' | '–' | '—' => return after.is_alphabetic(),
        _ => {}
    }
    if NOT_FIRST.contains(after) || NOT_LAST.contains(before) {
        return false;
    }
    if is_wide(before) || is_wide(after) {
        return true;
    }
    // A vowel written before its consonant stays with it.
    let leads = matches!(u32::from(before), 0x0E40..=0x0E44 | 0x0EC0..=0x0EC4);
    is_unspaced(before) && is_unspaced(after) && !leads && after.is_alphabetic()
        && !matches!(u32::from(after), 0x0E30..=0x0E3A | 0x0E45..=0x0E4E | 0x102B..=0x103E)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::fonts::testing::fonts_for;

    fn para(text: &str) -> (Para, Fonts) {
        let fonts = fonts_for(text);
        (Para::new(&[(text.to_string(), Ink::Text)], Voice::Reading, &fonts), fonts)
    }

    fn words(text: &str) -> Vec<&str> {
        let mut from = 0;
        break_points(text)
            .into_iter()
            .map(|to| {
                let word = &text[from..to];
                from = to;
                word
            })
            .collect()
    }

    #[test]
    fn texts_are_divided_where_their_script_allows() {
        assert_eq!(words("In the—very first"), ["In ", "the—", "very ", "first"]);
        // The number of a verse stays with its first word.
        assert_eq!(words("so. ¹²\u{a0}And God"), ["so. ", "¹²\u{a0}And ", "God"]);
        assert_eq!(words("起初，神創造"), ["起", "初，", "神", "創", "造"]);
        assert_eq!(words("בְּרֵאשִׁית בָּרָא"), ["בְּרֵאשִׁית ", "בָּרָא"]);
        assert!(words("").is_empty());
    }

    #[test]
    fn lines_hold_the_whole_text_and_keep_to_the_width() {
        for text in [
            "For God so loved the world, that he gave his only begotten Son.",
            "Denn also hat Gott die Welt geliebet, daß er seinen eingebornen Sohn gab.",
            "בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם וְאֵ֥ת הָאָֽרֶץ׃",
            "Ἐν ἀρχῇ ἦν ὁ λόγος, καὶ ὁ λόγος ἦν πρὸς τὸν θεόν.",
            "فِي ٱلْبَدْءِ خَلَقَ ٱللهُ ٱلسَّمَاوَاتِ وَٱلْأَرْضَ",
            "Donaudampfschifffahrtsgesellschaftskapitän",
        ] {
            let (para, fonts) = para(text);
            let lines = para.lines(|_| 9.0, &fonts);
            assert!(lines.len() > 1, "{text}");
            assert_eq!(lines.iter().map(|l| &para.text[l.clone()]).collect::<String>(), text);
            for line in lines {
                let line = para.line(line, &fonts);
                assert!(line.width <= 9.2, "{} is {} wide", line.text, line.width);
                // Every letter has a glyph, and none is the empty box.
                assert!(line.glyphs.iter().all(|g| g.id != 0), "{}", line.text);
                for (at, _) in line.text.char_indices() {
                    assert!(line.glyphs.iter().any(|g| g.text.contains(&at)), "{}", line.text);
                }
            }
        }
    }

    #[test]
    fn hebrew_stands_from_the_right_with_its_number_first() {
        let (para, fonts) = para("²\u{a0}אבג דה");
        let line = para.line(0..para.text.len(), &fonts);
        let x = |c: char| {
            let at = line.text.find(c).unwrap();
            line.glyphs.iter().find(|g| g.text.start == at).unwrap().x
        };
        assert!(para.rtl);
        assert!(x('²') > x('א') && x('א') > x('ב') && x('ב') > x('ד') && x('ד') > x('ה'));
    }

    #[test]
    fn apostrophes_are_those_of_a_book() {
        assert_eq!(para("The Lord's 'Amen.'").0.text, "The Lord’s ‘Amen.’");
    }

    #[test]
    fn centred_lines_are_about_as_long_as_each_other() {
        let (para, fonts) = para("The LORD is my shepherd; I shall not want for anything at all.");
        let width = para.line(0..para.text.len(), &fonts).width * 0.9;
        let wide = |lines: Vec<Range<usize>>| {
            lines.into_iter().map(|l| para.line(l, &fonts).width).collect::<Vec<_>>()
        };
        let (full, balanced) = (wide(para.lines(|_| width, &fonts)), wide(para.balanced(width, &fonts)));
        assert_eq!((full.len(), balanced.len()), (2, 2));
        assert!(balanced[1] > full[1] * 2.0, "{full:?} {balanced:?}");
    }
}
