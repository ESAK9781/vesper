//! Vespers: a short daily office of Scripture, memory and prayer.
//!
//! Every part and its length is configurable; the presets are ordinary
//! settings with sensible values filled in. The reading plan advances when an
//! office is finished rather than with the calendar, so a missed day is simply
//! picked up again instead of piling up.

use crate::memorize::prayers::{BuiltinPrayer, find_prayer};
use crate::models::{LanguageCode, PassageRef, TranslationInfo};
use crate::platform::{self, fs};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Unhurried, prayerful reading speed.
const WORDS_PER_MINUTE: u32 = 190;
const SECONDS_PER_REVIEW: u32 = 60;
/// A verse or prayer is short but not hurried past.
const PAUSE_SECONDS: u32 = 20;

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Preset {
    Brief,
    Standard,
    Full,
    /// Anything the reader has adjusted by hand.
    Custom,
}

impl Preset {
    pub const TIMED: [Preset; 3] = [Preset::Brief, Preset::Standard, Preset::Full];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Brief => "5 minutes",
            Preset::Standard => "15 minutes",
            Preset::Full => "30 minutes",
            Preset::Custom => "Custom",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Brief => "A verse, a short reading and a prayer",
            Preset::Standard => "Adds an evening psalm and memory work",
            Preset::Full => "Longer readings, more review, two prayers",
            Preset::Custom => "Your own arrangement",
        }
    }
}

/// One movement of the office, in the order it is prayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Part {
    Verse,
    /// A prayer to begin with; `Prayer` ends the office.
    OpeningPrayer,
    Psalm,
    Reading,
    Memory,
    Prayer,
}

impl Part {
    pub const ALL: [Part; 6] = [
        Part::Verse,
        Part::OpeningPrayer,
        Part::Psalm,
        Part::Reading,
        Part::Memory,
        Part::Prayer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Part::Verse => "Verse of the day",
            Part::Psalm => "Evening psalm",
            Part::Reading => "Reading",
            Part::Memory => "Memory",
            Part::OpeningPrayer => "Opening prayer",
            Part::Prayer => "Closing prayer",
        }
    }
}

/// Where the daily reading comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Plan {
    Gospels,
    NewTestament,
    Wisdom,
    /// Old and New Testament side by side.
    BothTestaments,
    WholeBible,
    /// Books picked by the reader, by id, in canonical order.
    Books(Vec<String>),
}

impl Plan {
    pub const BUILT_IN: [Plan; 5] = [
        Plan::Gospels,
        Plan::NewTestament,
        Plan::Wisdom,
        Plan::BothTestaments,
        Plan::WholeBible,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Plan::Gospels => "The four Gospels",
            Plan::NewTestament => "New Testament",
            Plan::Wisdom => "Wisdom books",
            Plan::BothTestaments => "Old and New together",
            Plan::WholeBible => "Whole Bible",
            Plan::Books(_) => "Books I choose",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Plan::Gospels => "Matthew to John",
            Plan::NewTestament => "Matthew to Revelation",
            Plan::Wisdom => "Job, Proverbs, Ecclesiastes, Song of Songs",
            Plan::BothTestaments => "The New Testament spread through the Old",
            Plan::WholeBible => "Genesis to Revelation",
            Plan::Books(_) => "One book or several, in order",
        }
    }

    /// Every chapter of the plan, in reading order.
    pub fn chapters(&self) -> Vec<(&'static str, u16)> {
        let books = |ids: &[&str]| -> Vec<(&'static str, u16)> {
            chapter_words()
                .iter()
                .filter(|(id, _)| ids.contains(&id.as_str()))
                .flat_map(|(id, words)| (1..=words.len() as u16).map(move |c| (id.as_str(), c)))
                .collect()
        };
        let range = |from: usize, to: usize| -> Vec<(&'static str, u16)> {
            let ids: Vec<&str> = chapter_words()[from..to].iter().map(|b| b.0.as_str()).collect();
            books(&ids)
        };
        const NEW_TESTAMENT: usize = 39;
        match self {
            Plan::Gospels => range(NEW_TESTAMENT, NEW_TESTAMENT + 4),
            Plan::NewTestament => range(NEW_TESTAMENT, 66),
            Plan::Wisdom => books(&["JOB", "PRO", "ECC", "SNG"]),
            Plan::WholeBible => range(0, 66),
            Plan::BothTestaments => {
                let (old, new) = (range(0, NEW_TESTAMENT), range(NEW_TESTAMENT, 66));
                let mut out = Vec::with_capacity(old.len() + new.len());
                let mut taken = 0;
                for (i, chapter) in old.iter().enumerate() {
                    out.push(*chapter);
                    let due = (i + 1) * new.len() / old.len();
                    out.extend_from_slice(&new[taken..due]);
                    taken = due;
                }
                out
            }
            Plan::Books(ids) => {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                books(&ids)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub preset: Preset,
    pub parts: Vec<Part>,
    pub plan: Plan,
    /// How long the reading should take; whole chapters are chosen to fit.
    pub reading_minutes: u32,
    pub memory_items: u32,
    /// Prayers to choose from, each in one language, as `id::language`. The
    /// languages of one prayer are said together.
    pub prayers: Vec<String>,
    pub prayers_per_day: u32,
    /// Only read, from settings that had one language for every prayer.
    #[serde(skip_serializing)]
    prayer_language: Option<LanguageCode>,
    /// For the verse of the day; follows the reader when not set.
    pub verse_translation: Option<TranslationInfo>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            preset: Preset::Standard,
            parts: Vec::new(),
            plan: Plan::Gospels,
            reading_minutes: 0,
            memory_items: 0,
            prayers: ["lords-prayer", "glory-be", "st-francis", "apostles-creed"]
                .map(|id| prayer_key(id, "eng"))
                .to_vec(),
            prayers_per_day: 1,
            prayer_language: None,
            verse_translation: None,
        };
        settings.apply_preset(Preset::Standard);
        settings
    }
}

