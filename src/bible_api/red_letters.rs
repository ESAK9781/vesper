//! Marks the words of Christ, the same in every translation.
//!
//! Most translations come without any marks, and publishers who have them
//! disagree or leave gaps. `data/red_letters.txt` therefore says in which verses
//! Christ speaks, and roughly between which points. The exact place is then
//! found in the text itself, at a quotation mark, a colon, or a comma before a
//! capital letter.
//!
//! Red are his words on earth, after the Resurrection, in Acts and in
//! Revelation, also where the narrator repeats them. Not red are his words in
//! somebody else's mouth, and the voice from the throne in Revelation 21.

use crate::models::{Chapter, Verse};
use std::collections::HashMap;
use std::sync::OnceLock;

type Stretch = (f32, f32);
type Run = (usize, usize);

/// Where Christ speaks in a verse, as shares of its length.
#[derive(Debug, Clone, PartialEq)]
struct Speech {
    stretches: Vec<Stretch>,
    /// In editions with a longer or shorter text.
    otherwise: Option<Vec<Stretch>>,
    others_speak: bool,
}

struct Speeches {
    /// Verses in the chapter, which gives away a different numbering.
    verses: u16,
    speech: HashMap<u16, Speech>,
}

fn table() -> &'static HashMap<(&'static str, u16), Speeches> {
    static TABLE: OnceLock<HashMap<(&'static str, u16), Speeches>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../data/red_letters.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| parse_line(line).expect("bundled red letters are valid"))
            .collect()
    })
}

fn parse_line(line: &'static str) -> Option<((&'static str, u16), Speeches)> {
    let mut words = line.split(' ');
    let book = words.next()?;
    let (chapter, verses) = words.next()?.split_once('/')?;
    let mut speech = HashMap::new();
    for word in words {
        let Some((verse, rest)) = word.split_once(':') else {
            let (first, last) = word.split_once('-').unwrap_or((word, word));
            for verse in first.parse().ok()?..=last.parse().ok()? {
                speech.insert(verse, Speech { stretches: vec![(0.0, 1.0)], otherwise: None, others_speak: false });
            }
            continue;
        };
        let (rest, others_speak) = rest.strip_suffix('*').map_or((rest, false), |rest| (rest, true));
        let (usual, other) = rest.split_once('|').map_or((rest, None), |(a, b)| (a, Some(b)));
        let stretches = |s: &str| -> Option<Vec<Stretch>> {
            s.split(',')
                .map(|s| {
                    let (a, b) = s.split_once('-')?;
                    Some((a.parse::<f32>().ok()? / 1000.0, b.parse::<f32>().ok()? / 1000.0))
                })
                .collect()
        };
        let otherwise = match other {
            Some(other) => Some(stretches(other)?),
            None => None,
        };
        speech.insert(verse.parse().ok()?, Speech { stretches: stretches(usual)?, otherwise, others_speak });
    }
    Some(((book, chapter.parse().ok()?), Speeches { verses: verses.parse().ok()?, speech }))
}

/// Sets `red` in every verse, whatever the publisher marked.
pub fn mark(chapter: &mut Chapter) {
    if !matches!(chapter.book_id.as_str(), "MAT" | "MRK" | "LUK" | "JHN" | "ACT" | "1CO" | "2CO" | "REV") {
        chapter.verses.iter_mut().for_each(|v| v.red.clear());
        return;
    }
    let count = chapter.verses.iter().map(|v| v.number).max().unwrap_or(0);
    // Only a text that uses quotation marks says something by having none.
    // (Luther's has a stray one here and there.)
    let quoting = chapter.verses.iter().filter(|v| v.text.contains(['“', '«', '„', '「'])).count();
    let quotes = quoting >= 3 && quoting * 6 >= chapter.verses.len();
    let known = table().get(&(chapter.book_id.as_str(), chapter.number)).map_or(count, |t| t.verses);
    for verse in &mut chapter.verses {
        let (number, renumbered) = usual_number(&chapter.book_id, chapter.number, verse.number, count);
        let speech = table().get(&(chapter.book_id.as_str(), number.0)).and_then(|t| t.speech.get(&number.1));
        match speech {
            // The Vulgate goes on with the next verse here.
            Some(_) if (chapter.book_id.as_str(), chapter.number, verse.number, count) == ("MRK", 4, 40, 40) => {
                let speech = Speech { stretches: vec![(0.1, 0.36)], otherwise: None, others_speak: true };
                verse.red = find(&speech, verse, quotes);
            }
            // Many editions only tell here that he spoke, or leave the words out.
            Some(_) if doubtful(&chapter.book_id, number) && !introduced(&verse.text, quotes) => verse.red.clear(),
            Some(speech) => verse.red = find(speech, verse, quotes),
            // Beyond what we know of this numbering, the publisher knows best.
            None if count != known && !renumbered => {}
            None => verse.red.clear(),
        }
    }
}

