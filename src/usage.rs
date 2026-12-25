//! What Vesper remembers about its use: time spent, what was finished, and the
//! days in a row. All of it stays on the device.

use crate::platform::time::Instant;
use crate::platform::{self, fs};
use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Reading this long in a day keeps it.
pub const READING_KEEPS: u32 = 5 * 60;
/// Within so many days, one missed day is forgiven.
const FORGIVEN_EVERY: i64 = 7;
/// Days kept one by one. Of older ones only the streak is remembered.
const DAYS_KEPT: u64 = 800;

/// Where time is spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Vespers,
    Read,
    Memorize,
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// One day. The names are short because there are many of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// Seconds.
    #[serde(rename = "v", skip_serializing_if = "is_zero")]
    pub vespers: u32,
    #[serde(rename = "r", skip_serializing_if = "is_zero")]
    pub read: u32,
    #[serde(rename = "m", skip_serializing_if = "is_zero")]
    pub memorize: u32,
    #[serde(rename = "o", skip_serializing_if = "is_zero")]
    pub offices: u16,
    /// Memorize sessions.
    #[serde(rename = "s", skip_serializing_if = "is_zero")]
    pub sessions: u16,
    #[serde(rename = "c", skip_serializing_if = "is_zero")]
    pub chapters: u16,
    /// Passages gone over in those sessions.
    #[serde(rename = "p", skip_serializing_if = "is_zero")]
    pub passages: u16,
}

impl Day {
    pub fn seconds(&self) -> u32 {
        self.vespers + self.read + self.memorize
    }

    fn kept(&self) -> bool {
        self.offices > 0 || self.sessions > 0 || self.read >= READING_KEEPS
    }

    fn add(&mut self, other: &Day) {
        self.vespers += other.vespers;
        self.read += other.read;
        self.memorize += other.memorize;
        self.offices = self.offices.saturating_add(other.offices);
        self.sessions = self.sessions.saturating_add(other.sessions);
        self.chapters = self.chapters.saturating_add(other.chapters);
        self.passages = self.passages.saturating_add(other.passages);
    }
}

/// Days in a row, up to the last one kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Run {
    last: Option<NaiveDate>,
    length: u32,
    longest: u32,
    /// The missed day last forgiven.
    forgiven: Option<NaiveDate>,
}

impl Run {
    /// The missed day before `date`, if it is the only one and may be forgiven.
    fn forgives(&self, date: NaiveDate) -> Option<NaiveDate> {
        let missed = self.last?.succ_opt()?;
        let lately = |before: NaiveDate| (missed - before).num_days() < FORGIVEN_EVERY;
        (missed.succ_opt() == Some(date) && !self.forgiven.is_some_and(lately)).then_some(missed)
    }

    fn keep(&mut self, date: NaiveDate) {
        let next_day = self.last.and_then(|last| last.succ_opt()) == Some(date);
        if let Some(missed) = self.forgives(date) {
            self.forgiven = Some(missed);
        } else if !next_day {
            self.length = 0;
            self.forgiven = None;
        }
        self.length += 1;
        self.last = Some(date);
        self.longest = self.longest.max(self.length);
    }
}

/// How a day looks in the row of the last days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Kept,
    /// Missed, but the streak goes on.
    Forgiven,
    Missed,
    /// Today, with nothing done yet.
    Open,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Streak {
    /// Days kept in a row. A forgiven day neither ends nor adds to it.
    pub current: u32,
    pub longest: u32,
    pub kept_today: bool,
}

impl Streak {
    /// For the page, once there is something of a streak.
    pub fn line(&self) -> Option<String> {
        (self.current > 1).then(|| format!("{} days in a row", self.current))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    days: BTreeMap<NaiveDate, Day>,
    /// The streak up to the days no longer kept one by one.
    before: Run,
    /// The streak of the memorize page has been taken over.
    memorize_adopted: bool,
    /// The days as they were last read or saved here.
    #[serde(skip)]
    known: BTreeMap<NaiveDate, Day>,
}

impl Usage {
    fn path() -> PathBuf {
        platform::own_dir().join("usage.json")
    }

