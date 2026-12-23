//! Long texts, learned a portion at a time.
//!
//! A text is cut where it pauses. Each portion goes through the easier stages
//! by itself and is then joined to the ones before it. Once all of them are
//! known, the text is practised as a whole, like any short one.

use super::LearningStage;
use super::stages::{TokenKind, tokenize};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Texts of more words than this are learned in portions.
const LONG: usize = 60;
/// The length aimed at, in words.
const IDEAL: f32 = 35.0;
/// Longer steps than this have a day to themselves.
const SHORT_STEP: usize = 80;

/// How far a long text has been learned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Portions {
    /// Where each portion ends, in words from the start. Saved, so that a
    /// better way of cutting never moves a text already begun.
    pub ends: Vec<usize>,
    /// How many portions are known, the first ones.
    pub learned: usize,
    /// Whether the last portion learned is being joined to those before it.
    #[serde(default)]
    pub joining: bool,
}

impl Portions {
    /// `None` for a text short enough to be learned at once.
    pub fn of(text: &str) -> Option<Self> {
        let ends = cut(text);
        (ends.len() > 1).then_some(Self { ends, learned: 0, joining: false })
    }

    pub fn count(&self) -> usize {
        self.ends.len()
    }

    /// Whether every portion is known and the text is practised as a whole.
    pub fn is_whole(&self) -> bool {
        self.learned >= self.count()
    }

    /// The portions practised now, counted from zero.
    pub fn span(&self) -> Range<usize> {
        if self.is_whole() {
            0..self.count()
        } else if self.joining {
            // Every other time further back, so that none is forgotten.
            let back = if self.learned.is_multiple_of(2) { 4 } else { 2 };
            self.learned.saturating_sub(back)..self.learned
        } else {
            self.learned..self.learned + 1
        }
    }

    /// The stage after `stage` was passed, moving on to another portion if due.
    pub fn pass(&mut self, stage: LearningStage) -> LearningStage {
        if self.is_whole() || stage < LearningStage::FirstLetters {
            return stage.next();
        }
        if self.joining {
            self.joining = false;
            return LearningStage::Read;
        }
        self.learned += 1;
        if self.learned == 1 {
            return LearningStage::Read;
        }
        self.joining = !self.is_whole();
        LearningStage::FirstLetters
    }

    /// The stage after `stage` was failed.
    pub fn fail(&self, stage: LearningStage) -> LearningStage {
        let easiest = if self.joining || self.is_whole() {
            // Too long to go through phrase by phrase.
            LearningStage::ClozeMost
        } else {
            LearningStage::Read
        };
        stage.previous().max(easiest)
    }

    /// How much of the way to knowing the whole is done, `0.0..=1.0`.
    pub fn progress(&self, stage: LearningStage) -> f32 {
        if self.is_whole() {
            return stage.progress();
        }
        let within = if self.joining { 0.0 } else { stage.progress() };
        (self.learned as f32 + within) / self.count() as f32 * LearningStage::FirstLetters.progress()
    }

    /// Such as "Part 2 of 5".
    pub fn label(&self) -> String {
        let (span, count) = (self.span(), self.count());
        match span.len() {
            _ if self.is_whole() => "All of it".into(),
            1 => format!("Part {} of {count}", span.end),
            2 => format!("Parts {} and {} of {count} together", span.end - 1, span.end),
            _ => format!("Parts {} to {} of {count} together", span.start + 1, span.end),
        }
    }

    /// Words from the start of the text at which the portions now practised
    /// begin and end.
    pub fn words(&self) -> Range<usize> {
        let span = self.span();
        self.start(span.start)..self.ends[span.end - 1]
    }

    /// Where a portion begins.
    pub fn start(&self, portion: usize) -> usize {
        portion.checked_sub(1).map_or(0, |before| self.ends[before])
    }

    /// Whether another step the same day is not too much.
    pub fn is_short_step(&self) -> bool {
        !self.is_whole() && self.words().len() <= SHORT_STEP
    }

    /// The same progress in a text that was changed.
    pub fn moved_to(&self, text: &str) -> Option<Self> {
        let mut new = Self::of(text)?;
        if self.is_whole() {
            new.learned = new.count();
        } else {
            new.learned = (self.learned * new.count() / self.count()).min(new.count() - 1);
            new.joining = self.joining && new.learned > 1;
        }
        Some(new)
    }
}

/// The words of a text from one place to another, with their punctuation.
pub fn excerpt(text: &str, words: Range<usize>) -> String {
    let mut out = String::new();
    let mut word = 0;
    // What stands before a word without a space belongs to it.
    let mut before = String::new();
    for token in tokenize(text) {
        match token.kind {
            TokenKind::Word => {
                if words.contains(&word) {
                    out.push_str(&before);
                    out.push_str(&token.text);
                }
                before.clear();
                word += 1;
            }
            TokenKind::Space => {
                if word > words.start && word <= words.end {
                    out.push_str(&before);
                }
                before.clear();
                if word > words.start && word < words.end {
                    out.push_str(&token.text);
                }
            }
            TokenKind::Punct => before.push_str(&token.text),
        }
    }
    if word > words.start && word <= words.end {
        out.push_str(&before);
    }
    out.trim().to_string()
}

pub fn word_count(text: &str) -> usize {
    tokenize(text).iter().filter(|t| t.is_word()).count()
}

