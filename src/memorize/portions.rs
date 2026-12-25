//! Long texts, learned a portion at a time.
//!
//! A text is cut where it pauses. Each portion goes through the easier stages
//! by itself. When it is half known, the next one takes turns with it, some
//! stages behind, and goes on from there once the first is known. Then the seam
//! between them is practised, from the middle of one to the middle of the other. Once all are known they are
//! gone through by heart in overlapping windows, the whole is said once, and
//! from then on every review asks for another window.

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

/// How many stages the next portion stays behind the one being learned, which
/// has to have come this far before the next begins.
const BEHIND: usize = 2;
const HALF_KNOWN: LearningStage = LearningStage::ClozeMost;

/// What is practised of a long text. Portions are counted from zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A portion by itself.
    Portion(usize),
    /// From the middle of the portion before to the middle of this one.
    Seam(usize),
    /// A portion, and the second half of the one before it.
    WithBefore(usize),
    /// A portion, and the first half of the one after it.
    WithAfter(usize),
    Whole,
}

/// How far a long text has been learned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Portions {
    /// Where each portion ends, in words from the start. Saved, so that a
    /// better way of cutting never moves a text already begun.
    pub ends: Vec<usize>,
    /// How many portions are known, the first ones.
    pub learned: usize,
    /// Whether the last portion learned is being joined to the one before it.
    #[serde(default)]
    pub joining: bool,
    /// Where each portion pauses near its middle. Empty in files written before
    /// there were windows.
    #[serde(default)]
    pub middles: Vec<usize>,
    /// Steps passed since every portion was learned and joined: a window for
    /// each, then the whole, then reviews.
    #[serde(default)]
    pub passed: usize,
    /// Whether it is the turn of the portion after the one being learned.
    #[serde(default)]
    pub ahead: bool,
    /// The stage of the portion that waits while another is practised: the
    /// next one, or the one being learned if the next one has its turn. The
    /// stage of the item is that of what is practised now.
    #[serde(default)]
    pub waiting: LearningStage,
}

impl Portions {
    /// `None` for a text short enough to be learned at once.
    pub fn of(text: &str) -> Option<Self> {
        let ends = cut(text);
        (ends.len() > 1).then(|| Self {
            middles: middles(text, &ends),
            ends,
            learned: 0,
            joining: false,
            passed: 0,
            ahead: false,
            waiting: LearningStage::Read,
        })
    }

    pub fn count(&self) -> usize {
        self.ends.len()
    }

    /// Whether the text was said as a whole, and only has to be kept.
    pub fn is_known(&self) -> bool {
        self.passed > self.count()
    }

    /// Whether all of the text is practised now.
    pub fn is_whole(&self) -> bool {
        self.step() == Step::Whole
    }

    /// Counts the whole as known already.
    pub fn set_known(&mut self) {
        (self.learned, self.joining, self.passed) = (self.count(), false, self.count() + 1);
        (self.ahead, self.waiting) = (false, LearningStage::Read);
    }

    /// Completes what a file from before there were windows does not have.
    pub fn complete(&mut self, text: &str) {
        if self.middles.len() == self.count() {
            return;
        }
        self.middles = middles(text, &self.ends);
        if self.learned >= self.count() {
            // It was practised as a whole then.
            self.set_known();
        }
    }

    fn step(&self) -> Step {
        let count = self.count();
        if self.joining && self.learned > 1 {
            return Step::Seam(self.learned - 1);
        }
        if self.learned < count {
            let ahead = self.ahead && self.learned + 1 < count;
            return Step::Portion(self.learned + usize::from(ahead));
        }
        match self.passed.checked_sub(count) {
            None => Step::WithBefore(self.passed),
            Some(0) => Step::Whole,
            // The windows change from one round to the next, so that the places
            // where they begin and end do too.
            Some(review) => match (review - 1) % (2 * count) {
                at if at < count => Step::WithBefore(at),
                at => Step::WithAfter(at - count),
            },
        }
    }