    pub fn load() -> Self {
        let mut usage: Self = fs::read_to_string(Self::path())
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        usage.known = usage.days.clone();
        usage
    }

    /// `today` is the last day to keep.
    pub fn save(&mut self, today: NaiveDate) {
        let first = today - Days::new(DAYS_KEPT);
        self.forget_before(first);
        let saved = fs::read_saved(&Self::path()).ok().and_then(|json| serde_json::from_str::<Self>(&json).ok());
        if let Some(saved) = saved {
            self.join(&saved, first);
        }
        crate::prefs::write_json(&Self::path(), self);
        self.known = self.days.clone();
    }

    /// Adds what another open copy of Vesper has saved in the meantime, which
    /// would otherwise be overwritten. Nothing ever becomes less.
    fn join(&mut self, saved: &Self, first: NaiveDate) {
        for (date, saved) in saved.days.range(first..) {
            let known = self.known.get(date).copied().unwrap_or_default();
            let day = self.day_mut(*date);
            macro_rules! join {
                ($($part:ident)*) => {
                    $(day.$part = day.$part.max(saved.$part.saturating_add(day.$part.saturating_sub(known.$part)));)*
                };
            }
            join!(vespers read memorize offices sessions chapters passages);
        }
    }

    fn forget_before(&mut self, first: NaiveDate) {
        if self.days.first_key_value().is_none_or(|(date, _)| *date >= first) {
            return;
        }
        let later = self.days.split_off(&first);
        for (date, day) in std::mem::replace(&mut self.days, later) {
            if day.kept() {
                self.before.keep(date);
            }
        }
    }

    fn day_mut(&mut self, date: NaiveDate) -> &mut Day {
        self.days.entry(date).or_default()
    }

    pub fn day(&self, date: NaiveDate) -> Day {
        self.days.get(&date).copied().unwrap_or_default()
    }

    pub fn add_time(&mut self, date: NaiveDate, area: Area, seconds: u32) {
        let day = self.day_mut(date);
        match area {
            Area::Vespers => day.vespers += seconds,
            Area::Read => day.read += seconds,
            Area::Memorize => day.memorize += seconds,
        }
    }

    pub fn add_chapters(&mut self, date: NaiveDate, count: usize) {
        if count > 0 {
            let day = self.day_mut(date);
            day.chapters = day.chapters.saturating_add(count as u16);
        }
    }

    pub fn finish_office(&mut self, date: NaiveDate) {
        self.day_mut(date).offices += 1;
    }

    pub fn finish_session(&mut self, date: NaiveDate, passages: usize) {
        let day = self.day_mut(date);
        day.sessions = day.sessions.saturating_add(1);
        day.passages = day.passages.saturating_add(passages as u16);
    }

    /// Takes over offices finished before there was a record of use.
    pub fn adopt_offices<'a>(&mut self, dates: impl Iterator<Item = &'a NaiveDate>) {
        for date in dates {
            if self.before.last.is_none_or(|last| *date > last) {
                let day = self.day_mut(*date);
                day.offices = day.offices.max(1);
            }
        }
    }

    /// Takes over the streak the memorize page used to keep, once.
    pub fn adopt_memorize(&mut self, current: u32, longest: u32, last: Option<NaiveDate>, today: NaiveDate) {
        if std::mem::replace(&mut self.memorize_adopted, true) {
            return;
        }
        // It was dated in universal time, which can be a day ahead.
        if let Some(last) = last.map(|last| last.min(today)) {
            for back in 0..u64::from(current.min(DAYS_KEPT as u32)) {
                let day = self.day_mut(last - Days::new(back));
                day.sessions = day.sessions.max(1);
            }
        }
        self.before.longest = self.before.longest.max(longest);
    }

    /// The run up to and including `date`, handing each forgiven day to `seen`.
    fn run(&self, date: NaiveDate, mut seen: impl FnMut(NaiveDate)) -> Run {
        let mut run = self.before;
        for (kept, _) in self.days.range(..=date).filter(|(_, day)| day.kept()) {
            let before = run.forgiven;
            run.keep(*kept);
            if run.forgiven != before {
                run.forgiven.into_iter().for_each(&mut seen);
            }
        }
        run
    }