/// How good a place to pause this is after a word; less is better.
fn pause(after: &str) -> Option<f32> {
    let has = |marks: &str| after.chars().any(|c| marks.contains(c));
    if after.matches('\n').count() > 1 {
        // A stanza or paragraph is worth a portion of a less even length.
        Some(-0.8)
    } else if has(".!?…。！？؟۔׃") {
        Some(0.2)
    } else if has(";:；：·؛׀") {
        Some(0.8)
    } else if has(",—–，、،") {
        Some(2.2)
    } else if after.contains('\n') {
        Some(3.0)
    } else {
        None
    }
}

/// Where the portions of a text end, in words: only at its pauses, at sentences
/// rather than commas, and all of about the same length.
fn cut(text: &str) -> Vec<usize> {
    let mut words = 0;
    let mut after = String::new();
    let mut breaks: Vec<(usize, f32)> = vec![(0, 0.0)];
    for token in tokenize(text.trim()) {
        if token.is_word() {
            if words > 0
                && after.chars().any(char::is_whitespace)
                && let Some(cost) = pause(&after)
            {
                breaks.push((words, cost));
            }
            after.clear();
            words += 1;
        } else {
            after.push_str(&token.text);
        }
    }
    if words <= LONG {
        return vec![words];
    }
    breaks.push((words, 0.0));

    // The cheapest way to each break: its cost and the break before it.
    let mut best: Vec<(f32, usize)> = vec![(0.0, 0)];
    for (i, &(end, cost)) in breaks.iter().enumerate().skip(1) {
        let way = (0..i)
            .map(|from| {
                let off = ((end - breaks[from].0) as f32 - IDEAL) / 8.0;
                (best[from].0 + off * off + cost, from)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        best.push(way.unwrap_or((0.0, 0)));
    }
    let mut ends = Vec::new();
    let mut at = breaks.len() - 1;
    while at > 0 {
        ends.push(breaks[at].0);
        at = best[at].1;
    }
    ends.reverse();
    ends
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::builtin_prayers;

    fn pieces(text: &str) -> Vec<String> {
        let portions = Portions::of(text).unwrap();
        (0..portions.count())
            .map(|i| excerpt(text, portions.start(i)..portions.ends[i]))
            .collect()
    }

    #[test]
    fn long_texts_are_cut_at_pauses_into_even_portions() {
        for prayer in builtin_prayers() {
            let words = word_count(prayer.text);
            if words <= LONG {
                assert_eq!(Portions::of(prayer.text), None);
                continue;
            }
            let pieces = pieces(prayer.text);
            let words = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
            assert_eq!(words(&pieces.join(" ")), words(prayer.text), "nothing is lost");
            for piece in &pieces {
                assert!((20..=50).contains(&word_count(piece)), "{} {piece}", word_count(piece));
                assert!(piece.ends_with(['.', ',', ';', ':', '!', '?', '·']), "{piece}");
            }
        }
    }

    #[test]
    fn a_text_without_pauses_stays_whole_and_paragraphs_count_as_pauses() {
        let flat = vec!["word"; 90].join(" ");
        assert_eq!(Portions::of(&flat), None);
        let paragraphs = format!("{}\n\n{}", vec!["one"; 40].join(" "), vec!["two"; 35].join(" "));
        assert_eq!(Portions::of(&paragraphs).unwrap().ends, [40, 75]);
    }

    #[test]
    fn an_excerpt_keeps_its_punctuation() {
        let text = "He said, \u{201c}Go! Now.\u{201d} \u{201c}So\u{201d} they went.";
        assert_eq!(excerpt(text, 0..2), "He said,");
        assert_eq!(excerpt(text, 2..4), "\u{201c}Go! Now.\u{201d}");
        assert_eq!(excerpt(text, 4..7), "\u{201c}So\u{201d} they went.");
        assert_eq!(excerpt(text, 0..7), text);
    }

    #[test]
    fn portions_are_learned_joined_and_become_one() {
        let mut portions =
            Portions { ends: (1..=6).map(|i| i * 30).collect(), learned: 0, joining: false };
        let mut stage = LearningStage::ClozeLight;
        let mut labels = vec![portions.label()];
        let mut progress = portions.progress(stage);
        while !portions.is_whole() {
            stage = portions.pass(stage).max(LearningStage::ClozeLight);
            if *labels.last().unwrap() != portions.label() {
                labels.push(portions.label());
            }
            assert!(portions.progress(stage) >= progress);
            progress = portions.progress(stage);
        }
        assert_eq!(
            labels,
            [
                "Part 1 of 6",
                "Part 2 of 6",
                "Parts 1 and 2 of 6 together",
                "Part 3 of 6",
                "Parts 2 and 3 of 6 together",
                "Part 4 of 6",
                "Parts 1 to 4 of 6 together",
                "Part 5 of 6",
                "Parts 4 and 5 of 6 together",
                "Part 6 of 6",
                "All of it",
            ]
        );
        assert_eq!(stage, LearningStage::FirstLetters);
        assert_eq!(portions.pass(stage), LearningStage::FromMemory);
        assert_eq!(portions.fail(LearningStage::ClozeMost), LearningStage::ClozeMost);
    }

    #[test]
    fn a_changed_text_keeps_the_progress() {
        let text = |n: usize| vec!["And so it was, and so it is today."; n].join(" ");
        let mut half = Portions::of(&text(20)).unwrap();
        half.learned = half.count() / 2;
        let moved = half.moved_to(&text(30)).unwrap();
        assert!(moved.learned > half.learned && !moved.is_whole());
        half.learned = half.count();
        assert!(half.moved_to(&text(30)).unwrap().is_whole());
        assert_eq!(half.moved_to("Short now."), None);
    }
}
