//! SM-2 inspired spaced repetition, daily interleaved session planning,
//! freeplay practice, and daily streak tracking.

use super::{LearningStage, MemoryItem, MemoryItemKey, MemoryKind, normalize_language};
use crate::models::LanguageCode;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// Lowest ease factor allowed (as in classic SM-2).
pub const MIN_EASE: f32 = 1.3;
/// Starting ease factor for new items.
pub const DEFAULT_EASE: f32 = 2.5;
/// Highest ease factor allowed, to keep intervals sane.
pub const MAX_EASE: f32 = 3.2;
/// Interval (days) at which a passage counts as fully mastered.
const MASTERY_INTERVAL_SATURATION: f32 = 21.0;
/// How soon a lapsed item comes back.
const RELEARN_DELAY_MINUTES: i64 = 10;
/// How soon something comes back the next day: a little earlier than the day
/// before, so that it is waiting then too.
const NEXT_DAY_HOURS: i64 = 20;
/// Length of a daily session on a day when nothing is due.
const NOTHING_DUE: usize = 5;
/// While something is still being learned, one question in this many is a review.
const REVIEW_EVERY: usize = 4;

/// How well an item was known, judged from the answers given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewRating {
    Again,
    Hard,
    Good,
    Easy,
}

impl ReviewRating {
    pub const ALL: [ReviewRating; 4] = [
        ReviewRating::Again,
        ReviewRating::Hard,
        ReviewRating::Good,
        ReviewRating::Easy,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ReviewRating::Again => "Again",
            ReviewRating::Hard => "Hard",
            ReviewRating::Good => "Good",
            ReviewRating::Easy => "Easy",
        }
    }

    /// The rating for the share of an exercise that was right, `0.0..=1.0`.
    pub fn from_accuracy(accuracy: f32) -> Self {
        match accuracy {
            a if a >= 0.97 => ReviewRating::Easy,
            a if a >= 0.85 => ReviewRating::Good,
            a if a >= 0.6 => ReviewRating::Hard,
            _ => ReviewRating::Again,
        }
    }
}

/// Spaced-repetition state for a single item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewState {
    pub ease_factor: f32,
    pub interval_days: u32,
    pub repetitions: u32,
    pub lapses: u32,
    pub due_at: DateTime<Utc>,
    #[serde(default)]
    pub last_reviewed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub current_stage: LearningStage,
    /// `0.0..=1.0`
    #[serde(default)]
    pub mastery_score: f32,
    #[serde(default)]
    pub total_reviews: u32,
}

impl ReviewState {
    /// A brand new item, due immediately.
    pub fn new(now: DateTime<Utc>) -> Self {
        Self {
            ease_factor: DEFAULT_EASE,
            interval_days: 0,
            repetitions: 0,
            lapses: 0,
            due_at: now,
            last_reviewed_at: None,
            current_stage: LearningStage::Read,
            mastery_score: 0.0,
            total_reviews: 0,
        }
    }

    pub fn is_due(&self, now: DateTime<Utc>) -> bool {
        self.due_at <= now
    }

    pub fn is_new(&self) -> bool {
        self.total_reviews == 0
    }

    /// Apply a full spaced-repetition review (SM-2 inspired).
    ///
    /// Up to By heart an item comes back every day, and nothing but the stage
    /// moves. From then on:
    ///
    /// * `Again` records a lapse, lowers ease, drops one stage and brings the
    ///   item back in a few minutes.
    /// * `Hard` lowers ease slightly and grows the interval gently.
    /// * `Good` grows the interval by the ease factor.
    /// * `Easy` raises ease and grows the interval faster.
    pub fn apply(&mut self, rating: ReviewRating, now: DateTime<Utc>) {
        let prev = self.interval_days;
        let learning = self.current_stage < LearningStage::FromMemory;
        let grown = |by: f32, least: u32| ((prev as f32 * by).round() as u32).max(prev + least);
        if !learning {
            self.ease_factor = match rating {
                ReviewRating::Again => self.ease_factor - 0.2,
                ReviewRating::Hard => self.ease_factor - 0.15,
                ReviewRating::Good => self.ease_factor,
                ReviewRating::Easy => self.ease_factor + 0.15,
            }
            .clamp(MIN_EASE, MAX_EASE);
        }
        self.interval_days = match rating {
            ReviewRating::Again => 0,
            _ if learning || prev == 0 => prev.max(1),
            ReviewRating::Hard => grown(1.2, 1),
            ReviewRating::Good if prev == 1 => 3,
            ReviewRating::Good => grown(self.ease_factor, 1),
            ReviewRating::Easy if prev == 1 => 5,
            ReviewRating::Easy => grown(self.ease_factor * 1.3, 2),
        };
        match rating {
            ReviewRating::Again => {
                self.repetitions = 0;
                self.lapses += u32::from(!learning);
                self.current_stage = self.current_stage.previous();
            }
            ReviewRating::Hard => self.repetitions += 1,
            ReviewRating::Good | ReviewRating::Easy => {
                self.repetitions += 1;
                self.current_stage = self.current_stage.next();
            }
        }
        self.due_at = now
            + match self.interval_days {
                0 => Duration::minutes(RELEARN_DELAY_MINUTES),
                1 => Duration::hours(NEXT_DAY_HOURS),
                days => Duration::days(i64::from(days)),
            };
        self.last_reviewed_at = Some(now);
        self.total_reviews += 1;
        self.recompute_mastery();
    }

    /// Practice outside the schedule (freeplay). Stage and mastery move, but
    /// the due date is only rescheduled when the item was actually due.
    pub fn apply_practice(&mut self, rating: ReviewRating, now: DateTime<Utc>) {
        if self.is_due(now) {
            self.apply(rating, now);
            return;
        }
        match rating {
            ReviewRating::Again => self.current_stage = self.current_stage.previous(),
            ReviewRating::Hard => {}
            ReviewRating::Good | ReviewRating::Easy => {
                self.current_stage = self.current_stage.next()
            }
        }
        self.last_reviewed_at = Some(now);
        self.total_reviews += 1;
        self.recompute_mastery();
    }

