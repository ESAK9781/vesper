//! Passages and prayers as pictures and as PDF pages.
//!
//! A [`Piece`] says what is shown. `text.rs` shapes it and divides it into lines,
//! `page.rs` arranges those on pages, and the same pages are then drawn by
//! `picture.rs` or written by `pdf.rs`. Nothing here knows of the window.

mod art;
pub mod fonts;
pub mod page;
mod pdf;
mod picture;
mod text;

pub use fonts::{Fonts, Typeface, gather};
pub use page::{Page, Paper};

use crate::models::Verse;
use crate::ui::flow::{paragraphs, red_runs, superscript};
use std::sync::Arc;

/// Which face a text is set in; the numbers are places in [`Fonts::faces`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Voice {
    Reading = 0,
    Bold = 1,
    Display = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ink {
    Text,
    /// Words of Jesus, and initials.
    Red,
    /// The number of a verse.
    Numeral,
    /// What is said about the text.
    Soft,
}

/// A paragraph, or one line of poetry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub poetry: bool,
    /// Set apart from what is above, as a stanza is.
    pub apart: bool,
    pub runs: Vec<(String, Ink)>,
}

impl Block {
    fn push(&mut self, text: &str, ink: Ink) {
        match self.runs.last_mut() {
            Some((last, i)) if *i == ink => last.push_str(text),
            _ if text.is_empty() => {}
            _ => self.runs.push((text.to_string(), ink)),
        }
    }

    #[cfg(test)]
    fn text(&self) -> String {
        self.runs.iter().map(|(run, _)| run.as_str()).collect()
    }
}

/// What stands behind the verse of the day.
#[derive(Clone)]
pub struct Backing {
    /// A picture in a file format, such as WebP.
    pub picture: Arc<Vec<u8>>,
    pub credit: String,
}

/// Something to share or keep.
#[derive(Clone, Default)]
pub struct Piece {
    /// The place in the Bible, or the name of a prayer.
    pub title: String,
    /// The translation, or where the prayer is from.
    pub source: String,
    /// Goes into the name of the file after the title.
    pub code: String,
    /// The ancient title of a psalm.
    pub subtitle: Option<String>,
    pub blocks: Vec<Block>,
    /// A few words for a page of their own. They stand large in the middle, with
    /// the title beneath, as long as they fit.
    pub saying: bool,
    /// Begins with an illuminated initial.
    pub initial: bool,
    pub typeface: Typeface,
    pub backing: Option<Backing>,
}

/// How verses are set.
#[derive(Debug, Clone, Copy, Default)]
pub struct Setting {
    pub numerals: bool,
    pub red_letters: bool,
    pub by_verse: bool,
    pub psalm: bool,
}

impl Piece {
    /// Verses as the reader shows them, in paragraphs or line by line.
    pub fn verses(verses: &[Verse], setting: Setting) -> Vec<Block> {
        let mut out: Vec<Block> = Vec::new();
        let ranges = if setting.by_verse {
            (0..verses.len()).map(|i| i..i + 1).collect()
        } else {
            paragraphs(verses)
        };
        for (n, range) in ranges.into_iter().enumerate() {
            let mut joins = false;
            for verse in &verses[range] {
                let mut starts = verse.lines.clone();
                if starts.first().is_none_or(|(at, _)| *at > 0) {
                    starts.insert(0, (0, 0));
                }
                if setting.psalm && !verse.lines.is_empty() {
                    starts[0].1 = starts[0].1.max(1);
                }
                for (i, (start, level)) in starts.iter().enumerate() {
                    let end = starts.get(i + 1).map_or(verse.text.len(), |next| next.0);
                    let text = verse.text[*start..end].trim_end();
                    if text.is_empty() {
                        continue;
                    }
                    let poetry = *level > 0;
                    if joins && !poetry && i == 0 && out.last().is_some_and(|b| !b.poetry) {
                        out.last_mut().expect("just seen").push(" ", Ink::Text);
                    } else {
                        // A change between prose and poetry is a pause as well.
                        let before = out.last().map(|b| b.poetry);
                        let apart = before.is_some_and(|b| b != poetry) || (!joins && n > 0 && (poetry || setting.by_verse));
                        out.push(Block { poetry, apart, runs: Vec::new() });
                    }
                    joins = true;
                    let block = out.last_mut().expect("just pushed");
                    if i == 0 && setting.numerals {
                        block.push(&format!("{}\u{a0}", superscript(verse.number)), Ink::Numeral);
                    }
                    for (range, red) in red_runs(verse, *start..start + text.len()) {
                        let ink = if red && setting.red_letters { Ink::Red } else { Ink::Text };
                        block.push(&verse.text[range], ink);
                    }
                }
            }
        }
        out
    }