impl Settings {
    /// Fills in lengths and parts, leaving the plan and prayers as chosen.
    pub fn apply_preset(&mut self, preset: Preset) {
        let (parts, reading, memory, prayers) = match preset {
            Preset::Brief => (vec![Part::Verse, Part::Reading, Part::Prayer], 3, 0, 1),
            Preset::Standard => (Part::ALL.to_vec(), 7, 2, 1),
            Preset::Full => (Part::ALL.to_vec(), 16, 5, 2),
            Preset::Custom => {
                self.preset = Preset::Custom;
                return;
            }
        };
        self.preset = preset;
        self.parts = parts;
        self.reading_minutes = reading;
        self.memory_items = memory;
        self.prayers_per_day = prayers;
    }

    pub fn has(&self, part: Part) -> bool {
        self.parts.contains(&part)
    }

    pub fn toggle_part(&mut self, part: Part) {
        self.preset = Preset::Custom;
        if self.has(part) {
            self.parts.retain(|p| *p != part);
        } else {
            self.parts.push(part);
            self.memory_items = self.memory_items.max(1);
        }
    }

    pub fn has_prayer(&self, id: &str, language: &str) -> bool {
        self.prayers.contains(&prayer_key(id, language))
    }

    /// Adds or removes a prayer in one language.
    pub fn toggle_prayer(&mut self, id: &str, language: &str) {
        let key = prayer_key(id, language);
        if self.prayers.contains(&key) {
            self.prayers.retain(|p| *p != key);
        } else {
            self.prayers.push(key);
        }
    }

    /// The chosen prayers without their languages, in the order added.
    pub fn prayer_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = Vec::new();
        for key in &self.prayers {
            let id = key.split("::").next().unwrap_or(key);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// Brings settings from earlier versions up to date.
    fn migrate(&mut self) {
        if let Some(language) = self.prayer_language.take() {
            for key in &mut self.prayers {
                if !key.contains("::") {
                    let known = find_prayer(key, &language).is_some();
                    *key = prayer_key(key, if known { &language.0 } else { "eng" });
                }
            }
        }
        // The timed presets now begin with a prayer as well.
        self.apply_preset(self.preset);
    }

    /// Moves a part one place earlier or later.
    pub fn move_part(&mut self, part: Part, later: bool) {
        let Some(at) = self.parts.iter().position(|p| *p == part) else {
            return;
        };
        let to = if later { at + 1 } else { at.wrapping_sub(1) };
        if to < self.parts.len() {
            self.parts.swap(at, to);
            self.preset = Preset::Custom;
        }
    }
}

// ---------------------------------------------------------------------------
// Today's office
// ---------------------------------------------------------------------------

pub fn prayer_key(id: &str, language: &str) -> String {
    format!("{id}::{language}")
}

pub fn prayer_by_key(key: &str) -> Option<&'static BuiltinPrayer> {
    let (id, language) = key.split_once("::")?;
    find_prayer(id, &LanguageCode(language.into()))
}

