//! Lines up two translations verse by verse.
//!
//! Translations do not always agree on numbering. The Vulgate and Septuagint
//! join or split several psalms, so the Shepherd psalm is 22 rather than 23;
//! many editions count a psalm's title as its first verse; and the Vulgate
//! divides parts of Job and Daniel elsewhere. Each verse is converted to one
//! shared reference, and verses that share a reference sit side by side.

use crate::models::{Chapter, PassageRef};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// How a second translation is shown next to the one being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ParallelMode {
    /// One column per translation.
    #[default]
    SideBySide,
    /// Each verse followed by its counterpart.
    VerseByVerse,
    /// Only the main text, with the counterpart of the tapped verse.
    OnTap,
}

impl ParallelMode {
    pub const ALL: [ParallelMode; 3] = [
        ParallelMode::SideBySide,
        ParallelMode::VerseByVerse,
        ParallelMode::OnTap,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ParallelMode::SideBySide => "Side by side",
            ParallelMode::VerseByVerse => "Verse by verse",
            ParallelMode::OnTap => "On tap",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Numbering {
    /// As in the King James and most modern Bibles.
    Hebrew,
    /// Greek psalm numbers.
    Septuagint,
    /// Greek psalm numbers, plus the Vulgate's own divisions of Job and Daniel.
    Vulgate,
}

impl Numbering {
    fn of(translation_id: &str) -> Self {
        match translation_id {
            "lat_clv" | "eng_dra" => Numbering::Vulgate,
            "eng_bre" | "eng_boy" | "grc_bre" | "eng_lxu" | "eng_lxx" => Numbering::Septuagint,
            _ => Numbering::Hebrew,
        }
    }
}

/// Verses in each psalm, titles not counted.
const PSALM_VERSES: [u16; 150] = [
    6, 12, 8, 8, 12, 10, 17, 9, 20, 18, 7, 8, 6, 7, 5, 11, 15, 50, 14, 9, 13, 31, 6, 10, 22, 12, 14,
    9, 11, 12, 24, 11, 22, 22, 28, 12, 40, 22, 13, 17, 13, 11, 5, 26, 17, 11, 9, 14, 20, 23, 19, 9,
    6, 7, 23, 13, 11, 11, 17, 12, 8, 12, 11, 10, 13, 20, 7, 35, 36, 5, 24, 20, 28, 23, 10, 12, 20,
    72, 13, 19, 16, 8, 18, 12, 13, 17, 7, 18, 52, 17, 16, 15, 5, 23, 11, 13, 12, 9, 9, 5, 8, 28, 22,
    35, 45, 48, 43, 13, 31, 7, 10, 10, 9, 8, 18, 19, 2, 29, 176, 7, 8, 9, 4, 8, 5, 6, 5, 6, 8, 8, 3,
    18, 3, 3, 21, 26, 9, 8, 24, 13, 10, 7, 12, 15, 21, 10, 20, 14, 9, 6,
];

/// A verse in Hebrew numbering.
type Shared = (u16, u16);

/// Converts one verse to the shared numbering. `count` is the number of verses
/// in its chapter, which reveals whether a psalm's title was numbered. Returns
/// `None` for such a title.
fn to_shared(n: Numbering, book: &str, chapter: u16, verse: u16, count: u16) -> Option<Shared> {
    if book == "PSA" {
        return psalm_to_shared(n, chapter, verse, count);
    }
    if n == Numbering::Vulgate {
        return Some(match (book, chapter) {
            ("JOB", 39) if verse > 30 => (40, verse - 30),
            ("JOB", 40) if verse < 20 => (40, verse + 5),
            ("JOB", 40) => (41, verse - 19),
            ("JOB", 41) => (41, verse + 9),
            // Daniel 3:24-90 is the Song of the Three, absent from Hebrew Bibles.
            ("DAN", 3) if (24..=90).contains(&verse) => return None,
            ("DAN", 3) if (91..=97).contains(&verse) => (3, verse - 67),
            ("DAN", 3) if verse > 97 => (4, verse - 97),
            ("DAN", 4) => (4, verse + 3),
            _ => (chapter, verse),
        });
    }
    Some((chapter, verse))
}

fn psalm_to_shared(n: Numbering, chapter: u16, verse: u16, count: u16) -> Option<Shared> {
    let (psalm, joined) = match (n, chapter) {
        (Numbering::Hebrew, _) | (_, 0..=8) | (_, 148..) => (chapter, None),
        // (verses in the first half including its title, first verse of the rest)
        (_, 9) => (9, Some((21, 10))),
        (_, 113) => (114, Some((8, 115))),
        (_, 114) => return Some((116, verse)),
        (_, 115) => return Some((116, verse + 9)),
        (_, 146) => return Some((147, verse)),
        (_, 147) => return Some((147, verse + 11)),
        (_, _) => (chapter + 1, None),
    };
    if let Some((first_half, rest)) = joined {
        if verse > first_half {
            return Some((rest, verse - first_half));
        }
        let title = first_half - PSALM_VERSES[psalm as usize - 1];
        return (verse > title).then(|| (psalm, verse - title));
    }
    let expected = *PSALM_VERSES.get(psalm.checked_sub(1)? as usize)?;
    let title = match count.saturating_sub(expected) {
        t @ 0..=2 => t,
        _ => 0,
    };
    (verse > title).then(|| (psalm, verse - title))
}

/// Chapters of `to` that hold the verses of `chapter` in `from`.
pub fn counterpart_chapters(from: &str, to: &str, book_id: &str, chapter: u16) -> Vec<u16> {
    let (from, to) = (Numbering::of(from), Numbering::of(to));
    let book = book_id.to_ascii_uppercase();
    if from == to || !matches!(book.as_str(), "PSA" | "JOB" | "DAN") {
        return vec![chapter];
    }
    let mut shared: Vec<u16> = shared_chapters(from, &book, chapter);
    shared.sort_unstable();
    let last = match book.as_str() {
        "PSA" => 150,
        "JOB" => 42,
        _ => 14,
    };
    let near = chapter.saturating_sub(2).max(1)..=(chapter + 2).min(last);
    let mut out: Vec<u16> = near
        .filter(|c| {
            shared_chapters(to, &book, *c)
                .iter()
                .any(|s| shared.contains(s))
        })
        .collect();
    out.dedup();
    if out.is_empty() { vec![chapter] } else { out }
}

/// Chapters of `to` that hold a passage of `from`, which may be a part of a
/// chapter.
pub fn counterpart_chapters_of(from: &str, to: &str, passage: &PassageRef) -> Vec<u16> {
    let chapters = counterpart_chapters(from, to, &passage.book_id, passage.chapter);
    let Some((start, end)) = passage.selected_range().filter(|_| chapters.len() > 1) else {
        return chapters;
    };
    let (from, to) = (Numbering::of(from), Numbering::of(to));
    let book = passage.book_id.to_ascii_uppercase();
    let wanted: Vec<Shared> =
        (start..=end).filter_map(|v| to_shared(from, &book, passage.chapter, v, 0)).collect();
    let holds = |chapter: &u16| {
        // Two that end within a psalm of the Hebrew numbering.
        let last = match (book.as_str(), chapter) {
            ("PSA", 114) if to != Numbering::Hebrew => 9,
            ("PSA", 146) if to != Numbering::Hebrew => 11,
            _ => 200,
        };
        (1..=last).any(|v| to_shared(to, &book, *chapter, v, 0).is_some_and(|s| wanted.contains(&s)))
    };
    let found: Vec<u16> = chapters.iter().copied().filter(holds).collect();
    if found.is_empty() { chapters } else { found }
}

/// Which verses of `chapter` belong to a passage numbered as in `from`, by
/// position. The title of a psalm goes with its first verse, and whatever a
/// translation has beyond `last`, the passage's last verse, with that one.
/// `None` if there are none, or all of them belong to it.
pub fn portion(from: &str, passage: &PassageRef, last: u16, id: &str, chapter: &Chapter) -> Option<Range<usize>> {
    let (start, end) = passage.selected_range()?;
    let (from, to) = (Numbering::of(from), Numbering::of(id));
    let book = chapter.book_id.to_ascii_uppercase();
    let count = chapter.verses.len() as u16;
    let place = |verse| to_shared(from, &book, passage.chapter, verse, last);
    let (start_at, end_at) = (place(start)?, place(end)?);
    let inside = |number: u16| match to_shared(to, &book, chapter.number, number, count) {
        Some(at) => at >= start_at && (at <= end_at || end == last && at.0 == end_at.0),
        None => start == 1,
    };
    let first = chapter.verses.iter().position(|v| inside(v.number))?;
    let end = chapter.verses.iter().rposition(|v| inside(v.number))? + 1;
    (first > 0 || end < chapter.verses.len()).then_some(first..end)
}

fn shared_chapters(n: Numbering, book: &str, chapter: u16) -> Vec<u16> {
    if n == Numbering::Hebrew {
        return vec![chapter];
    }
    let mut out: Vec<u16> = Vec::new();
    // No affected chapter has more verses than Vulgate Daniel 3.
    for verse in 1..=100 {
        if let Some((c, _)) = to_shared(n, book, chapter, verse, 0)
            && !out.contains(&c)
        {
            out.push(c);
        }
    }
    out
}

/// Index into the loaded counterpart chapters: (chapter position, verse position).
pub type VersePos = (usize, usize);

/// For every verse of `main`, the matching verses in `others`, in order.
/// Counterparts without a match of their own (titles, longer endings) join the
/// verse before them so that nothing is silently left out.
pub fn align(
    main_id: &str,
    main: &Chapter,
    other_id: &str,
    others: &[Chapter],
) -> Vec<Vec<VersePos>> {
    let book = main.book_id.to_ascii_uppercase();
    let (from, to) = (Numbering::of(main_id), Numbering::of(other_id));
    let mut rows: Vec<Vec<VersePos>> = vec![Vec::new(); main.verses.len()];
    let main_count = main.verses.len() as u16;

    let mut row_of: HashMap<Shared, usize> = HashMap::new();
    let mut main_chapters: Vec<u16> = Vec::new();
    for (i, v) in main.verses.iter().enumerate() {
        if let Some(shared) = to_shared(from, &book, main.number, v.number, main_count) {
            row_of.entry(shared).or_insert(i);
            if !main_chapters.contains(&shared.0) {
                main_chapters.push(shared.0);
            }
        }
    }

    let mut last_row = 0;
    for (ci, chapter) in others.iter().enumerate() {
        let count = chapter.verses.len() as u16;
        // Titles wait for the verse they introduce.
        let mut titles: Vec<VersePos> = Vec::new();
        // Whether the verses at this point belong to `main` at all.
        let mut in_scope = false;
        for (vi, v) in chapter.verses.iter().enumerate() {
            let row = match to_shared(to, &book, chapter.number, v.number, count) {
                Some(shared) => {
                    in_scope = main_chapters.contains(&shared.0);
                    row_of.get(&shared).copied().unwrap_or(last_row)
                }
                None if book == "PSA" => {
                    titles.push((ci, vi));
                    continue;
                }
                None => last_row,
            };
            if !in_scope {
                titles.clear();
                continue;
            }
            if let Some(cell) = rows.get_mut(row) {
                cell.append(&mut titles);
                cell.push((ci, vi));
                last_row = row;
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Verse;

    fn chapter(book: &str, number: u16, verses: u16) -> Chapter {
        Chapter {
            book_id: book.into(),
            book_name: book.into(),
            number,
            subtitle: None,
            verses: (1..=verses)
                .map(|n| Verse {
                    number: n,
                    text: format!("{number}:{n}"),
                    ..Default::default()
                })
                .collect(),
        }
    }

    /// Text of the counterparts of one verse, as "chapter:verse".
    fn beside(main: (&str, &Chapter), other: (&str, &[Chapter]), verse: u16) -> Vec<String> {
        align(main.0, main.1, other.0, other.1)[verse as usize - 1]
            .iter()
            .map(|(c, v)| other.1[*c].verses[*v].text.clone())
            .collect()
    }

    #[test]
    fn ordinary_chapters_line_up_by_number() {
        let (lat, eng) = (chapter("JHN", 1, 51), chapter("JHN", 1, 51));
        assert_eq!(counterpart_chapters("lat_clv", "eng_kjv", "JHN", 1), [1]);
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &[eng]), 14), ["1:14"]);
    }

    #[test]
    fn shepherd_psalm_is_22_in_latin() {
        assert_eq!(counterpart_chapters("lat_clv", "eng_kjv", "PSA", 22), [23]);
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "PSA", 23), [22]);
        let (lat, eng) = (chapter("PSA", 22, 6), chapter("PSA", 23, 6));
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &[eng]), 4), ["23:4"]);
    }

    #[test]
    fn numbered_titles_shift_the_verses() {
        // Miserere: two title verses in Latin, none in English.
        let (lat, eng) = (chapter("PSA", 50, 21), chapter("PSA", 51, 19));
        let eng = [eng];
        assert!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 1).is_empty());
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 3), ["51:1"]);
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 21), ["51:19"]);
        // The other way round, the title joins the first verse.
        assert_eq!(
            beside(("eng_kjv", &eng[0]), ("lat_clv", &[lat]), 1),
            ["50:1", "50:2", "50:3"]
        );
    }

    #[test]
    fn joined_and_split_psalms() {
        assert_eq!(counterpart_chapters("lat_clv", "eng_kjv", "PSA", 9), [9, 10]);
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "PSA", 10), [9]);
        assert_eq!(counterpart_chapters("lat_clv", "eng_kjv", "PSA", 113), [114, 115]);
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "PSA", 116), [114, 115]);
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "PSA", 147), [146, 147]);
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "PSA", 150), [150]);
        assert_eq!(counterpart_chapters("eng_kjv", "BSB", "PSA", 116), [116]);

        let lat = chapter("PSA", 9, 39);
        let eng = [chapter("PSA", 9, 20), chapter("PSA", 10, 18)];
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 2), ["9:1"]);
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 22), ["10:1"]);
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 39), ["10:18"]);
        // Reading English 10, the first half of Latin 9 stays out of it.
        assert_eq!(beside(("eng_kjv", &eng[1]), ("lat_clv", &[lat]), 1), ["9:22"]);

        let eng = chapter("PSA", 116, 19);
        let lat = [chapter("PSA", 114, 9), chapter("PSA", 115, 10)];
        assert_eq!(beside(("eng_kjv", &eng), ("lat_clv", &lat), 10), ["115:1"]);
    }

    #[test]
    fn job_and_daniel_follow_the_vulgate_divisions() {
        assert_eq!(counterpart_chapters("eng_kjv", "lat_clv", "JOB", 41), [40, 41]);
        let eng = chapter("JOB", 41, 34);
        let lat = [chapter("JOB", 40, 28), chapter("JOB", 41, 25)];
        assert_eq!(beside(("eng_kjv", &eng), ("lat_clv", &lat), 1), ["40:20"]);
        assert_eq!(beside(("eng_kjv", &eng), ("lat_clv", &lat), 10), ["41:1"]);

        let lat = chapter("DAN", 3, 100);
        assert_eq!(counterpart_chapters("lat_clv", "eng_kjv", "DAN", 3), [3, 4]);
        let eng = [chapter("DAN", 3, 30), chapter("DAN", 4, 37)];
        assert!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 50).is_empty());
        assert_eq!(beside(("lat_clv", &lat), ("eng_kjv", &eng), 91), ["3:24"]);
    }

    #[test]
    fn uneven_endings_are_never_dropped() {
        let (lat, eng) = (chapter("GEN", 5, 31), chapter("GEN", 5, 32));
        assert_eq!(
            beside(("lat_clv", &lat), ("eng_kjv", &[eng]), 31),
            ["5:31", "5:32"]
        );
    }

    #[test]
    fn a_part_of_a_chapter_is_found_in_other_numberings() {
        let luke = PassageRef::verse_range("LUK", 1, 39, 80);
        assert_eq!(portion("eng_kjv", &luke, 80, "BSB", &chapter("LUK", 1, 80)), Some(38..80));
        // Psalm 78 is the 77th in Latin, with its title as the first verse.
        let latin = chapter("PSA", 77, 73);
        let psalm = |a, b| PassageRef::verse_range("PSA", 78, a, b);
        assert_eq!(counterpart_chapters_of("eng_kjv", "lat_clv", &psalm(1, 35)), [77]);
        assert_eq!(portion("eng_kjv", &psalm(1, 35), 72, "lat_clv", &latin), Some(0..36));
        assert_eq!(portion("eng_kjv", &psalm(36, 72), 72, "lat_clv", &latin), Some(36..73));
        // Psalm 147 is two in Latin; each part is in only one of them.
        let late = PassageRef::verse_range("PSA", 147, 12, 20);
        assert_eq!(counterpart_chapters_of("eng_kjv", "lat_clv", &late), [147]);
        // Verses beyond the last of the King James go with that one.
        let john = PassageRef::verse_range("3JN", 1, 9, 14);
        assert_eq!(portion("eng_kjv", &john, 14, "BSB", &chapter("3JN", 1, 15)), Some(8..15));
        assert_eq!(portion("eng_kjv", &PassageRef::chapter("LUK", 1), 80, "BSB", &chapter("LUK", 1, 80)), None);
    }
}