    /// A prayer: an empty line parts stanzas or paragraphs, other breaks are
    /// lines of verse.
    pub fn prose(text: &str) -> Vec<Block> {
        let mut out = Vec::new();
        for part in text.split("\n\n") {
            let lines: Vec<&str> = part.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            for (i, line) in lines.iter().enumerate() {
                out.push(Block {
                    poetry: lines.len() > 1,
                    apart: i == 0 && !out.is_empty(),
                    runs: vec![(line.to_string(), Ink::Text)],
                });
            }
        }
        out
    }

    fn letters(&self) -> impl Iterator<Item = char> + '_ {
        let credit = self.backing.as_ref().map_or("", |b| &b.credit);
        [self.title.as_str(), &self.source, self.subtitle.as_deref().unwrap_or(""), credit]
            .into_iter()
            .chain(self.blocks.iter().flat_map(|b| &b.runs).map(|(run, _)| run.as_str()))
            .flat_map(str::chars)
    }

    /// Named so that it is found again, and allowed on every system.
    pub fn file_name(&self) -> String {
        let name = format!("{} {}", self.title, self.code);
        let name: String = name
            .chars()
            .map(|c| match c {
                ':' => '.',
                '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
                c if c.is_control() => ' ',
                c => c,
            })
            .collect();
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
        let name = name.trim_matches(['.', ' ']);
        if name.is_empty() { "Vesper".into() } else { name.into() }
    }
}

/// More pictures than this are neither sent nor looked at one by one, and most
/// systems take no more at a time.
pub const MOST_PICTURES: usize = 10;

/// A finished file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Pdf,
}

impl Kind {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Picture => "image/png",
            Self::Pdf => "application/pdf",
        }
    }
}

/// The pages of the pictures, or `None` if there would be too many. The PDF
/// then has the whole text.
pub fn pictures(piece: &Piece, fonts: &Fonts, paper: Paper) -> Option<Vec<Page>> {
    let pages = page::arrange(piece, fonts, &page::PICTURE, paper);
    (pages.len() <= MOST_PICTURES).then_some(pages)
}

/// Draws one of the `pictures`.
pub fn picture(piece: &Piece, fonts: &Fonts, pages: &[Page], index: usize) -> anyhow::Result<File> {
    let name = match pages.len() {
        1 => format!("{}.png", piece.file_name()),
        count => format!("{} ({} of {count}).png", piece.file_name(), index + 1),
    };
    let bytes = picture::draw(&pages[index], piece, fonts)?;
    Ok(File { name, kind: Kind::Picture, bytes })
}

/// Pages for reading and printing, dark on white.
pub fn pdf(piece: &Piece, fonts: &Fonts) -> anyhow::Result<File> {
    let pages = page::arrange(piece, fonts, &page::SHEET, Paper::WHITE);
    let bytes = pdf::write(&pages, piece, fonts)?;
    Ok(File { name: format!("{}.pdf", piece.file_name()), kind: Kind::Pdf, bytes })
}

#[cfg(test)]
mod tests;