/// What one part asks for today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub part: Part,
    pub seconds: u32,
    /// Chapters to read, in King James numbering.
    #[serde(default)]
    pub passages: Vec<PassageRef>,
    /// Prayers as in [`Settings::prayers`].
    #[serde(default)]
    pub prayers: Vec<String>,
    #[serde(default)]
    pub done: bool,
}

/// The office arranged for one evening. Kept on disk, so it does not change
/// halfway through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Office {
    pub date: NaiveDate,
    pub steps: Vec<Step>,
    /// The chapter or prayer reached in the first part still to do.
    #[serde(default)]
    pub page: usize,
    #[serde(default)]
    pub finished: bool,
}

impl Step {
    pub fn minutes(&self) -> u32 {
        to_minutes(self.seconds)
    }

    /// Passages to review in a memory part.
    pub fn reviews(&self) -> u32 {
        self.seconds / SECONDS_PER_REVIEW
    }
}

impl Office {
    pub fn minutes(&self) -> u32 {
        to_minutes(self.steps.iter().map(|s| s.seconds).sum())
    }

    pub fn started(&self) -> bool {
        self.steps.iter().any(|s| s.done)
    }

    /// Index of the first part still to do.
    pub fn next_step(&self) -> Option<usize> {
        self.steps.iter().position(|s| !s.done)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vespers {
    pub settings: Settings,
    pub today: Option<Office>,
    /// Chapters finished in the current plan.
    pub plan_position: usize,
    /// Psalms finished; starts over after 150.
    pub psalm_position: usize,
    /// Offices finished, which rotates the prayers.
    pub offices: usize,
    /// Minutes kept on each finished day.
    pub history: BTreeMap<NaiveDate, u32>,
}

/// The day an office belongs to: after midnight it is still the same evening.
pub fn office_date(now: DateTime<Local>) -> NaiveDate {
    (now - Duration::hours(4)).date_naive()
}

impl Vespers {
    fn path() -> PathBuf {
        platform::data_dir()
            .unwrap_or_else(platform::temp_dir)
            .join("bible-app")
            .join("vespers.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|json| Self::from_json(&json))
            .unwrap_or_default()
    }

    fn from_json(json: &str) -> Option<Self> {
        let mut vespers: Self = serde_json::from_str(json).ok()?;
        vespers.settings.migrate();
        // An office arranged by an earlier version names prayers differently.
        if vespers.today.as_ref().is_some_and(|t| {
            t.steps.iter().flat_map(|s| &s.prayers).any(|p| !p.contains("::"))
        }) {
            vespers.today = None;
        }
        Some(vespers)
    }

    pub fn save(&self) {
        crate::prefs::write_json(&Self::path(), self);
    }

    /// Arranges the office for `date` unless that has happened already.
    /// `due` is how many memory items are waiting.
    pub fn prepare(&mut self, date: NaiveDate, due: usize) -> &Office {
        if self.today.as_ref().is_none_or(|t| t.date != date) {
            self.today = Some(self.arrange(date, due));
        }
        self.today.as_ref().expect("just arranged")
    }

    /// Rebuilds today's office after a change of settings. Parts already done
    /// stay done.
    pub fn rearrange(&mut self, date: NaiveDate, due: usize) {
        let before = self.today.take().filter(|t| t.date == date);
        let mut office = self.arrange(date, due);
        if let Some(before) = before {
            if before.finished {
                self.today = Some(before);
                return;
            }
            for step in &mut office.steps {
                if let Some(old) = before.steps.iter().find(|s| s.part == step.part && s.done) {
                    *step = old.clone();
                }
            }
        }
        self.today = Some(office);
    }

    fn arrange(&self, date: NaiveDate, due: usize) -> Office {
        let settings = &self.settings;
        let steps = settings
            .parts
            .iter()
            .filter_map(|&part| {
                let mut step = Step {
                    part,
                    seconds: 0,
                    passages: Vec::new(),
                    prayers: Vec::new(),
                    done: false,
                };
                match part {
                    Part::Verse => {
                        step.seconds = PAUSE_SECONDS + seconds_for(count_words(&verse_of_the_day(date).text));
                    }
                    Part::Psalm => {
                        let psalm = (self.psalm_position % 150) as u16 + 1;
                        step.passages = vec![PassageRef::chapter("PSA", psalm)];
                        step.seconds = seconds_for(words_in("PSA", psalm));
                    }
                    Part::Reading => {
                        let (passages, words) = self.next_reading();
                        if passages.is_empty() {
                            return None;
                        }
                        step.passages = passages;
                        step.seconds = seconds_for(words);
                    }
                    Part::Memory => {
                        let items = settings.memory_items.min(due as u32);
                        if items == 0 {
                            return None;
                        }
                        step.seconds = items * SECONDS_PER_REVIEW;
                    }
                    Part::OpeningPrayer | Part::Prayer => {
                        step.prayers = self.prayers_for_today(part);
                        if step.prayers.is_empty() {
                            return None;
                        }
                        step.seconds = step
                            .prayers
                            .iter()
                            .map(|key| {
                                let text = prayer_by_key(key).map_or("", |p| p.text);
                                PAUSE_SECONDS + seconds_for(count_words(text))
                            })
                            .sum();
                    }
                }
                Some(step)
            })
            .collect();
        Office {
            date,
            steps,
            page: 0,
            finished: false,
        }
    }

    /// Whole chapters filling the reading time: always one, then as many as
    /// bring the total closest to it. Returns them with their word count.
    fn next_reading(&self) -> (Vec<PassageRef>, u32) {
        let chapters = self.settings.plan.chapters();
        if chapters.is_empty() {
            return (Vec::new(), 0);
        }
        let budget = self.settings.reading_minutes * WORDS_PER_MINUTE;
        let start = self.plan_position % chapters.len();
        let mut words = 0;
        let mut passages = Vec::new();
        for (book, chapter) in &chapters[start..] {
            let more = words_in(book, *chapter);
            let overshoot = (words + more).saturating_sub(budget);
            if !passages.is_empty() && overshoot > budget.saturating_sub(words) {
                break;
            }
            words += more;
            passages.push(PassageRef::chapter(*book, *chapter));
            if words >= budget {
                break;
            }
        }
        (passages, words)
    }

    /// The next prayers in turn, in every language chosen for them. The office
    /// opens and closes with different ones where there are enough.
    fn prayers_for_today(&self, part: Part) -> Vec<String> {
        let ids = self.settings.prayer_ids();
        let count = (self.settings.prayers_per_day as usize).min(ids.len());
        let both = self.settings.has(Part::OpeningPrayer) && self.settings.has(Part::Prayer);
        let per_office = if both { 2 * count } else { count };
        let from = self.offices * per_office + if both && part == Part::Prayer { count } else { 0 };
        (0..count)
            .map(|i| ids[(from + i) % ids.len()])
            .flat_map(|id| {
                let ours = move |key: &&String| key.split("::").next() == Some(id);
                self.settings.prayers.iter().filter(ours).cloned()
            })
            .collect()
    }

    /// Marks a part done. Finishing the last one closes the office, moves the
    /// plan on and returns `true`.
    pub fn complete_step(&mut self, index: usize) -> bool {
        let plan_length = self.settings.plan.chapters().len().max(1);
        let Some(today) = &mut self.today else {
            return false;
        };
        let Some(step) = today.steps.get_mut(index) else {
            return false;
        };
        if !step.done {
            step.done = true;
            today.page = 0;
            match step.part {
                Part::Psalm => self.psalm_position = (self.psalm_position + 1) % 150,
                Part::Reading => {
                    self.plan_position = (self.plan_position + step.passages.len()) % plan_length;
                }
                _ => {}
            }
        }
        if today.finished || today.next_step().is_some() {
            return false;
        }
        today.finished = true;
        self.offices += 1;
        self.history.insert(today.date, today.minutes());
        true
    }

    /// Changes the plan and starts it from the beginning.
    pub fn set_plan(&mut self, plan: Plan) {
        if self.settings.plan != plan {
            self.settings.plan = plan;
            self.plan_position = 0;
        }
    }

    /// Consecutive evenings kept, counting back from `date` or the day before.
    pub fn streak(&self, date: NaiveDate) -> u32 {
        let mut day = if self.history.contains_key(&date) {
            date
        } else {
            date - Duration::days(1)
        };
        let mut streak = 0;
        while self.history.contains_key(&day) {
            streak += 1;
            day -= Duration::days(1);
        }
        streak
    }

    /// (chapters read, chapters in the plan)
    pub fn plan_progress(&self) -> (usize, usize) {
        let total = self.settings.plan.chapters().len();
        (self.plan_position.min(total), total)
    }
}

// ---------------------------------------------------------------------------
// Reference data
// ---------------------------------------------------------------------------

/// Words in each chapter of the King James Bible, by book in canonical order.
fn chapter_words() -> &'static [(String, Vec<u16>)] {
    static WORDS: OnceLock<Vec<(String, Vec<u16>)>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut words: HashMap<String, Vec<u16>> =
            serde_json::from_str(include_str!("../data/vespers/chapter_words.json"))
                .expect("bundled word counts are valid");
        crate::bible_api::helloao::CANON
            .iter()
            .filter_map(|(id, _)| words.remove_entry(*id))
            .collect()
    })
}