fn doubtful(book: &str, verse: (u16, u16)) -> bool {
    matches!((book, verse), ("LUK", (9, 55 | 56) | (20, 23) | (24, 36)) | ("MRK", (10, 49)))
}

/// Whether direct speech, or more than a remark, can be told without quotation marks.
fn introduced(text: &str, quotes: bool) -> bool {
    if quotes {
        return text.contains(['“', '”', '«', '»', '„', '「', '‘', '"', '\'', ':']);
    }
    text.contains([':', '·'])
        || text.split(", ").skip(1).any(|part| part.starts_with(|c: char| c.is_uppercase() || c == '\'') && part.len() > 12)
        || text.len() > 80 && !text.contains("command")
}

/// The verse as the King James Version counts it, and whether that differs.
/// Editions are told apart by the number of verses in the chapter.
fn usual_number(book: &str, chapter: u16, verse: u16, count: u16) -> ((u16, u16), bool) {
    let to = match (book, chapter, count) {
        ("MAT", 17, 26) if verse >= 15 => (17, verse + 1),
        ("MRK", 8, 39) if verse == 39 => (9, 1),
        ("MRK", 9, 49) => (9, verse + 1),
        ("JHN", 1, 52) if verse >= 40 => (1, verse - 1),
        ("JHN", 6, 72) if verse >= 52 => (6, verse - 1),
        _ => return ((chapter, verse), false),
    };
    (to, true)
}

fn find(speech: &Speech, verse: &Verse, quotes: bool) -> Vec<Run> {
    let text = verse.text.as_str();
    let len = text.len();
    if speech.stretches == [(0.0, 1.0)] && speech.otherwise.is_none() {
        // A publisher who puts "Jesus replied" into this verse marks around it.
        let marked = verse.red.first().zip(verse.red.last());
        let (mut start, mut end) = (0, len);
        if let Some(((first, _), (_, last))) = marked {
            if *first > 8 && text[*first..].starts_with('“') {
                start = *first;
            }
            if len - last > 8 && text[..*last].ends_with('”') {
                end = *last;
            }
        }
        return vec![(start, end)];
    }
    let unannounced = |share| begins(text, share).is_none_or(|(score, _)| score < 7.0);
    if quotes
        && !speech.others_speak
        && unannounced(speech.stretches[0].0)
        && !text.contains(['“', '”', '«', '»', '„', '「', '」', '‘', '’', '"', '\'']) {
        // He goes on from the verse before, and this edition does not say so again.
        return vec![(0, len)];
    }
    if !speech.others_speak
        && let Some(runs) = quoted(text)
    {
        return runs;
    }
    let (score, mut found) = snap(text, &speech.stretches);
    if let Some(otherwise) = &speech.otherwise {
        let (other_score, other) = snap(text, otherwise);
        if other_score > score + 3.0 {
            found = other;
        }
    }
    // Without quotation marks, trust the publisher if he agrees about the length.
    let share = |runs: &[Run]| runs.iter().map(|(s, e)| e - s).sum::<usize>() as f32 / len.max(1) as f32;
    let expected: f32 = speech.stretches.iter().map(|(s, e)| e - s).sum();
    if !verse.red.is_empty()
        && !text.contains(['“', '«', '„', '「'])
        && (share(&verse.red) - expected).abs() < 0.15
    {
        return verse.red.clone();
    }
    found
}

/// Everything between double quotation marks, if that is how the text marks speech.
fn quoted(text: &str) -> Option<Vec<Run>> {
    let first = text.find(['“', '”'])?;
    if text[..first].contains('‘') {
        return None; // Single marks outside, double ones inside.
    }
    let mut runs = Vec::new();
    // Speech going on from the verse before has only its closing mark.
    let mut open = text[first..].starts_with('”').then_some(0);
    for (at, c) in text.char_indices().skip_while(|(at, _)| *at < first) {
        match c {
            '“' => open = open.or(Some(at)),
            '”' => {
                if let Some(start) = open.take() {
                    runs.push((start, at + c.len_utf8()));
                }
            }
            _ => {}
        }
    }
    runs.extend(open.map(|start| (start, text.len())));
    Some(runs)
}

/// A place where speech may begin or end.
struct Break<'a> {
    /// End of the word before, and start of the word after.
    end: usize,
    start: usize,
    before: &'a str,
    after: &'a str,
}