    /// Counts an exercise in a long text learned in portions, which comes back
    /// every day until it is known as a whole. `progress` is that of the whole.
    pub fn learn(
        &mut self,
        next: LearningStage,
        progress: f32,
        rating: ReviewRating,
        due: bool,
        now: DateTime<Utc>,
    ) {
        self.current_stage = next;
        if due {
            let again = rating == ReviewRating::Again;
            self.interval_days = u32::from(!again);
            self.due_at = now
                + if again {
                    Duration::minutes(RELEARN_DELAY_MINUTES)
                } else {
                    Duration::hours(NEXT_DAY_HOURS)
                };
        }
        self.last_reviewed_at = Some(now);
        self.total_reviews += 1;
        self.set_mastery(progress);
    }

    pub fn recompute_mastery(&mut self) {
        self.set_mastery(self.current_stage.progress());
    }

    /// Mastery blends stage progress with retention strength (interval length),
    /// minus a small penalty for lapses, which fades as the interval grows.
    pub(super) fn set_mastery(&mut self, stage: f32) {
        let retention = ((1.0 + self.interval_days as f32).ln()
            / (1.0 + MASTERY_INTERVAL_SATURATION).ln())
        .min(1.0);
        let penalty = (self.lapses as f32 * 0.04).min(0.2) * (1.0 - retention);
        self.mastery_score = (0.6 * stage + 0.4 * retention - penalty).clamp(0.0, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Session planning
// ---------------------------------------------------------------------------

/// Builds interleaved review queues.
pub struct SessionPlanner;

impl SessionPlanner {
    /// The daily queue, at most `max_items` long: first of all what is still
    /// being learned. Between it stand a few reviews of what is known, at most
    /// about one question in four; the others wait until nothing being learned
    /// is due. On a day when nothing at all is due, a few items are gone over.
    ///
    /// Neighbours differ in book or prayer, language and kind as much as
    /// possible.
    pub fn build_daily_interleaved(
        items: &[MemoryItem],
        now: DateTime<Utc>,
        max_items: usize,
    ) -> Vec<MemoryItemKey> {
        let any_due = items.iter().any(|i| i.is_due(now));
        let (mut learning, mut known): (Vec<&MemoryItem>, Vec<&MemoryItem>) = items
            .iter()
            .filter(|i| !any_due || i.is_due(now))
            .partition(|i| i.is_learning());
        let mut room = max_items;
        if any_due {
            let by_date = |a: &&MemoryItem, b: &&MemoryItem| {
                // What was begun goes on before something new is.
                (a.review.is_new().cmp(&b.review.is_new()))
                    .then(a.review.due_at.cmp(&b.review.due_at))
                    .then(a.created_at.cmp(&b.created_at))
                    .then_with(|| a.key.storage_id().cmp(&b.key.storage_id()))
            };
            learning.sort_by(by_date);
            known.sort_by(by_date);
        } else {
            room = room.min(NOTHING_DUE);
            most_neglected_first(&mut learning, now);
            most_neglected_first(&mut known, now);
        }
        if !learning.is_empty() {
            // Short sessions take turns: with one place, every fourth day.
            let day = now.num_days_from_ce() as usize;
            let share = (day + 1) * room / REVIEW_EVERY - day * room / REVIEW_EVERY;
            // What is learned comes up twice in a session.
            known.truncate(share.min((2 * learning.len()).div_ceil(REVIEW_EVERY - 1)));
        }
        known.truncate(room);
        learning.truncate(room - known.len());
        Self::spread(learning, known)
    }

    /// The free practice queue: everything still being learned, the longest
    /// unseen first, and one review after every three of them. Only reviews
    /// once everything is known.
    pub fn build_freeplay(
        items: &[MemoryItem],
        filter: &FreeplayFilter,
        now: DateTime<Utc>,
    ) -> Vec<MemoryItemKey> {
        let (mut learning, mut known): (Vec<&MemoryItem>, Vec<&MemoryItem>) = items
            .iter()
            .filter(|i| filter.matches(i))
            .partition(|i| i.is_learning());
        learning.sort_by(|a, b| {
            (a.review.last_reviewed_at.cmp(&b.review.last_reviewed_at))
                .then(a.created_at.cmp(&b.created_at))
                .then_with(|| a.key.storage_id().cmp(&b.key.storage_id()))
        });
        most_neglected_first(&mut known, now);
        if !learning.is_empty() && !known.is_empty() {
            // One or two alone come up several times for each review.
            let turns = learning.len().max(REVIEW_EVERY - 1);
            known.truncate(turns / (REVIEW_EVERY - 1));
            learning = learning.iter().copied().cycle().take(turns).collect();
        }
        let base = Self::spread(learning, known);
        match filter.count {
            Some(n) if !base.is_empty() => base.iter().cycle().take(n).cloned().collect(),
            _ => base,
        }
    }

    /// Both lists in one queue, each spread evenly over it.
    fn spread(first: Vec<&MemoryItem>, second: Vec<&MemoryItem>) -> Vec<MemoryItemKey> {
        // Halfway through each share of the queue.
        let place = |i: usize, of: usize| (2 * i + 1) as f32 / (2 * of) as f32;
        let mut order: Vec<(f32, bool)> = (0..first.len())
            .map(|i| (place(i, first.len()), false))
            .chain((0..second.len()).map(|i| (place(i, second.len()), true)))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Self::merge(first, second, order.into_iter().map(|(_, is_second)| is_second))
    }

    /// Takes from the second list where `order` says so, otherwise from the
    /// first: each time the item least like the one before. Ties go to the most
    /// crowded group (so that no group is stranded at the end), then to the
    /// order given.
    fn merge<'a>(
        mut first: Vec<&'a MemoryItem>,
        mut second: Vec<&'a MemoryItem>,
        order: impl Iterator<Item = bool>,
    ) -> Vec<MemoryItemKey> {
        let mut out: Vec<MemoryItemKey> = Vec::with_capacity(first.len() + second.len());
        for from_second in order {
            let pool = if from_second { &mut second } else { &mut first };
            let mut group_counts: HashMap<String, usize> = HashMap::new();
            let mut lang_counts: HashMap<&LanguageCode, usize> = HashMap::new();
            for item in pool.iter() {
                *group_counts.entry(item.key.group()).or_default() += 1;
                *lang_counts.entry(&item.key.language).or_default() += 1;
            }
            let prev = out.last();
            let best = pool
                .iter()
                .enumerate()
                .min_by_key(|(order, item)| {
                    (
                        prev.map_or(0, |p| similarity_penalty(p, &item.key)),
                        Reverse(group_counts[&item.key.group()]),
                        Reverse(lang_counts[&item.key.language]),
                        *order,
                    )
                })
                .map(|(idx, _)| idx);
            if let Some(best) = best {
                out.push(pool.remove(best).key.clone());
            }
        }
        out
    }
}

/// Learned items in the order they deserve another look: first those not seen
/// for half a day, by how long ago that was and how weak they are, then the
/// ones just practised.
fn most_neglected_first(items: &mut [&MemoryItem], now: DateTime<Utc>) {
    let days_unseen = |i: &MemoryItem| {
        i.review.last_reviewed_at.map_or(f32::MAX / 8.0, |seen| {
            ((now - seen).num_minutes() as f32 / 1440.0).max(0.0)
        })
    };
    let rank = |i: &MemoryItem| {
        let days = days_unseen(i);
        let neglect = days * (1.0 + 2.0 * (1.0 - i.review.mastery_score));
        (days < 0.5, if days < 0.5 { -days } else { -neglect })
    };
    items.sort_by(|a, b| {
        let ((a_recent, a_rank), (b_recent, b_rank)) = (rank(a), rank(b));
        (a_recent.cmp(&b_recent))
            .then(a_rank.total_cmp(&b_rank))
            .then(a.review.mastery_score.total_cmp(&b.review.mastery_score))
            .then_with(|| a.key.storage_id().cmp(&b.key.storage_id()))
    });
}

/// How similar two consecutive items are; higher means worse interleaving.
pub fn similarity_penalty(a: &MemoryItemKey, b: &MemoryItemKey) -> u32 {
    let mut penalty = 0;
    if a.group() == b.group() {
        penalty += 4;
    }
    if a.language == b.language {
        penalty += 2;
    }
    if a.kind == b.kind {
        penalty += 1;
    }
    penalty
}

// ---------------------------------------------------------------------------
// Streak
// ---------------------------------------------------------------------------

/// Tracks consecutive days on which the daily session was completed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyStreak {
    pub current: u32,
    pub longest: u32,
    pub last_completed: Option<NaiveDate>,
}

impl DailyStreak {
    /// Record completion of the daily session on `today`. Idempotent per day.
    pub fn record_completion(&mut self, today: NaiveDate) {
        match self.last_completed {
            Some(last) if last == today => return,
            Some(last) if last.succ_opt() == Some(today) => self.current += 1,
            Some(last) if last > today => return,
            _ => self.current = 1,
        }
        self.last_completed = Some(today);
        self.longest = self.longest.max(self.current);
    }

