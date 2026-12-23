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
/// Interval (days) at which the retention half of the mastery score saturates.
const MASTERY_INTERVAL_SATURATION: f32 = 90.0;
/// How soon a lapsed item comes back.
const RELEARN_DELAY_MINUTES: i64 = 10;
/// How soon a text learned in portions comes back.
const PORTION_HOURS: i64 = 20;
/// Length of a daily session made only of past items.
const PAST_ALONE: usize = 5;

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
    /// * `Again` resets repetitions, records a lapse, lowers ease, drops one
    ///   stage and brings the item back in a few minutes.
    /// * `Hard` lowers ease slightly and grows the interval gently; stage is kept.
    /// * `Good` grows the interval by the ease factor and advances one stage.
    /// * `Easy` raises ease, grows the interval aggressively and advances one stage.
    pub fn apply(&mut self, rating: ReviewRating, now: DateTime<Utc>) {
        let prev = self.interval_days;
        match rating {
            ReviewRating::Again => {
                self.repetitions = 0;
                self.lapses += 1;
                self.ease_factor = (self.ease_factor - 0.2).max(MIN_EASE);
                self.interval_days = 0;
                self.current_stage = self.current_stage.previous();
            }
            ReviewRating::Hard => {
                self.ease_factor = (self.ease_factor - 0.15).max(MIN_EASE);
                self.interval_days = if self.repetitions == 0 {
                    1
                } else {
                    ((prev as f32 * 1.2).round() as u32).max(prev + 1)
                };
                self.repetitions += 1;
            }
            ReviewRating::Good => {
                self.interval_days = match self.repetitions {
                    0 => 1,
                    1 => 3,
                    _ => ((prev as f32 * self.ease_factor).round() as u32).max(prev + 1),
                };
                self.repetitions += 1;
                self.current_stage = self.current_stage.next();
            }
            ReviewRating::Easy => {
                self.ease_factor = (self.ease_factor + 0.15).min(MAX_EASE);
                self.interval_days = match self.repetitions {
                    0 => 3,
                    1 => 6,
                    _ => ((prev as f32 * self.ease_factor * 1.3).round() as u32).max(prev + 2),
                };
                self.repetitions += 1;
                self.current_stage = self.current_stage.next();
            }
        }
        self.due_at = if self.interval_days == 0 {
            now + Duration::minutes(RELEARN_DELAY_MINUTES)
        } else {
            now + Duration::days(i64::from(self.interval_days))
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
                    // So that it is waiting a little earlier the next day too.
                    Duration::hours(PORTION_HOURS)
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
    /// minus a small penalty for lapses.
    fn set_mastery(&mut self, stage: f32) {
        let retention = ((1.0 + self.interval_days as f32).ln()
            / (1.0 + MASTERY_INTERVAL_SATURATION).ln())
        .min(1.0);
        let penalty = (self.lapses as f32 * 0.04).min(0.25);
        self.mastery_score = (0.45 * stage + 0.55 * retention - penalty).clamp(0.0, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Session planning
// ---------------------------------------------------------------------------

/// Builds interleaved review queues.
pub struct SessionPlanner;

impl SessionPlanner {
    /// The daily queue, at most `max_items` long: what is due, and between it
    /// some items already learned that are not due yet, so that nothing is
    /// left alone for too long.
    ///
    /// Learned items that are due go before new ones. Neighbours differ in
    /// book or prayer, language and kind as much as possible.
    pub fn build_daily_interleaved(
        items: &[MemoryItem],
        now: DateTime<Utc>,
        max_items: usize,
    ) -> Vec<MemoryItemKey> {
        let (mut due, mut past): (Vec<&MemoryItem>, Vec<&MemoryItem>) = items
            .iter()
            .filter(|i| i.is_due(now) || !i.review.is_new())
            .partition(|i| i.is_due(now));
        due.sort_by(|a, b| {
            (a.review.is_new().cmp(&b.review.is_new()))
                .then(a.review.due_at.cmp(&b.review.due_at))
                .then(a.created_at.cmp(&b.created_at))
                .then_with(|| a.key.storage_id().cmp(&b.key.storage_id()))
        });
        most_neglected_first(&mut past, now);

        // Room kept for past items however much is due.
        let kept = if max_items > 1 {
            (max_items / 4).max(1)
        } else {
            // A single place goes to what is due; new items share it with past
            // ones, day by day.
            let only_new = due.first().is_none_or(|i| i.review.is_new());
            usize::from(only_new && now.num_days_from_ce() % 2 == 0)
        }
        .min(past.len());
        due.truncate(max_items.saturating_sub(kept));
        let wanted = match due.len() {
            0 => PAST_ALONE,
            n => n.div_ceil(2).max(2),
        };
        past.truncate(wanted.max(kept).min(max_items - due.len()));

        // Halfway through each share of the queue, which spreads both evenly.
        let place = |i: usize, of: usize| (2 * i + 1) as f32 / (2 * of) as f32;
        let mut order: Vec<(f32, bool)> = (0..due.len())
            .map(|i| (place(i, due.len()), false))
            .chain((0..past.len()).map(|i| (place(i, past.len()), true)))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Self::merge(due, past, order.into_iter().map(|(_, is_past)| is_past))
    }

    /// The free practice queue: everything that matches, new and learned items
    /// in turn, the longest unseen first. All of it comes up before anything
    /// is repeated.
    pub fn build_freeplay(
        items: &[MemoryItem],
        filter: &FreeplayFilter,
        now: DateTime<Utc>,
    ) -> Vec<MemoryItemKey> {
        let (mut new, mut past): (Vec<&MemoryItem>, Vec<&MemoryItem>) = items
            .iter()
            .filter(|i| filter.matches(i))
            .partition(|i| i.review.is_new());
        new.sort_by(|a, b| {
            (a.created_at.cmp(&b.created_at))
                .then_with(|| a.key.storage_id().cmp(&b.key.storage_id()))
        });
        most_neglected_first(&mut past, now);
        if let Some(n) = filter.count {
            // Half of a short session is kept for each kind, if there are enough.
            let old = past.len().min(n.div_ceil(2).max(n.saturating_sub(new.len())));
            past.truncate(old);
            new.truncate(n - old);
        }
        let (news, olds) = (new.len(), past.len());
        let turns = (0..news.max(olds))
            .flat_map(|i| [(i < news).then_some(false), (i < olds).then_some(true)])
            .flatten();
        let base = Self::merge(new, past, turns);
        match filter.count {
            Some(n) if !base.is_empty() => base.iter().cycle().take(n).cloned().collect(),
            _ => base,
        }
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
}

impl FreeplayFilter {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn matches(&self, item: &MemoryItem) -> bool {
        self.kind.is_none_or(|k| item.key.kind == k)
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
    /// Start today's review: due items with some past ones between them. An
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
    /// so does the first of two steps in a text learned in portions;
    /// finishing the queue records the streak and offers freeplay. Endless
    /// freeplay rebuilds its queue whenever it runs dry.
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
            SessionMode::Freeplay if self.is_endless() => {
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

    #[test]
    fn sm2_good_progression_grows_interval_and_stage() {
        let mut s = ReviewState::new(t0());
        assert!(s.is_due(t0()));
        s.apply(ReviewRating::Good, t0());
        assert_eq!(s.interval_days, 1);
        assert_eq!(s.repetitions, 1);
        assert_eq!(s.current_stage, LearningStage::ClozeLight);
        assert_eq!(s.due_at, t0() + Duration::days(1));
        s.apply(ReviewRating::Good, t0() + Duration::days(1));
        assert_eq!(s.interval_days, 3);
        s.apply(ReviewRating::Good, t0() + Duration::days(4));
        assert_eq!(s.interval_days, 8); // 3 * 2.5 = 7.5 -> 8
        assert_eq!(s.current_stage, LearningStage::ClozeMost);
        assert!((s.ease_factor - DEFAULT_EASE).abs() < 1e-6);
        assert!(s.mastery_score > 0.0 && s.mastery_score <= 1.0);
    }

    #[test]
    fn sm2_again_lapses_and_regresses() {
        let mut s = ReviewState::new(t0());
        s.apply(ReviewRating::Good, t0());
        s.apply(ReviewRating::Good, t0());
        let mastery_before = s.mastery_score;
        s.apply(ReviewRating::Again, t0());
        assert_eq!(s.repetitions, 0);
        assert_eq!(s.lapses, 1);
        assert_eq!(s.interval_days, 0);
        assert_eq!(s.current_stage, LearningStage::ClozeLight);
        assert!((s.ease_factor - 2.3).abs() < 1e-6);
        assert_eq!(s.due_at, t0() + Duration::minutes(10));
        assert!(s.mastery_score < mastery_before);
        for _ in 0..20 {
            s.apply(ReviewRating::Again, t0());
        }
        assert!((s.ease_factor - MIN_EASE).abs() < 1e-6);
        assert_eq!(s.current_stage, LearningStage::Read);
        assert!(s.mastery_score >= 0.0);
    }

    #[test]
    fn sm2_hard_and_easy() {
        let mut hard = ReviewState::new(t0());
        hard.apply(ReviewRating::Hard, t0());
        assert_eq!(hard.interval_days, 1);
        assert_eq!(hard.current_stage, LearningStage::Read);
        assert!((hard.ease_factor - 2.35).abs() < 1e-6);
        hard.apply(ReviewRating::Hard, t0());
        assert_eq!(hard.interval_days, 2);

        let mut easy = ReviewState::new(t0());
        easy.apply(ReviewRating::Easy, t0());
        assert_eq!(easy.interval_days, 3);
        assert!((easy.ease_factor - 2.65).abs() < 1e-6);
        easy.apply(ReviewRating::Easy, t0());
        assert_eq!(easy.interval_days, 6);
        easy.apply(ReviewRating::Easy, t0());
        assert!(easy.interval_days > 20);
        assert!(easy.ease_factor <= MAX_EASE);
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
        assert_eq!(q.len(), 8, "the learned item comes up as a past one");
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

        let out = session.record_review(&mut deck.items, LearningStage::FromMemory, ReviewRating::Good, t0(), &mut streak);
        assert!(matches!(out, ReviewOutcome::Next(_)));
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

    /// Items first seen `days_ago`, reviewed once with success and due in 30 days.
    fn learned(deck: &mut Deck, book: &str, days_ago: i64) -> MemoryItemKey {
        verse(deck, book, 1, 1, LanguageCode::english());
        let item = deck.items.last_mut().unwrap();
        item.review.apply(ReviewRating::Good, t0() - Duration::days(days_ago));
        item.review.interval_days = 30;
        item.review.due_at = t0() + Duration::days(30);
        item.review.recompute_mastery();
        item.key.clone()
    }

    #[test]
    fn past_items_are_spread_between_due_ones() {
        let mut deck = Deck::new();
        for book in ["GEN", "EXO", "LEV", "NUM", "DEU", "JOS"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        let past: Vec<_> = ["MAT", "MRK", "LUK", "JHN", "ACT"]
            .iter()
            .enumerate()
            .map(|(i, b)| learned(&mut deck, b, 2 + i as i64))
            .collect();
        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12);
        let places: Vec<usize> =
            (0..queue.len()).filter(|&i| past.contains(&queue[i])).collect();
        assert_eq!((queue.len(), places.len()), (9, 3));
        assert!(places.windows(2).all(|p| p[1] - p[0] > 1), "bunched: {places:?}");
        // The longest unseen are chosen.
        assert!(past[2..].iter().all(|k| queue.contains(k)));

        // A crowded day still has room for past ones, within the limit.
        for ch in 2..20 {
            verse(&mut deck, "ISA", ch, 1, LanguageCode::english());
        }
        for max in [2, 3, 12] {
            let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), max);
            assert_eq!(queue.len(), max);
            let old = queue.iter().filter(|k| past.contains(k)).count();
            assert_eq!(old, (max / 4).max(1));
        }
    }

    #[test]
    fn past_items_come_up_when_little_or_nothing_is_due() {
        let mut deck = Deck::new();
        assert!(SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12).is_empty());
        let past = [learned(&mut deck, "MAT", 9), learned(&mut deck, "LUK", 3)];
        let alone = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12);
        assert_eq!(alone.len(), 2);
        assert_eq!(SessionPlanner::build_daily_interleaved(&deck.items, t0(), 1), past[..1]);

        verse(&mut deck, "GEN", 1, 1, LanguageCode::english());
        let queue = SessionPlanner::build_daily_interleaved(&deck.items, t0(), 12);
        assert_eq!(queue.len(), 3);
        assert_eq!(queue[1].canonical_id, "GEN:1:1");
        // One place, shared between a new item and past ones day by day.
        let pick = |day| {
            let now = t0() + Duration::days(day);
            SessionPlanner::build_daily_interleaved(&deck.items, now, 1).remove(0)
        };
        assert_ne!(past.contains(&pick(0)), past.contains(&pick(1)));
    }

    #[test]
    fn weak_items_and_learned_due_ones_go_first() {
        let mut deck = Deck::new();
        learned(&mut deck, "MAT", 4);
        let weak = learned(&mut deck, "LUK", 4);
        deck.get_mut(&weak).unwrap().review.lapses = 4;
        deck.get_mut(&weak).unwrap().review.recompute_mastery();
        assert_eq!(SessionPlanner::build_daily_interleaved(&deck.items, t0(), 1), [weak.clone()]);

        verse(&mut deck, "GEN", 1, 1, LanguageCode::english());
        deck.get_mut(&weak).unwrap().review.due_at = t0();
        for day in 0..2 {
            let now = t0() + Duration::days(day);
            assert_eq!(SessionPlanner::build_daily_interleaved(&deck.items, now, 1), [weak.clone()]);
        }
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
                LearningStage::ClozeLight,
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
        let stage = LearningStage::ClozeLight;
        session.record_review(&mut deck.items, stage, ReviewRating::Again, t0(), &mut streak);
        assert_eq!(session.progress(), (1, Some(2)), "it comes back once");
        assert_eq!(deck.items[0].review.current_stage, LearningStage::Read);
        let out = session.record_review(&mut deck.items, stage, ReviewRating::Good, t0(), &mut streak);
        assert_eq!(out, ReviewOutcome::DailyComplete { reviewed: 1, streak: 1 });
        assert_eq!(deck.items[0].review.due_at, t0() + Duration::days(1));
        assert_eq!(deck.items[0].review.current_stage, LearningStage::PhraseOrder);
    }

    #[test]
    fn an_easier_exercise_does_not_raise_the_stage() {
        let mut deck = Deck::new();
        verse(&mut deck, "JHN", 3, 16, LanguageCode::english());
        for (practised, after) in [
            (LearningStage::ClozeLight, LearningStage::PhraseOrder),
            (LearningStage::PhraseOrder, LearningStage::ClozeMost),
        ] {
            deck.items[0].review.current_stage = LearningStage::PhraseOrder;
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
        let (mut days, mut mastery) = (0, 0.0);
        while deck.items[0].unfinished().is_some() {
            let now = t0() + Duration::days(days);
            assert!(deck.items[0].is_due(now), "it is waiting every day");
            let mut session = ActiveSession::daily(&deck.items, now, 12);
            let mut words = 0;
            while let Some(key) = session.current().cloned() {
                let item = deck.get(&key).unwrap();
                let stage = item.stage().max(LearningStage::ClozeLight);
                if key == creed {
                    words += super::super::portions::word_count(&item.passage().text);
                }
                session.record_review(&mut deck.items, stage, ReviewRating::Good, now, &mut streak);
            }
            assert!(words <= 180, "{words} words on day {days}");
            assert!(deck.items[0].review.mastery_score >= mastery);
            mastery = deck.items[0].review.mastery_score;
            days += 1;
        }
        assert!(days as usize >= 2 * parts && days as usize <= 3 * parts, "{days} days for {parts} parts");
        // From now on it is one item with one schedule.
        assert_eq!(deck.items[0].stage(), LearningStage::FirstLetters);
        let mut now = t0() + Duration::days(days);
        for (interval, stage) in [(1, LearningStage::FromMemory), (3, LearningStage::FromMemory)] {
            assert!(deck.items[0].passage().text.ends_with("Amen."));
            let stage_before = deck.items[0].stage();
            deck.items[0].record(stage_before, ReviewRating::Good, now, false);
            assert_eq!(deck.items[0].review.interval_days, interval);
            assert_eq!(deck.items[0].stage(), stage);
            now = deck.items[0].review.due_at;
        }
    }

    #[test]
    fn a_missed_portion_is_repeated_and_not_skipped() {
        let mut deck = Deck::new();
        add_prayer_to_deck(&mut deck, "nicene-creed", &LanguageCode::english(), t0()).unwrap();
        let mut streak = DailyStreak::default();
        let mut session = ActiveSession::daily(&deck.items, t0(), 12);
        let stage = LearningStage::ClozeLight;
        session.record_review(&mut deck.items, stage, ReviewRating::Again, t0(), &mut streak);
        assert_eq!(session.progress(), (1, Some(2)));
        session.record_review(&mut deck.items, stage, ReviewRating::Good, t0(), &mut streak);
        assert!(session.is_finished(), "it comes back once only");
        let item = &deck.items[0];
        assert_eq!(item.passage().part.as_deref(), Some("Part 1 of 6"));
        assert_eq!(item.stage(), LearningStage::PhraseOrder);
        assert_eq!((item.review.lapses, item.review.ease_factor), (0, DEFAULT_EASE));
        assert!(item.is_due(t0() + Duration::days(1)) && !item.is_due(t0() + Duration::hours(12)));
    }

    #[test]
    fn free_practice_mixes_old_and_new_and_shows_everything() {
        let mut deck = Deck::new();
        for book in ["GEN", "EXO", "LEV"] {
            verse(&mut deck, book, 1, 1, LanguageCode::english());
        }
        for (i, book) in ["MAT", "MRK", "LUK", "JHN", "ACT"].iter().enumerate() {
            learned(&mut deck, book, 2 + i as i64);
        }
        let is_new = |deck: &Deck, key: &MemoryItemKey| deck.get(key).unwrap().review.is_new();
        let queue = SessionPlanner::build_freeplay(&deck.items, &FreeplayFilter::all(), t0());
        assert_eq!(queue.len(), 8);
        let kinds: Vec<bool> = queue[..6].iter().map(|k| is_new(&deck, k)).collect();
        assert_eq!(kinds, [true, false, true, false, true, false]);
        let short = FreeplayFilter { count: Some(4), ..FreeplayFilter::all() };
        let short = SessionPlanner::build_freeplay(&deck.items, &short, t0());
        assert_eq!(short.iter().filter(|k| is_new(&deck, k)).count(), 2);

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
                    LearningStage::ClozeLight,
                    ReviewRating::Again,
                    now,
                    &mut DailyStreak::default(),
                );
            }
        }
        assert_eq!(seen.len(), 8, "some were never shown");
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
                    LearningStage::ClozeLight,
                    ReviewRating::Good,
                    t0(),
                    &mut DailyStreak::default(),
                );
            }
        }
    }
}