    /// Today does not end a streak while it lasts.
    pub fn streak(&self, today: NaiveDate) -> Streak {
        let run = self.run(today, |_| {});
        let goes_on = run.last.is_some_and(|last| (today - last).num_days() <= 1) || run.forgives(today).is_some();
        Streak {
            current: if goes_on { run.length } else { 0 },
            longest: run.longest,
            kept_today: self.kept(today),
        }
    }

    pub fn kept(&self, date: NaiveDate) -> bool {
        self.day(date).kept()
    }

    /// The last `count` days, today at the end.
    pub fn marks(&self, today: NaiveDate, count: u64) -> Vec<(NaiveDate, Mark)> {
        let mut forgiven = Vec::new();
        let run = self.run(today, |date| forgiven.push(date));
        forgiven.extend(run.forgives(today));
        (0..count)
            .rev()
            .map(|back| {
                let date = today - Days::new(back);
                let mark = if self.kept(date) {
                    Mark::Kept
                } else if date == today {
                    Mark::Open
                } else if forgiven.contains(&date) {
                    Mark::Forgiven
                } else {
                    Mark::Missed
                };
                (date, mark)
            })
            .collect()
    }

    /// The first day with any time on record.
    fn since(&self) -> Option<NaiveDate> {
        self.days.iter().find(|(_, day)| day.seconds() > 0).map(|(date, _)| *date)
    }

    /// What was done from `from` to `to`, both included.
    fn sum(&self, from: NaiveDate, to: NaiveDate) -> Day {
        let mut sum = Day::default();
        if from <= to {
            self.days.range(from..=to).for_each(|(_, day)| sum.add(day));
        }
        sum
    }

    /// Seconds a day on average, not counting days before the first use.
    fn average(&self, from: NaiveDate, to: NaiveDate) -> Option<u32> {
        let from = from.max(self.since()?);
        let days = (to - from).num_days() + 1;
        (days > 0).then(|| self.sum(from, to).seconds() / days as u32)
    }

    pub fn trend(&self, span: Span, today: NaiveDate) -> Trend {
        let start = span.start(today);
        let bars = match span {
            Span::Week | Span::Month => start
                .iter_days()
                .take_while(|date| *date <= today)
                .map(|date| Bar { from: date, to: date, seconds: self.day(date).seconds() })
                .collect(),
            Span::Year => (0..12)
                .map(|month| {
                    let from = start + Months::new(month);
                    let to = (from + Months::new(1) - Days::new(1)).min(today);
                    Bar { from, to, seconds: self.average(from, to).unwrap_or(0) }
                })
                .collect(),
        };
        let average = self.average(start, today).unwrap_or(0);
        // The same length of time before, if Vesper was in use for all of it.
        let yesterday = start - Days::new(1);
        let earlier = start - Days::new((today - start).num_days() as u64 + 1);
        let before = self.since().filter(|since| *since <= earlier);
        Trend {
            bars,
            average,
            change: before
                .and_then(|_| self.average(earlier, yesterday))
                .map(|before| i64::from(average) - i64::from(before)),
            total: self.sum(start, today),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Week,
    Month,
    Year,
}

impl Span {
    pub const ALL: [Span; 3] = [Span::Week, Span::Month, Span::Year];

    pub fn label(self) -> &'static str {
        match self {
            Span::Week => "7 days",
            Span::Month => "30 days",
            Span::Year => "12 months",
        }
    }

    fn start(self, today: NaiveDate) -> NaiveDate {
        match self {
            Span::Week => today - Days::new(6),
            Span::Month => today - Days::new(29),
            Span::Year => today.with_day(1).expect("every month has a first") - Months::new(11),
        }
    }
}

/// One day, or a month with its average day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub seconds: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trend {
    pub bars: Vec<Bar>,
    /// Seconds a day.
    pub average: u32,
    /// Against the same length of time before.
    pub change: Option<i64>,
    pub total: Day,
}

/// Minutes for display; a little use is never none.
pub fn minutes(seconds: u32) -> u32 {
    if seconds == 0 { 0 } else { ((seconds + 30) / 60).max(1) }
}

// ---------------------------------------------------------------------------
// Counting the time
// ---------------------------------------------------------------------------