    pub fn completed_on(&self, day: NaiveDate) -> bool {
        self.last_completed == Some(day)
    }

    /// The streak as it should be displayed on `today`: it survives until the
    /// end of the day after the last completion, then resets to zero.
    pub fn current_as_of(&self, today: NaiveDate) -> u32 {
        match self.last_completed {
            Some(last) if last == today || last.succ_opt() == Some(today) => self.current,
            _ => 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Active session
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionMode {
    DailyInterleaved,
    Freeplay,
}

impl SessionMode {
    pub fn label(&self) -> &'static str {
        match self {
            SessionMode::DailyInterleaved => "Daily Interleaved",
            SessionMode::Freeplay => "Freeplay",
        }
    }
}

/// Which items freeplay draws from. `count: None` means endless.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FreeplayFilter {
    pub kind: Option<MemoryKind>,
    pub language: Option<LanguageCode>,
    pub stage: Option<LearningStage>,
    pub count: Option<usize>,
    /// Only this one.
    #[serde(default)]
    pub only: Option<MemoryItemKey>,
}

impl FreeplayFilter {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn only(key: MemoryItemKey) -> Self {
        Self { only: Some(key), ..Self::default() }
    }

    pub fn matches(&self, item: &MemoryItem) -> bool {
        self.only.as_ref().is_none_or(|k| item.key == *k)
            && self.kind.is_none_or(|k| item.key.kind == k)
            && self
                .language
                .as_ref()
                .is_none_or(|l| item.key.language == normalize_language(l))
            && self.stage.is_none_or(|s| item.review.current_stage == s)
    }
}

/// What happened after recording a review.
#[derive(Debug, Clone, PartialEq)]
pub enum ReviewOutcome {
    /// More items remain; this is the next one.
    Next(MemoryItemKey),
    /// The daily queue is finished; freeplay is now offered.
    DailyComplete { reviewed: usize, streak: u32 },
    /// A fixed-count freeplay session (or an empty pool) finished.
    FreeplayComplete { reviewed: usize },
    /// There was no current item to review.
    NoActiveItem,
}

/// End-of-session summary numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SessionSummary {
    pub reviewed: usize,
    pub again_count: usize,
    pub mastery_delta: f32,
}

/// A running practice session.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveSession {
    pub mode: SessionMode,
    pub queue: Vec<MemoryItemKey>,
    pub position: usize,
    pub reviewed: Vec<(MemoryItemKey, ReviewRating)>,
    pub freeplay_filter: FreeplayFilter,
    /// Set once the daily queue is exhausted.
    pub daily_complete: bool,
    /// Set when the UI should offer a transition into freeplay.
    pub freeplay_offered: bool,
    pub mastery_delta: f32,
    pub started_at: DateTime<Utc>,
    requeued: Vec<MemoryItemKey>,
}

impl ActiveSession {
    /// Start today's session: what is being learned with a few reviews. An
    /// empty queue (nothing in the deck) immediately offers freeplay.
    pub fn daily(items: &[MemoryItem], now: DateTime<Utc>, max_items: usize) -> Self {
        let queue = SessionPlanner::build_daily_interleaved(items, now, max_items);
        let empty = queue.is_empty();
        Self {
            mode: SessionMode::DailyInterleaved,
            queue,
            position: 0,
            reviewed: Vec::new(),
            freeplay_filter: FreeplayFilter::default(),
            daily_complete: empty,
            freeplay_offered: empty,
            mastery_delta: 0.0,
            started_at: now,
            requeued: Vec::new(),
        }
    }