fn words_in(book: &str, chapter: u16) -> u32 {
    chapter_words()
        .iter()
        .find(|(id, _)| id == book)
        .and_then(|(_, chapters)| chapters.get(chapter as usize - 1))
        .copied()
        .unwrap_or(600)
        .into()
}

fn count_words(text: &str) -> u32 {
    text.split_whitespace().count() as u32
}

fn seconds_for(words: u32) -> u32 {
    words * 60 / WORDS_PER_MINUTE
}

fn to_minutes(seconds: u32) -> u32 {
    ((seconds + 30) / 60).max(1)
}

/// A verse chosen for one day, with its King James text for when the reader's
/// own translation is not at hand.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DailyVerse {
    pub book: String,
    pub chapter: u16,
    pub start: u16,
    pub end: u16,
    pub text: String,
}

impl DailyVerse {
    pub fn passage(&self) -> PassageRef {
        PassageRef::verse_range(self.book.clone(), self.chapter, self.start, self.end)
    }
}

pub fn verse_of_the_day(date: NaiveDate) -> &'static DailyVerse {
    static VERSES: OnceLock<Vec<DailyVerse>> = OnceLock::new();
    let verses = VERSES.get_or_init(|| {
        serde_json::from_str(include_str!("../data/vespers/verses.json"))
            .expect("bundled verses are valid")
    });
    &verses[date.num_days_from_ce() as usize % verses.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn finish(v: &mut Vespers, date: NaiveDate) {
        let steps = v.prepare(date, 10).steps.len();
        for i in 0..steps {
            assert_eq!(v.complete_step(i), i + 1 == steps);
        }
    }

    #[test]
    fn plans_cover_what_they_say() {
        assert_eq!(Plan::Gospels.chapters().len(), 89);
        assert_eq!(Plan::NewTestament.chapters().len(), 260);
        assert_eq!(Plan::WholeBible.chapters().len(), 1189);
        assert_eq!(Plan::Wisdom.chapters().len(), 42 + 31 + 12 + 8);
        let mut both = Plan::BothTestaments.chapters();
        assert_eq!(both.last(), Some(&("REV", 22)));
        both.sort();
        both.dedup();
        assert_eq!(both.len(), 1189);
        assert_eq!(Plan::Books(vec!["JUD".into(), "RUT".into()]).chapters().len(), 5);
        assert!(Plan::Books(vec![]).chapters().is_empty());
    }

    #[test]
    fn presets_come_close_to_their_time_on_average() {
        for (preset, wanted) in [(Preset::Brief, 5.0), (Preset::Standard, 15.0), (Preset::Full, 30.0)] {
            for plan in Plan::BUILT_IN {
                let mut v = Vespers::default();
                v.settings.apply_preset(preset);
                v.set_plan(plan.clone());
                let mut date = day(1);
                let mut total = 0;
                for _ in 0..60 {
                    total += v.prepare(date, 10).minutes();
                    finish(&mut v, date);
                    date += Duration::days(1);
                }
                let average = total as f32 / 60.0;
                assert!(
                    (average - wanted).abs() <= wanted * 0.25,
                    "{preset:?} with {plan:?} takes {average} minutes"
                );
            }
        }
    }

    #[test]
    fn an_unfinished_office_remembers_its_page() {
        let mut v = Vespers::default();
        v.prepare(day(1), 0);
        v.complete_step(0);
        v.today.as_mut().unwrap().page = 1;
        let mut later = Vespers::from_json(&serde_json::to_string(&v).unwrap()).unwrap();
        let today = later.prepare(day(1), 0);
        assert_eq!((today.next_step(), today.page), (Some(1), 1));
        later.complete_step(1);
        assert_eq!(later.today.unwrap().page, 0);
    }

    #[test]
    fn missed_days_do_not_skip_readings() {
        let mut v = Vespers::default();
        let first = v.prepare(day(1), 0).clone();
        let later = v.prepare(day(9), 0).clone();
        assert_eq!(first.steps[1..], later.steps[1..], "all but the verse of the day");
        finish(&mut v, day(9));
        assert_ne!(v.prepare(day(10), 0).steps, later.steps);
    }

    #[test]
    fn office_is_stable_and_keeps_finished_parts() {
        let mut v = Vespers::default();
        v.prepare(day(1), 5);
        v.complete_step(0);
        let reading = v.today.clone().unwrap().steps[3].clone();
        assert_eq!(v.prepare(day(1), 0).steps[3], reading);
        v.settings.toggle_part(Part::Memory);
        v.rearrange(day(1), 5);
        let today = v.today.as_ref().unwrap();
        assert!(today.steps[0].done);
        assert!(today.steps.iter().all(|s| s.part != Part::Memory));
        assert_eq!(v.settings.preset, Preset::Custom);
    }

    #[test]
    fn streak_counts_back_from_yesterday() {
        let mut v = Vespers::default();
        for d in [1, 3, 4, 5] {
            finish(&mut v, day(d));
        }
        assert_eq!(v.streak(day(5)), 3);
        assert_eq!(v.streak(day(6)), 3);
        assert_eq!(v.streak(day(7)), 0);
    }

    #[test]
    fn nothing_to_review_drops_the_part() {
        let mut v = Vespers::default();
        assert!(v.prepare(day(1), 0).steps.iter().all(|s| s.part != Part::Memory));
    }

    #[test]
    fn parts_can_be_reordered() {
        let mut s = Settings::default();
        s.move_part(Part::Prayer, false);
        assert_eq!(s.parts[4], Part::Prayer);
        s.move_part(Part::Verse, false);
        assert_eq!(s.parts[0], Part::Verse);
    }

    #[test]
    fn office_opens_and_closes_with_prayer() {
        let mut v = Vespers::default();
        let steps = v.prepare(day(1), 5).steps.clone();
        assert_eq!((steps[1].part, steps.last().unwrap().part), (Part::OpeningPrayer, Part::Prayer));
        assert_eq!(steps[1].prayers, ["lords-prayer::eng"]);
        assert_eq!(steps.last().unwrap().prayers, ["glory-be::eng"]);
        v.settings.toggle_prayer("lords-prayer", "lat");
        v.rearrange(day(1), 5);
        assert_eq!(v.today.unwrap().steps[1].prayers, ["lords-prayer::eng", "lords-prayer::lat"]);
    }

    #[test]
    fn older_settings_are_carried_over() {
        let old = r#"{"settings":{"preset":"Standard","parts":["Verse","Psalm","Reading","Memory","Prayer"],
            "prayers":["lords-prayer","glory-be"],"prayer_language":"lat"},"plan_position":7}"#;
        let v = Vespers::from_json(old).unwrap();
        assert_eq!(v.settings.prayers, ["lords-prayer::lat", "glory-be::lat"]);
        assert_eq!(v.settings.parts, Part::ALL);
        assert_eq!(v.plan_position, 7);
        assert_eq!(Vespers::from_json(&serde_json::to_string(&v).unwrap()), Some(v));
    }

    #[test]
    fn verses_of_the_day_are_usable() {
        let mut seen = std::collections::HashSet::new();
        for i in 0..348 {
            let verse = verse_of_the_day(day(1) + Duration::days(i));
            assert!(!verse.text.is_empty() && verse.end >= verse.start);
            seen.insert(verse.passage().storage_key());
        }
        assert_eq!(seen.len(), 348, "no repeats within a cycle");
    }
}