/// How often the time is counted.
pub const TICK: Duration = Duration::from_secs(5);

/// Measures use: time with the window in front, until some while after the
/// last touch of a key, the pointer or the screen.
pub struct Clock {
    /// When the reader last did something.
    pub input: Rc<Cell<Instant>>,
    counted_to: Instant,
    in_front: bool,
    /// Less than a second, for the next time.
    rest: Duration,
}

impl Clock {
    pub fn new(now: Instant, in_front: bool) -> Self {
        Self { input: Rc::new(Cell::new(now)), counted_to: now, in_front, rest: Duration::ZERO }
    }

    /// Whole seconds of use since the last call. `patience` is how long
    /// someone may read without touching anything.
    pub fn take(&mut self, now: Instant, patience: Duration) -> u32 {
        let from = std::mem::replace(&mut self.counted_to, now);
        if !self.in_front {
            return 0;
        }
        let mut used = now.min(self.input.get() + patience).saturating_duration_since(from);
        // The machine was asleep.
        if now.saturating_duration_since(from) > 4 * TICK {
            used = used.min(TICK);
        }
        self.rest += used;
        let seconds = self.rest.as_secs();
        self.rest -= Duration::from_secs(seconds);
        seconds as u32
    }

    /// Call after `take`. Coming back to the window is a sign of life.
    pub fn set_in_front(&mut self, in_front: bool, now: Instant) {
        if in_front && !self.in_front {
            self.input.set(now);
        }
        self.in_front = in_front;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn kept(days: &[u32]) -> Usage {
        let mut usage = Usage::default();
        days.iter().for_each(|d| usage.finish_office(day(*d)));
        usage
    }

    #[test]
    fn a_streak_lasts_until_the_day_is_over() {
        let usage = kept(&[3, 4, 5]);
        assert_eq!(usage.streak(day(5)), Streak { current: 3, longest: 3, kept_today: true });
        assert_eq!(usage.streak(day(6)), Streak { current: 3, longest: 3, kept_today: false });
        assert_eq!(usage.streak(day(7)).current, 3, "the sixth is forgiven");
        assert_eq!(usage.streak(day(8)), Streak { current: 0, longest: 3, kept_today: false });
        assert_eq!(Usage::default().streak(day(1)), Streak::default());
    }

    #[test]
    fn one_missed_day_in_seven_is_forgiven() {
        // The fourth and the eleventh are seven days apart.
        let usage = kept(&[1, 2, 3, 5, 6, 7, 8, 9, 10, 12]);
        assert_eq!(usage.streak(day(12)).current, 10);
        // The tenth is not.
        let usage = kept(&[1, 2, 3, 5, 6, 7, 8, 9, 11]);
        assert_eq!(usage.streak(day(11)), Streak { current: 1, longest: 8, kept_today: true });
        let marks: Vec<Mark> = usage.marks(day(12), 12).into_iter().map(|m| m.1).collect();
        assert_eq!(marks[3], Mark::Forgiven);
        assert_eq!(marks[9], Mark::Missed);
        assert_eq!(marks[11], Mark::Open);
        // Two in a row are not either.
        assert_eq!(kept(&[1, 2, 5]).streak(day(5)).current, 1);
    }

    #[test]
    fn five_minutes_of_reading_or_a_session_keep_a_day() {
        let mut usage = Usage::default();
        usage.add_time(day(1), Area::Read, READING_KEEPS - 1);
        usage.add_time(day(1), Area::Vespers, 900);
        assert!(!usage.kept(day(1)));
        usage.add_time(day(1), Area::Read, 1);
        assert!(usage.kept(day(1)));
        usage.finish_session(day(2), 3);
        assert_eq!(usage.streak(day(2)).current, 2);
    }

    #[test]
    fn earlier_streaks_are_taken_over_once() {
        let mut usage = Usage::default();
        usage.adopt_offices([day(1), day(2), day(3)].iter());
        usage.adopt_offices([day(1), day(2), day(3)].iter());
        assert_eq!(usage.day(day(1)).offices, 1);
        // Dated a day ahead, and joined to the offices.
        usage.adopt_memorize(4, 40, Some(day(7)), day(6));
        assert_eq!(usage.streak(day(6)), Streak { current: 6, longest: 40, kept_today: true });
        usage.adopt_memorize(4, 40, Some(day(9)), day(9));
        assert!(!usage.kept(day(9)));
    }

    #[test]
    fn two_open_copies_keep_each_others_time() {
        let mut first = Usage::load();
        let mut second = Usage::load();
        first.add_time(day(1), Area::Vespers, 600);
        first.save(day(1));
        second.add_time(day(1), Area::Vespers, 30);
        second.finish_office(day(1));
        second.save(day(1));
        first.add_time(day(1), Area::Read, 5);
        first.save(day(1));
        first.save(day(1));
        let expected = Day { vespers: 630, read: 5, offices: 1, ..Day::default() };
        assert_eq!(Usage::load().day(day(1)), expected);
    }

    #[test]
    fn old_days_are_let_go_but_not_the_streak() {
        let mut usage = Usage::default();
        let first = day(1);
        for date in first.iter_days().take(1000) {
            usage.finish_office(date);
            usage.add_time(date, Area::Read, 654);
        }
        let last = first + Days::new(999);
        let before = usage.streak(last);
        usage.save(last);
        assert_eq!(usage.days.len(), DAYS_KEPT as usize + 1);
        assert_eq!(usage.streak(last), before);
        assert_eq!(before.current, 1000);
        let offices: Vec<_> = first.iter_days().take(1000).collect();
        usage.adopt_offices(offices.iter());
        assert_eq!(usage.streak(last), before, "nothing comes back");
        assert_eq!(Usage::load(), usage);
        let size = serde_json::to_string(&usage).unwrap().len();
        assert!(size < 32_000, "{size} bytes");
    }

    #[test]
    fn trends_compare_with_the_time_before() {
        let mut usage = Usage::default();
        for date in day(1).iter_days().take(14) {
            let minutes = if date < day(8) { 10 } else { 15 };
            usage.add_time(date, Area::Read, minutes * 60);
        }
        usage.finish_office(day(8));
        let week = usage.trend(Span::Week, day(14));
        assert_eq!((week.bars.len(), week.average, week.change), (7, 900, Some(300)));
        assert_eq!(week.total.offices, 1);
        // Three days in, the average is over three days and has no past.
        let early = usage.trend(Span::Week, day(3));
        assert_eq!((early.average, early.change), (600, None));
        let month = usage.trend(Span::Month, day(14));
        assert_eq!((month.bars.len(), month.average, month.change), (30, 750, None));
        let year = usage.trend(Span::Year, day(14));
        assert_eq!(year.bars.len(), 12);
        assert_eq!(year.bars[11], Bar { from: day(1), to: day(14), seconds: 750 });
        assert_eq!(Usage::default().trend(Span::Year, day(14)).average, 0);
    }

    #[test]
    fn only_time_in_use_is_counted() {
        let start = Instant::now();
        let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let patience = Duration::from_secs(12);
        let mut clock = Clock::new(start, true);
        assert_eq!(clock.take(at(5.6), patience), 5);
        assert_eq!(clock.take(at(10.5), patience), 5, "parts of a second add up");
        assert_eq!(clock.take(at(15.5), patience), 2, "nothing touched for a while");
        assert_eq!(clock.take(at(20.5), patience), 0);
        clock.input.set(at(22.0));
        assert_eq!(clock.take(at(25.5), patience), 5);
        clock.set_in_front(false, at(25.5));
        assert_eq!(clock.take(at(30.5), patience), 0, "in the background");
        clock.set_in_front(true, at(30.5));
        assert_eq!(clock.take(at(35.5), patience), 5);
        clock.input.set(at(5000.0));
        assert_eq!(clock.take(at(5000.0), patience), 5, "the machine slept");
    }

    #[test]
    fn files_with_less_in_them_still_open() {
        assert_eq!(serde_json::from_str::<Usage>("{}").unwrap(), Usage::default());
        let usage: Usage = serde_json::from_str(r#"{"days":{"2026-12-01":{"r":320}}}"#).unwrap();
        assert!(usage.kept(day(1)));
    }
}