    /// Start freeplay directly.
    pub fn freeplay(items: &[MemoryItem], filter: FreeplayFilter, now: DateTime<Utc>) -> Self {
        let queue = SessionPlanner::build_freeplay(items, &filter, now);
        Self {
            mode: SessionMode::Freeplay,
            queue,
            position: 0,
            reviewed: Vec::new(),
            freeplay_filter: filter,
            daily_complete: false,
            freeplay_offered: false,
            mastery_delta: 0.0,
            started_at: now,
            requeued: Vec::new(),
        }
    }

    /// Switch a (completed) daily session into freeplay, keeping history.
    pub fn transition_to_freeplay(
        &mut self,
        items: &[MemoryItem],
        filter: FreeplayFilter,
        now: DateTime<Utc>,
    ) {
        self.mode = SessionMode::Freeplay;
        self.queue = SessionPlanner::build_freeplay(items, &filter, now);
        self.position = 0;
        self.freeplay_filter = filter;
        self.freeplay_offered = false;
        self.requeued.clear();
    }

    pub fn current(&self) -> Option<&MemoryItemKey> {
        self.queue.get(self.position)
    }

    pub fn is_endless(&self) -> bool {
        self.mode == SessionMode::Freeplay && self.freeplay_filter.count.is_none()
    }

    pub fn is_finished(&self) -> bool {
        self.current().is_none()
    }

    /// `(completed, total)` for the progress pill, e.g. `3/8`. `total` is
    /// `None` for endless freeplay.
    pub fn progress(&self) -> (usize, Option<usize>) {
        let total = if self.is_endless() {
            None
        } else {
            Some(self.queue.len())
        };
        (self.position.min(self.queue.len()), total)
    }

    pub fn progress_fraction(&self) -> f32 {
        match self.progress() {
            (_, None) | (_, Some(0)) => 0.0,
            (done, Some(total)) => done as f32 / total as f32,
        }
    }