fn breaks(text: &str) -> Vec<Break<'_>> {
    let mut out = Vec::new();
    let mut last = ' ';
    for (at, c) in text.char_indices() {
        // Chinese and Japanese have no spaces, only marks.
        let unspaced = u32::from(c) > 0x2E7F
            && !"。，：；！？、」』”）".contains(c)
            && ("。，：；！？、」』”".contains(last) || "「『“".contains(c));
        if at > 0 && !c.is_whitespace() && (last.is_whitespace() || unspaced || "—–".contains(last)) {
            let before = text[..at].trim_end();
            if !before.is_empty() {
                out.push(Break { end: before.len(), start: at, before, after: &text[at..] });
            }
        }
        last = c;
    }
    out
}

/// How far from the expected place a break is, against how fitting it looks.
fn penalty(at: usize, share: f32, len: usize) -> f32 {
    (at as f32 / len as f32 - share).abs() * 60.0
}

fn begins(text: &str, share: f32) -> Option<(f32, usize)> {
    let score = |b: &Break| {
        let mut next = b.after.chars();
        let c = next.next().unwrap_or(' ');
        let capital = c.is_uppercase() || !c.is_alphanumeric() && next.next().is_some_and(char::is_uppercase);
        match (c, b.before.chars().next_back().unwrap_or(' ')) {
            ('“' | '«' | '„' | '「' | '『', _) => 30.0,
            ('‘' | '"', _) => 22.0,
            (_, ':' | '：' | '·' | '\u{387}') => 18.0,
            (_, ',' | '،' | '，' | '、') => if capital { 16.0 } else { 4.0 },
            (_, '.' | '?' | '!' | ';' | '。' | '；' | '！' | '？' | '؟') => 6.0,
            (_, '—' | '–' | ')') => 5.0,
            _ => -14.0,
        }
    };
    best(breaks(text).iter().map(|b| (score(b) - penalty(b.start, share, text.len()), b.start)))
}

fn ends(text: &str, share: f32) -> Option<(f32, usize)> {
    let score = |b: &Break| {
        const CLOSING: [char; 9] = ['”', '’', '"', '\'', '»', '“', '」', '』', ')'];
        let inner = b.before.trim_end_matches(CLOSING);
        let last = inner.chars().next_back().unwrap_or(' ');
        let closed = b.before.ends_with(['”', '»', '」', '』'])
            || inner.len() < b.before.len() && !last.is_alphanumeric();
        let mark = match last {
            '.' | '?' | '!' | '。' | '？' | '！' | '؟' => 12.0,
            ':' | ';' | '：' | '；' | '؛' | '·' | '\u{387}' => 8.0,
            ',' | '،' | '，' | '、' => 4.0,
            _ if closed => 0.0,
            _ => -14.0,
        };
        let capital = b.after.starts_with(char::is_uppercase);
        mark + if closed { 22.0 } else { 0.0 } + if capital { 5.0 } else { 0.0 }
    };
    best(breaks(text).iter().map(|b| (score(b) - penalty(b.end, share, text.len()), b.end)))
}

fn best(places: impl Iterator<Item = (f32, usize)>) -> Option<(f32, usize)> {
    places.reduce(|a, b| if b.0 > a.0 { b } else { a })
}