    /// The stage after `stage` was passed, moving on to another step if due.
    pub fn pass(&mut self, stage: LearningStage) -> LearningStage {
        let whole = self.learned >= self.count();
        if whole && !self.joining {
            if stage < LearningStage::FirstLetters {
                return stage.next();
            }
            self.passed += 1;
            return LearningStage::FromMemory;
        }
        if self.joining {
            if stage < LearningStage::FirstLetters {
                return stage.next();
            }
            self.joining = false;
        } else if self.ahead {
            self.ahead = false;
            return std::mem::replace(&mut self.waiting, stage.next());
        } else if stage < LearningStage::FirstLetters {
            let reached = stage.next();
            self.ahead = self.learned + 1 < self.count()
                && reached >= HALF_KNOWN
                && self.waiting.index() + BEHIND <= reached.index();
            return if self.ahead { std::mem::replace(&mut self.waiting, reached) } else { reached };
        } else {
            self.learned += 1;
            self.joining = self.learned > 1;
        }
        if self.joining {
            LearningStage::FirstLetters
        } else if self.learned < self.count() {
            // It goes on where it came to while it took turns.
            std::mem::take(&mut self.waiting)
        } else {
            LearningStage::FromMemory
        }
    }

    /// The stage after `stage` was failed.
    pub fn fail(&mut self, stage: LearningStage) -> LearningStage {
        let easiest = match self.step() {
            Step::Portion(_) => LearningStage::Read,
            Step::Whole => {
                // Its windows again, rather than all of it over and over.
                self.passed = 0;
                LearningStage::FirstLetters
            }
            _ => LearningStage::ClozeMost,
        };
        stage.previous().max(easiest)
    }

    /// How much of the way to knowing the whole is done, `0.0..=1.0`.
    pub fn progress(&self, stage: LearningStage) -> f32 {
        if self.is_known() {
            return stage.progress();
        }
        let letters = LearningStage::FirstLetters.progress();
        if self.learned >= self.count() {
            let round = self.passed as f32 / (self.count() + 1) as f32;
            return letters + (1.0 - letters) * round;
        }
        let within = if self.joining { 0.0 } else { stage.progress() };
        (self.learned as f32 + within + self.waiting.progress()) / self.count() as f32 * letters
    }

    /// Such as "Part 2 of 5".
    pub fn label(&self) -> String {
        let count = self.count();
        let one = |i: usize| format!("Part {} of {count}", i + 1);
        let two = |i: usize| format!("Parts {i} and {} of {count} together", i + 1);
        match self.step() {
            Step::Whole => "All of it".into(),
            Step::Portion(i) => one(i),
            Step::WithBefore(0) => one(0),
            Step::Seam(i) | Step::WithBefore(i) => two(i),
            Step::WithAfter(i) if i + 1 < count => two(i + 1),
            Step::WithAfter(i) => one(i),
        }
    }

    /// Words from the start of the text at which the passage now practised
    /// begins and ends.
    pub fn words(&self) -> Range<usize> {
        match self.step() {
            Step::Whole => 0..self.ends[self.count() - 1],
            Step::Portion(i) | Step::WithBefore(i @ 0) => self.start(i)..self.ends[i],
            Step::Seam(i) => self.middle(i - 1)..self.middle(i),
            Step::WithBefore(i) => self.middle(i - 1)..self.ends[i],
            Step::WithAfter(i) if i + 1 < self.count() => self.start(i)..self.middle(i + 1),
            Step::WithAfter(i) => self.start(i)..self.ends[i],
        }
    }

    fn middle(&self, portion: usize) -> usize {
        let halfway = (self.start(portion) + self.ends[portion]) / 2;
        self.middles.get(portion).copied().unwrap_or(halfway)
    }

    /// Where a portion begins.
    pub fn start(&self, portion: usize) -> usize {
        portion.checked_sub(1).map_or(0, |before| self.ends[before])
    }