    /// Items practised so far; one that came back counts once.
    pub fn distinct_reviewed(&self) -> usize {
        self.reviewed.iter().map(|(key, _)| key).collect::<HashSet<_>>().len()
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            reviewed: self.distinct_reviewed(),
            again_count: self
                .reviewed
                .iter()
                .filter(|(_, r)| *r == ReviewRating::Again)
                .count(),
            mastery_delta: self.mastery_delta,
        }
    }

    /// Record how the current item went in an exercise of the given stage,
    /// update its schedule, and advance. Items that are not due keep their date.
    ///
    /// In daily mode an `Again` re-queues the item once a few positions later, and
    /// so does the first of two steps in something being learned;
    /// finishing the queue records the streak and offers freeplay. Endless
    /// freeplay rebuilds its queue whenever it runs dry. Practice of a single
    /// item goes on with it until it was said by heart.
    pub fn record_review(
        &mut self,
        items: &mut [MemoryItem],
        practised: LearningStage,
        rating: ReviewRating,
        now: DateTime<Utc>,
        streak: &mut DailyStreak,
    ) -> ReviewOutcome {
        let Some(key) = self.current().cloned() else {
            return ReviewOutcome::NoActiveItem;
        };
        let mut goes_on = false;
        // Whether a single passage was just said by heart, which ends its practice.
        let mut said = false;
        if let Some(item) = items.iter_mut().find(|i| i.key == key) {
            let before = item.review.mastery_score;
            let may_go_on = item.is_due(now) && item.is_short_step();
            // An item missed earlier in this session is relearned right away.
            let relearning = self.mode == SessionMode::DailyInterleaved
                && item.review.interval_days == 0
                && self.requeued.contains(&key);
            item.record(practised, rating, now, relearning);
            goes_on = may_go_on
                && matches!(rating, ReviewRating::Good | ReviewRating::Easy)
                && item.is_short_step();
            said = self.freeplay_filter.only.is_some()
                && item.portions.is_none()
                && practised == LearningStage::FromMemory
                && matches!(rating, ReviewRating::Good | ReviewRating::Easy);
            self.mastery_delta += item.review.mastery_score - before;
        }
        self.reviewed.push((key.clone(), rating));
        self.position += 1;

        if self.mode == SessionMode::DailyInterleaved
            && (rating == ReviewRating::Again || goes_on)
            && !self.requeued.contains(&key)
        {
            let insert_at = (self.position + 3).min(self.queue.len());
            self.queue.insert(insert_at, key.clone());
            self.requeued.push(key);
        }

        if let Some(next) = self.current() {
            return ReviewOutcome::Next(next.clone());
        }

        match self.mode {
            SessionMode::DailyInterleaved => {
                self.daily_complete = true;
                self.freeplay_offered = true;
                streak.record_completion(now.date_naive());
                ReviewOutcome::DailyComplete {
                    reviewed: self.distinct_reviewed(),
                    streak: streak.current,
                }
            }
            SessionMode::Freeplay if self.is_endless() && !said => {
                let mut queue = SessionPlanner::build_freeplay(items, &self.freeplay_filter, now);
                // Avoid repeating the item just practiced when possible.
                if queue.len() > 1 && queue.first() == self.reviewed.last().map(|(k, _)| k) {
                    queue.rotate_left(1);
                }
                self.queue = queue;
                self.position = 0;
                match self.current() {
                    Some(next) => ReviewOutcome::Next(next.clone()),
                    None => ReviewOutcome::FreeplayComplete {
                        reviewed: self.distinct_reviewed(),
                    },
                }
            }
            SessionMode::Freeplay => ReviewOutcome::FreeplayComplete {
                reviewed: self.distinct_reviewed(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::{Deck, add_prayer_to_deck, add_verse_to_deck};
    use crate::models::PassageRef;
    use chrono::TimeZone;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap()
    }

    fn verse(deck: &mut Deck, book: &str, ch: u16, v: u16, lang: LanguageCode) {
        let r = PassageRef::verse(book, ch, v);
        add_verse_to_deck(
            deck,
            &r,
            format!("{book} {ch}:{v}"),
            "BSB",
            &lang,
            format!("Sample text for {book} {ch}:{v} to memorize today"),
            t0(),
        )
        .unwrap();
    }

    /// Known by heart, said once and due again the next day.
    fn by_heart() -> ReviewState {
        let mut s = ReviewState::new(t0());
        while s.current_stage < LearningStage::FromMemory {
            s.apply(ReviewRating::Good, t0());
        }
        s
    }

    #[test]
    fn learning_comes_back_daily_and_reviews_ever_later() {
        let mut s = ReviewState::new(t0());
        assert!(s.is_due(t0()));
        for stage in &LearningStage::ALL[1..] {
            s.apply(ReviewRating::Good, t0());
            assert_eq!((s.current_stage, s.interval_days), (*stage, 1));
            assert_eq!(s.due_at, t0() + Duration::hours(NEXT_DAY_HOURS));
        }
        let mut intervals = Vec::new();
        for _ in 0..3 {
            s.apply(ReviewRating::Good, t0());
            intervals.push(s.interval_days);
        }
        assert_eq!(intervals, [3, 8, 20]);
        assert_eq!(s.due_at, t0() + Duration::days(20));
        assert!((s.ease_factor - DEFAULT_EASE).abs() < 1e-6);
    }

    #[test]
    fn forgetting_lapses_and_mistakes_while_learning_do_not() {
        let mut s = ReviewState::new(t0());
        s.apply(ReviewRating::Good, t0());
        s.apply(ReviewRating::Again, t0());
        assert_eq!((s.lapses, s.ease_factor, s.interval_days), (0, DEFAULT_EASE, 0));
        assert_eq!(s.current_stage, LearningStage::Read);

        let mut s = by_heart();
        let before = s.mastery_score;
        s.apply(ReviewRating::Again, t0());
        assert_eq!((s.lapses, s.repetitions, s.interval_days), (1, 0, 0));
        assert_eq!(s.current_stage, LearningStage::FirstLetters);
        assert!((s.ease_factor - 2.3).abs() < 1e-6);
        assert_eq!(s.due_at, t0() + Duration::minutes(10));
        assert!(s.mastery_score < before);
        // Learned again, it is not held against anyone for good.
        for _ in 0..6 {
            s.apply(ReviewRating::Good, t0());
        }
        assert_eq!(s.mastery_score, 1.0);
        for _ in 0..40 {
            s.apply(ReviewRating::Again, t0());
            s.current_stage = LearningStage::FromMemory;
        }
        assert!((s.ease_factor - MIN_EASE).abs() < 1e-6 && s.mastery_score >= 0.0);
    }

    #[test]
    fn hard_and_easy_reviews() {
        let mut hard = by_heart();
        hard.apply(ReviewRating::Hard, t0());
        assert_eq!((hard.interval_days, hard.current_stage), (2, LearningStage::FromMemory));
        assert!((hard.ease_factor - 2.35).abs() < 1e-6);
        let mut easy = by_heart();
        easy.apply(ReviewRating::Easy, t0());
        assert_eq!(easy.interval_days, 5);
        assert!((easy.ease_factor - 2.65).abs() < 1e-6);
        easy.apply(ReviewRating::Easy, t0());
        assert!((15..25).contains(&easy.interval_days));
        assert!(easy.ease_factor <= MAX_EASE);
    }

    #[test]
    fn a_verse_is_mastered_within_a_month() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        let mut streak = DailyStreak::default();
        let (mut asked, mut by_heart, mut mastered) = (0, None, None);
        for day in 0..60 {
            let now = t0() + Duration::days(day);
            if !deck.items[0].is_due(now) {
                continue;
            }
            let mut session = ActiveSession::daily(&deck.items, now, 12);
            while session.current().is_some() {
                let stage = deck.items[0].stage().max(LearningStage::PhraseOrder);
                session.record_review(&mut deck.items, stage, ReviewRating::Good, now, &mut streak);
                asked += 1;
            }
            if deck.items[0].review.interval_days > 1 {
                by_heart.get_or_insert(day);
            }
            if deck.items[0].review.mastery_score >= 0.98 {
                mastered = Some(day);
                break;
            }
        }
        assert_eq!(by_heart, Some(2), "said by heart on the third day");
        assert!(mastered.is_some_and(|day| day <= 14), "{mastered:?}");
        assert!(asked <= 8, "{asked} questions");
    }

    #[test]
    fn mastery_reaches_high_values_with_long_streaks() {
        let mut s = ReviewState::new(t0());
        let mut now = t0();
        for _ in 0..10 {
            s.apply(ReviewRating::Easy, now);
            now = s.due_at;
        }
        assert_eq!(s.current_stage, LearningStage::FromMemory);
        assert!((s.mastery_score - 1.0).abs() < 1e-6);
    }

    #[test]
    fn daily_interleaving_avoids_back_to_back_similar_items() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        verse(&mut deck, "JHN", 1, 1, LanguageCode::english());
        verse(&mut deck, "JHN", 14, 6, LanguageCode::english());
        verse(&mut deck, "ROM", 8, 28, LanguageCode::english());
        verse(&mut deck, "PSA", 46, 10, LanguageCode::german());
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), t0()).unwrap();
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::english(), t0()).unwrap();
        add_prayer_to_deck(&mut deck, "glory-be", &LanguageCode::german(), t0()).unwrap();

        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 50);
        assert_eq!(queue.len(), 8);
        for pair in queue.windows(2) {
            assert_ne!(pair[0].group(), pair[1].group(), "same group back-to-back: {pair:?}");
        }
        // Distinct languages of the same prayer never adjacent.
        let same_lang_pairs = queue
            .windows(2)
            .filter(|p| p[0].language == p[1].language)
            .count();
        assert!(same_lang_pairs <= 2, "too many same-language pairs: {queue:?}");

        // Deterministic.
        assert_eq!(
            queue,
            SessionPlanner::build_daily_interleaved(&deck.items, t0(), 50)
        );

        // Respects max_items.
        assert_eq!(
            SessionPlanner::build_daily_interleaved(&deck.items, t0(), 3).len(),
            3
        );
        deck.items[0].review.apply(ReviewRating::Good, t0());
        let q = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 50);
        assert_eq!(q.len(), 7, "what is not due waits");
    }

    #[test]
    fn daily_session_completes_records_streak_and_transitions_to_freeplay() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), t0()).unwrap();
        let mut streak = DailyStreak::default();

        let mut session = ActiveSession::daily(&deck.items, t0(), 10);
        assert_eq!(session.mode, SessionMode::DailyInterleaved);
        assert_eq!(session.progress(), (0, Some(2)));
        assert!(!session.freeplay_offered);

        // Each comes up a second time, for its next step.
        for _ in 0..3 {
            let out = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Good, t0(), &mut streak);
            assert!(matches!(out, ReviewOutcome::Next(_)));
        }
        let out = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Good, t0(), &mut streak);
        assert_eq!(
            out,
            ReviewOutcome::DailyComplete {
                reviewed: 2,
                streak: 1
            }
        );
        assert!(session.daily_complete && session.freeplay_offered);
        assert!(streak.completed_on(t0().date_naive()));
        assert!(session.summary().mastery_delta > 0.0);

        session.transition_to_freeplay(&deck.items, FreeplayFilter::all(), t0());
        assert_eq!(session.mode, SessionMode::Freeplay);
        assert!(session.is_endless());
        assert!(session.current().is_some());
        // Endless freeplay keeps going.
        for _ in 0..5 {
            let out =
                session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Good, t0(), &mut streak);
            assert!(matches!(out, ReviewOutcome::Next(_)));
        }
        // Freeplay doesn't touch the streak or the (not yet due) schedule.
        assert_eq!(streak.current, 1);
        assert_eq!(deck.items[0].review.interval_days, 1);
    }

    #[test]
    fn daily_again_requeues_once() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        let mut streak = DailyStreak::default();
        let mut session = ActiveSession::daily(&deck.items, t0(), 10);
        let out = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Again, t0(), &mut streak);
        assert!(matches!(out, ReviewOutcome::Next(_)));
        let out = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Again, t0(), &mut streak);
        assert!(matches!(out, ReviewOutcome::DailyComplete { .. }));
        assert_eq!(session.summary().again_count, 2);
    }

    #[test]
    fn empty_daily_offers_freeplay_immediately() {
        let session = ActiveSession::daily(&[], t0(), 10);
        assert!(session.is_finished());
        assert!(session.daily_complete && session.freeplay_offered);
    }

    #[test]
    fn freeplay_filters_and_fixed_count() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), t0()).unwrap();
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::english(), t0()).unwrap();
        add_prayer_to_deck(&mut deck, "glory-be", &LanguageCode::latin(), t0()).unwrap();

        let filter = FreeplayFilter {
            kind: Some(MemoryKind::Prayer),
            language: Some(LanguageCode("la".into())),
            stage: None,
            count: Some(3),
            only: None,
        };
        let mut streak = DailyStreak::default();
        let mut session = ActiveSession::freeplay(&deck.items, filter, t0());
        assert_eq!(session.queue.len(), 3);
        assert!(session.queue.iter().all(|k| k.language == LanguageCode::latin()
            && k.kind == MemoryKind::Prayer));
        let mut last = ReviewOutcome::NoActiveItem;
        for _ in 0..3 {
            last = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Hard, t0(), &mut streak);
        }
        assert_eq!(last, ReviewOutcome::FreeplayComplete { reviewed: 2 });
        assert_eq!(streak.current, 0);

        let stage_filter = FreeplayFilter {
            stage: Some(LearningStage::FirstLetters),
            ..FreeplayFilter::default()
        };
        assert!(SessionPlanner::build_freeplay(&deck.items, &stage_filter, t0()).is_empty());
    }

    #[test]
    fn streak_counts_consecutive_days() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let mut s = DailyStreak::default();
        s.record_completion(d(1));
        s.record_completion(d(1));
        assert_eq!(s.current, 1);
        s.record_completion(d(2));
        s.record_completion(d(3));
        assert_eq!(s.current, 3);
        assert_eq!(s.current_as_of(d(4)), 3);
        assert_eq!(s.current_as_of(d(5)), 0);
        s.record_completion(d(6));
        assert_eq!(s.current, 1);
        assert_eq!(s.longest, 3);
    }

    #[test]
    fn rating_from_accuracy() {
        assert_eq!(ReviewRating::from_accuracy(1.0), ReviewRating::Easy);
        assert_eq!(ReviewRating::from_accuracy(0.9), ReviewRating::Good);
        assert_eq!(ReviewRating::from_accuracy(0.7), ReviewRating::Hard);
        assert_eq!(ReviewRating::from_accuracy(0.2), ReviewRating::Again);
    }

    /// An item known by heart, seen `days_ago` and due in 30 days.
    fn learned(deck: &mut Deck, book: &str, days_ago: i64) -> MemoryItemKey {
        verse(deck, book, 1, 1, LanguageCode::english());
        let item = deck.items.last_mut().unwrap();
        item.review.apply(ReviewRating::Good, t0() - Duration::days(days_ago));
        item.review.current_stage = LearningStage::FromMemory;
        item.review.interval_days = 30;
        item.review.due_at = t0() + Duration::days(30);
        item.review.recompute_mastery();
        item.key.clone()
    }

    #[test]
    fn reviews_are_kept_to_a_quarter_while_something_is_being_learned() {
        let mut deck = Deck::new();
        let known: Vec<_> = (["MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO"].iter())
            .map(|book| learned(&mut deck, book, 40))
            .collect();
        // What is known and not due stays away.
        for book in ["GEN", "EXO", "LEV"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12);
        assert!(queue.len() == 3 && queue.iter().all(|k| !known.contains(k)));

        for item in &mut deck.items {
            item.review.due_at = t0() - Duration::days(1);
        }
        let reviews = |deck: &Deck, day: i64, max: usize| {
            let now = t0() + Duration::days(day);
            let queue = SessionPlanner::build_daily_interleaved(&deck.items, now, max);
            let places: Vec<usize> = (0..queue.len()).filter(|&i| known.contains(&queue[i])).collect();
            (queue.len(), places)
        };
        // Three to learn come up twice each: two reviews among eight questions.
        let (len, places) = reviews(&deck, 0, 12);
        assert_eq!((len, places.len()), (5, 2));
        assert!(places[1] - places[0] > 1, "bunched: {places:?}");

        for ch in 2..20 {
            verse(&mut deck, "ISA", ch, 1, LanguageCode::english());
        }
        let (len, places) = reviews(&deck, 0, 12);
        assert_eq!((len, places.len()), (12, 3));
        // A single place goes to a review every fourth day.
        let days = (0..8).filter(|day| reviews(&deck, *day, 1).1.len() == 1).count();
        assert_eq!(days, 2);

        // Once nothing is left to learn they all come.
        deck.items.retain(|i| known.contains(&i.key));
        assert_eq!(reviews(&deck, 0, 12).1.len(), 8);
    }

    #[test]
    fn a_few_are_gone_over_when_nothing_is_due() {
        let mut deck = Deck::new();
        assert!(SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12).is_empty());
        let known: Vec<_> = (["MAT", "MRK", "LUK", "JHN", "ACT", "ROM"].iter().zip(3..))
            .map(|(book, days)| learned(&mut deck, book, days))
            .collect();
        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12);
        assert_eq!(queue.len(), NOTHING_DUE);
        assert!(!queue.contains(&known[0]), "the one seen last is left out");
        deck.get_mut(&known[0]).unwrap().review.current_stage = LearningStage::ClozeMost;
        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 1);
        assert_eq!(queue, known[..1], "what is still being learned goes first");
    }

    #[test]
    fn what_was_begun_goes_on_before_something_new() {
        let mut deck = Deck::new();
        verse(&mut deck, "GEN", 1, 1, LanguageCode::english());
        verse(&mut deck, "EXO", 1, 1, LanguageCode::english());
        let begun = deck.items[1].key.clone();
        deck.items[1].review.apply(ReviewRating::Good, t0() - Duration::days(1));
        assert_eq!(SessionPlanner::build_daily_interleaved(&deck.items, t0(), 1), [begun]);
    }

    #[test]
    fn early_reviews_leave_the_schedule_alone() {
        let mut deck = Deck::new();
        let key = learned(&mut deck, "MAT", 4);
        let before = deck.get(&key).unwrap().review.clone();
        for rating in ReviewRating::ALL {
            let mut session = ActiveSession::daily(&deck.items, t0(), 12);
            session.record_review(
                &mut deck.items,
                LearningStage::PhraseOrder,
                rating,
                t0(),
                &mut DailyStreak::default(),
            );
            let after = &deck.get(&key).unwrap().review;
            assert_eq!(after.due_at, before.due_at);
            assert_eq!(after.interval_days, before.interval_days);
            assert_eq!(after.ease_factor, before.ease_factor);
            assert_eq!(after.lapses, before.lapses);
            assert_eq!(after.last_reviewed_at, Some(t0()));
        }
    }

    #[test]
    fn a_missed_item_is_relearned_in_the_same_session() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        let mut streak = DailyStreak::default();
        let mut session = ActiveSession::daily(&deck.items, t0(), 12);
        assert_eq!(session.progress(), (0, Some(1)));
        let stage = LearningStage::PhraseOrder;
        session.record_review(&mut deck.items, stage, ReviewRating::Again, t0(), &mut streak);
        assert_eq!(session.progress(), (1, Some(2)), "it comes back once");
        assert_eq!(deck.items[0].review.current_stage, LearningStage::Read);
        let out = session.record_review(&mut deck.items, stage, ReviewRating::Good, t0(), &mut streak);
        assert_eq!(out, ReviewOutcome::DailyComplete { reviewed: 1, streak: 1 });
        assert_eq!(deck.items[0].review.due_at, t0() + Duration::hours(NEXT_DAY_HOURS));
        assert_eq!(deck.items[0].review.current_stage, LearningStage::WordStarts);
    }

    #[test]
    fn an_easier_exercise_does_not_raise_the_stage() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        for (practised, after) in [
            (LearningStage::PhraseOrder, LearningStage::WordStarts),
            (LearningStage::WordStarts, LearningStage::ClozeMost),
        ] {
            deck.items[0].review.current_stage = LearningStage::WordStarts;
            let mut session = ActiveSession::freeplay(&deck.items, FreeplayFilter::all(), t0());
            let mut streak = DailyStreak::default();
            session.record_review(&mut deck.items, practised, ReviewRating::Easy, t0(), &mut streak);
            assert_eq!(deck.items[0].review.current_stage, after);
        }
    }

    #[test]
    fn a_long_text_is_learned_in_short_daily_steps() {
        let mut deck = Deck::new();
        add_prayer_to_deck(&mut deck, "nicene-creed", &LanguageCode::english(), t0()).unwrap();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        let creed = deck.items[0].key.clone();
        let parts = deck.items[0].portions.as_ref().unwrap().count();
        let mut streak = DailyStreak::default();
        let (mut days, mut mastery, mut wholes) = (0, 0.0, 0);
        while deck.items[0].unfinished().is_some() {
            let now = t0() + Duration::days(days);
            assert!(deck.items[0].is_due(now), "it is waiting every day");
            let mut session = ActiveSession::daily(&deck.items, now, 12);
            let (mut words, mut whole) = (0, false);
            while let Some(key) = session.current().cloned() {
                let item = deck.get(&key).unwrap();
                let stage = item.stage().max(LearningStage::PhraseOrder);
                if key == creed {
                    words += super::super::portions::word_count(&item.passage().text);
                    whole |= item.passage().text == item.text;
                }
                session.record_review(&mut deck.items, stage, ReviewRating::Good, now, &mut streak);
            }
            wholes += usize::from(whole);
            assert!(whole || words <= 140, "{words} words on day {days}");
            assert!(deck.items[0].review.mastery_score >= mastery);
            mastery = deck.items[0].review.mastery_score;
            days += 1;
        }
        assert!(days as usize >= 2 * parts && days as usize <= 4 * parts, "{days} days for {parts} parts");
        assert_eq!(wholes, 1);
        // From now on it has one schedule, and a window of it is asked for.
        let mut now = t0() + Duration::days(days);
        let mut seen = HashSet::new();
        for interval in [3, 8, 20, 50] {
            let item = &mut deck.items[0];
            assert_eq!(item.stage(), LearningStage::FromMemory);
            let passage = item.passage();
            assert!(super::super::portions::word_count(&passage.text) <= 80);
            assert!(seen.insert(passage.text), "the same window again");
            item.record(LearningStage::FromMemory, ReviewRating::Good, now, false);
            assert_eq!(item.review.interval_days, interval);
            now = item.review.due_at;
        }
    }

    #[test]
    fn a_missed_portion_is_repeated_and_not_skipped() {
        let mut deck = Deck::new();
        add_prayer_to_deck(&mut deck, "nicene-creed", &LanguageCode::english(), t0()).unwrap();
        let mut streak = DailyStreak::default();
        let mut session = ActiveSession::daily(&deck.items, t0(), 12);
        let stage = LearningStage::PhraseOrder;
        session.record_review(&mut deck.items, stage, ReviewRating::Again, t0(), &mut streak);
        assert_eq!(session.progress(), (1, Some(2)));
        session.record_review(&mut deck.items, stage, ReviewRating::Good, t0(), &mut streak);
        assert!(session.is_finished(), "it comes back once only");
        let item = &deck.items[0];
        assert_eq!(item.passage().part.as_deref(), Some("Part 1 of 6"));
        assert_eq!(item.stage(), LearningStage::WordStarts);
        assert_eq!((item.review.lapses, item.review.ease_factor), (0, DEFAULT_EASE));
        assert!(item.is_due(t0() + Duration::days(1)) && !item.is_due(t0() + Duration::hours(12)));
    }

    #[test]
    fn free_practice_is_mostly_about_what_is_being_learned() {
        let mut deck = Deck::new();
        for book in ["GEN", "EXO", "LEV"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        for (i, book) in ["MAT", "MRK", "LUK", "JHN", "ACT"].iter().enumerate() {
            learned(&mut deck, book, 2 + i as i64);
        }
        let learning = |deck: &Deck, key: &MemoryItemKey| deck.get(key).unwrap().is_learning();
        let count = |deck: &Deck, count| {
            let filter = FreeplayFilter { count, ..FreeplayFilter::all() };
            let queue = SessionPlanner::build_freeplay(&deck.items, &filter, t0());
            (queue.len(), queue.iter().filter(|k| !learning(deck, k)).count())
        };
        assert_eq!(count(&deck, None), (4, 1));
        assert_eq!(count(&deck, Some(12)), (12, 3));
        // The same share with a single one left to learn, and none without.
        deck.items.drain(..2);
        assert_eq!(count(&deck, None), (4, 1));
        deck.items.remove(0);
        assert_eq!(count(&deck, None), (5, 5));

        let mut deck = Deck::new();
        for book in ["GEN", "EXO", "LEV", "NUM", "MAT", "MRK", "LUK", "JHN"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        // Leaving and starting again goes on with the others.
        let mut seen = HashSet::new();
        let mut now = t0();
        for _ in 0..4 {
            let mut session = ActiveSession::freeplay(&deck.items, FreeplayFilter::all(), now);
            for _ in 0..2 {
                seen.insert(session.current().unwrap().clone());
                now += Duration::minutes(1);
                session.record_review(
                    &mut deck.items,
                    LearningStage::PhraseOrder,
                    ReviewRating::Again,
                    now,
                    &mut DailyStreak::default(),
                );
            }
        }
        assert_eq!(seen.len(), 8, "some were never shown");
    }

    #[test]
    fn practice_of_one_passage_stays_with_it_until_it_is_said() {
        let mut deck = Deck::new();
        for book in ["GEN", "EXO", "LEV"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        learned(&mut deck, "MAT", 9);
        add_prayer_to_deck(&mut deck, "nicene-creed", &LanguageCode::english(), t0()).unwrap();
        let mut streak = DailyStreak::default();
        let mut practise = |deck: &mut Deck, index: usize, most: usize| {
            let key = deck.items[index].key.clone();
            let mut session = ActiveSession::freeplay(&deck.items, FreeplayFilter::only(key.clone()), t0());
            for asked in 0..most {
                let Some(current) = session.current().cloned() else {
                    return asked;
                };
                assert_eq!(current, key);
                let stage = deck.get(&key).unwrap().stage().max(LearningStage::PhraseOrder);
                let rating = if asked == 1 { ReviewRating::Again } else { ReviewRating::Good };
                session.record_review(&mut deck.items, stage, rating, t0(), &mut streak);
            }
            most
        };
        // Five exercises, one of them missed and gone back for.
        assert_eq!(practise(&mut deck, 1, 50), 7);
        assert_eq!(deck.items[1].stage(), LearningStage::FromMemory);
        // One long known is said once; a long text goes on from step to step.
        assert_eq!(practise(&mut deck, 3, 50), 1);
        assert_eq!(practise(&mut deck, 4, 90), 90);
        assert!(deck.items[4].unfinished().is_none());
        assert!(deck.items[0].review.is_new() && deck.items[2].review.is_new());
    }

    #[test]
    fn free_practice_with_one_or_two_items() {
        let mut deck = Deck::new();
        for count in 1..=2 {
            verse(&mut deck, "JHN", 3, count, LanguageCode::english());
            let mut session = ActiveSession::freeplay(&deck.items, FreeplayFilter::all(), t0());
            let mut last = None;
            for _ in 0..6 {
                let key = session.current().cloned();
                assert!(key.is_some());
                assert!(count == 1 || key != last, "the same item twice in a row");
                last = key;
                session.record_review(
                    &mut deck.items,
                    LearningStage::PhraseOrder,
                    ReviewRating::Good,
                    t0(),
                    &mut DailyStreak::default(),
                );
            }
        }
    }
}