/// Moves each expected stretch to the nearest fitting breaks, and says how well
/// they fit on the whole.
fn snap(text: &str, stretches: &[Stretch]) -> (f32, Vec<Run>) {
    const CERTAIN: f32 = 20.0;
    let mut runs: Vec<Run> = Vec::new();
    let mut total = 0.0;
    for &(from, to) in stretches {
        let start = if from == 0.0 { Some((CERTAIN, 0)) } else { begins(text, from) };
        let end = if to == 1.0 { Some((CERTAIN, text.len())) } else { ends(text, to) };
        let (Some((a, start)), Some((b, end))) = (start, end) else {
            continue;
        };
        total += a + b;
        if start < end && runs.last().is_none_or(|(_, last)| *last <= start) {
            runs.push((start, end));
        }
    }
    (total / stretches.len().max(1) as f32, runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The verse as marked, with the red words in brackets.
    fn red(book: &str, chapter: u16, count: u16, number: u16, text: &str) -> String {
        red_in(book, chapter, count, number, text, Vec::new())
    }

    fn red_in(book: &str, chapter: u16, count: u16, number: u16, text: &str, given: Vec<Run>) -> String {
        let quotes = if text.contains('“') { "“" } else { "" };
        let mut chapter = Chapter {
            book_id: book.into(),
            book_name: book.into(),
            number: chapter,
            subtitle: None,
            verses: vec![
                Verse { number, text: text.into(), red: given, ..Verse::default() },
                Verse { number: count, text: quotes.into(), ..Verse::default() },
            ],
        };
        mark(&mut chapter);
        let mut out = text.to_string();
        for (start, end) in chapter.verses[0].red.iter().rev() {
            out.insert(*end, ']');
            out.insert(*start, '[');
        }
        out
    }

    #[test]
    fn finds_the_words_in_texts_without_marks() {
        for (book, chapter, count, verse, marked) in [
            ("MAT", 9, 38, 28, "And when he was come into the house, the blind men came to him: and Jesus saith unto them, [Believe ye that I am able to do this?] They say unto him, Yea, Lord."),
            ("MRK", 13, 37, 2, "Und Jesus antwortete und sprach zu ihm: [Siehst du wohl allen diesen großen Bau? Nicht ein Stein wird auf dem anderen bleiben, der nicht zerbrochen werde.]"),
            ("MAT", 8, 34, 3, "Иисус, простерши руку, коснулся его и сказал: [хочу, очистись.] И он тотчас очистился от проказы."),
            ("MAT", 21, 46, 31, "[¿Cuál de los dos hizo la voluntad de su padre?] Dicen ellos: El primero. Díceles Jesús: [De cierto os digo, que los publicanos y las rameras os van delante al reino de Dios.]"),
            ("JHN", 6, 71, 29, "ἀπεκρίθη Ἰησοῦς καὶ εἶπεν αὐτοῖς· [τοῦτό ἐστι τὸ ἔργον τοῦ Θεοῦ, ἵνα πιστεύσητε εἰς ὃν ἀπέστειλεν ἐκεῖνος.]"),
            ("ACT", 9, 43, 10, "Now there was a certain disciple at Damascus, named Ananias. And the Lord said to him in a vision: [Ananias.] And he said: Behold I am here, Lord."),
        ] {
            assert_eq!(red(book, chapter, count, verse, &marked.replace(['[', ']'], "")), marked);
        }
    }

    #[test]
    fn speech_around_the_narrator_is_red_on_both_sides() {
        let marked = "[“They do not need to go away,”] Jesus replied. [“You give them something to eat.”]";
        assert_eq!(red("MAT", 14, 36, 16, &marked.replace(['[', ']'], "")), marked);
    }

    #[test]
    fn gaps_left_by_a_publisher_are_filled_and_strays_removed() {
        let whole = "Already the reaper draws his wages and gathers a crop for eternal life.";
        assert_eq!(red("JHN", 4, 54, 36, whole), format!("[{whole}]"));
        let others = "They answered him, “How do you say, ‘You will be made free’?”";
        assert_eq!(red_in("JHN", 8, 59, 33, others, vec![(35, 60)]), others);
        assert_eq!(red("ROM", 8, 39, 1, "There is therefore now no condemnation"), "There is therefore now no condemnation");
    }

    #[test]
    fn follows_the_numbering_of_the_vulgate() {
        let quarrel = "Litigabant ergo Judæi ad invicem, dicentes: Quomodo potest hic nobis carnem suam dare ad manducandum?";
        assert_eq!(red("JHN", 6, 72, 53, quarrel), quarrel);
        let answer = "Dixit ergo eis Jesus: [Amen, amen dico vobis: nisi manducaveritis carnem Filii hominis, et biberitis ejus sanguinem, non habebitis vitam in vobis.]";
        assert_eq!(red("JHN", 6, 72, 54, &answer.replace(['[', ']'], "")), answer);
        assert!(red("MRK", 8, 39, 39, "Et dicebat illis: Amen dico vobis, quia sunt quidam de hic stantibus").contains(": [Amen"));
    }

    /// Prints marked verses of whole translations, to look through:
    /// `RED_FILES=a.json,b.json cargo test red_letters -- --ignored --nocapture`
    #[test]
    #[ignore = "reads files named by RED_FILES"]
    fn show_translations() {
        for path in std::env::var("RED_FILES").expect("RED_FILES").split(',') {
            let id = std::path::Path::new(path).file_stem().unwrap().to_string_lossy();
            let json = std::fs::read_to_string(path).unwrap();
            let whole = crate::bible_api::helloao::CompleteText::parse(&id, &json).unwrap();
            for chapter in whole.chapters() {
                for verse in &chapter.verses {
                    let mut out = verse.text.clone();
                    for (start, end) in verse.red.iter().rev() {
                        out.insert(*end, ']');
                        out.insert(*start, '[');
                    }
                    if !verse.red.is_empty() {
                        println!("{path}\t{} {}:{}\t{out}", chapter.book_id, chapter.number, verse.number);
                    }
                }
            }
        }
    }
}