    /// Whether another step the same day is not too much.
    pub fn is_short_step(&self) -> bool {
        self.words().len() <= SHORT_STEP
    }

    /// The same progress in a text that was changed.
    pub fn moved_to(&self, text: &str) -> Option<Self> {
        let mut new = Self::of(text)?;
        if self.is_known() {
            new.set_known();
        } else {
            new.learned = (self.learned * new.count() / self.count()).min(new.count() - 1);
            new.joining = self.joining && new.learned > 1;
            new.ahead = self.ahead && new.learned + 1 < new.count();
            new.waiting = self.waiting;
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

/// The best pause near the middle of each portion, in words from the start.
fn middles(text: &str, ends: &[usize]) -> Vec<usize> {
    let (_, breaks) = pauses(text);
    let mut start = 0;
    ends.iter()
        .map(|&end| {
            let from = std::mem::replace(&mut start, end);
            let halfway = (from + end) / 2;
            let cost = |&(at, cost): &(usize, f32)| at.abs_diff(halfway) as f32 / 4.0 + cost;
            (breaks.iter().filter(|(at, _)| (from + 1..end).contains(at)))
                .min_by(|a, b| cost(a).total_cmp(&cost(b)))
                .map_or(halfway, |&(at, _)| at)
        })
        .collect()
}

/// The number of words, and where a text pauses between them at what cost.
fn pauses(text: &str) -> (usize, Vec<(usize, f32)>) {
    let mut words = 0;
    let mut after = String::new();
    let mut breaks: Vec<(usize, f32)> = Vec::new();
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
    (words, breaks)
}

/// Where the portions of a text end, in words: only at its pauses, at sentences
/// rather than commas, and all of about the same length.
fn cut(text: &str) -> Vec<usize> {
    let (words, mut breaks) = pauses(text);
    if words <= LONG {
        return vec![words];
    }
    breaks.insert(0, (0, 0.0));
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

    /// Every step up to knowing the whole, all passed: label and words.
    fn steps(portions: &mut Portions) -> Vec<(String, Range<usize>)> {
        let mut stage = LearningStage::PhraseOrder;
        let mut steps = vec![(portions.label(), portions.words())];
        let mut progress = portions.progress(stage);
        while !portions.is_known() {
            let before = portions.clone();
            stage = portions.pass(stage).max(LearningStage::PhraseOrder);
            if *portions != before && !portions.is_known() {
                steps.push((portions.label(), portions.words()));
            }
            assert!(portions.progress(stage) >= progress);
            progress = portions.progress(stage);
        }
        assert_eq!((stage, progress), (LearningStage::FromMemory, 1.0));
        steps
    }

    fn sixths() -> Portions {
        Portions {
            ends: (1..=6).map(|i| i * 30).collect(),
            middles: (0..6).map(|i| i * 30 + 15).collect(),
            learned: 0,
            joining: false,
            passed: 0,
            ahead: false,
            waiting: LearningStage::Read,
        }
    }

    #[test]
    fn portions_are_learned_joined_and_the_whole_comes_once_at_the_end() {
        let mut portions = sixths();
        let steps = steps(&mut portions);
        let labels: Vec<&str> = steps.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(
            labels[..14],
            [
                "Part 1 of 6",
                "Part 2 of 6",
                "Part 1 of 6",
                "Part 2 of 6",
                "Part 1 of 6",
                "Part 2 of 6",
                "Part 3 of 6",
                "Part 2 of 6",
                "Parts 1 and 2 of 6 together",
                "Part 3 of 6",
                "Part 4 of 6",
                "Part 3 of 6",
                "Part 4 of 6",
                "Part 3 of 6",
            ]
        );
        assert_eq!(steps[8].1, 15..45, "from the middle of one to the middle of the next");
        let windows = labels.iter().filter(|l| l.ends_with("together")).count();
        assert_eq!(windows, 5 + 5);
        assert_eq!(labels.iter().position(|l| *l == "All of it"), Some(labels.len() - 1));

        // Reviews never ask for all of it again, but between them for every
        // word and every seam.
        let mut seen = vec![0; 180];
        for _ in 0..12 {
            assert!(portions.is_short_step() && portions.label() != "All of it");
            portions.words().for_each(|word| seen[word] += 1);
            assert_eq!(portions.pass(LearningStage::FromMemory), LearningStage::FromMemory);
        }
        assert!(seen.iter().all(|times| *times >= 2), "{seen:?}");
    }

    #[test]
    fn the_next_portion_takes_turns_and_goes_on_from_there() {
        use LearningStage::*;
        let mut portions = sixths();
        let mut stage = LearningStage::from_index(1);
        let mut order = Vec::new();
        while portions.learned < 2 {
            order.push((portions.words().start / 30 + 1, stage.index()));
            stage = portions.pass(stage).max(LearningStage::from_index(1));
        }
        assert_eq!(
            order,
            [(1, 1), (1, 2), (2, 1), (1, 3), (2, 2), (1, 4), (2, 3), (3, 1), (2, 4)],
            "portion and stage"
        );
        assert!(portions.joining && portions.waiting.index() == 2, "the third waits for the seam");
        assert_eq!(portions.pass(stage).index(), 2);
        assert_eq!((portions.label().as_str(), portions.waiting), ("Part 3 of 6", Read));

        // A portion that is missed keeps its turn, and the other its stage.
        let mut portions = sixths();
        let next = portions.pass(LearningStage::from_index(2));
        assert_eq!((next, portions.ahead, portions.waiting), (Read, true, ClozeMost));
        assert_eq!(portions.fail(LearningStage::from_index(1)), Read);
        assert_eq!((portions.label().as_str(), portions.waiting), ("Part 2 of 6", ClozeMost));
        // Nothing comes after the last one.
        let mut last = Portions { learned: 5, ..sixths() };
        assert_eq!((last.pass(ClozeMost), last.ahead), (FirstLetters, false));
    }

    #[test]
    fn every_seam_lies_inside_a_window() {
        for prayer in builtin_prayers() {
            let Some(mut portions) = Portions::of(prayer.text) else {
                continue;
            };
            let ends = portions.ends.clone();
            let steps = steps(&mut portions);
            let (_, windows) = steps.split_last().unwrap();
            for end in &ends[..ends.len() - 1] {
                let around = |r: &Range<usize>| r.start + 5 <= *end && end + 5 <= r.end;
                let times = windows.iter().filter(|(_, words)| around(words)).count();
                assert!(times >= 2, "{} at {end}: {times}", prayer.id);
            }
            assert!(windows.iter().all(|(_, words)| words.len() <= SHORT_STEP), "{}", prayer.id);
        }
    }

    #[test]
    fn failing_the_whole_goes_back_to_its_windows() {
        let mut portions = sixths();
        (portions.learned, portions.passed) = (6, 6);
        assert_eq!(portions.label(), "All of it");
        assert_eq!(portions.fail(LearningStage::FromMemory), LearningStage::FirstLetters);
        assert_eq!(portions.label(), "Part 1 of 6");
        assert_eq!(portions.fail(LearningStage::ClozeMost), LearningStage::ClozeMost);
    }

    #[test]
    fn a_changed_text_keeps_the_progress() {
        let text = |n: usize| vec!["And so it was, and so it is today."; n].join(" ");
        let mut half = Portions::of(&text(20)).unwrap();
        half.learned = half.count() / 2;
        let moved = half.moved_to(&text(30)).unwrap();
        assert!(moved.learned > half.learned && moved.learned < moved.count());
        half.set_known();
        assert!(half.moved_to(&text(30)).unwrap().is_known());
        assert_eq!(half.moved_to("Short now."), None);
    }
}
