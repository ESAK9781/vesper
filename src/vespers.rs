//! Vespers: a short daily office of Scripture, memory and prayer.
//!
//! Every part and its length is configurable; the presets are ordinary
//! settings with sensible values filled in. The reading plan advances when an
//! office is finished rather than with the calendar, so a missed day is simply
//! picked up again instead of piling up.

use crate::memorize::prayers::{BuiltinPrayer, find_prayer};
use crate::models::{LanguageCode, PassageRef, TranslationInfo};
use crate::pace::{Kind, Pace};
use crate::platform::{self, fs};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Unhurried, prayerful reading speed.
const WORDS_PER_MINUTE: u32 = 190;
/// Only for offices arranged before reviews were counted.
const SECONDS_PER_REVIEW: u32 = 60;
/// A verse or prayer is short but not hurried past.
const PAUSE_SECONDS: u32 = 20;
/// The reading never shrinks below this, however long the rest is.
const SHORTEST_READING: u32 = 60;
/// A piece of a chapter this short is not left for another day.
const SCRAP_WORDS: u32 = 110;

// ---------------------------------------------------------------------------
// The time of day
// ---------------------------------------------------------------------------

/// The office is the same all day; only its names follow the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeOfDay {
    Morning,
    Midday,
    Evening,
}

impl TimeOfDay {
    pub fn now() -> Self {
        Self::at(Local::now().hour())
    }

    pub fn at(hour: u32) -> Self {
        match hour {
            4..=11 => TimeOfDay::Morning,
            12..=16 => TimeOfDay::Midday,
            _ => TimeOfDay::Evening,
        }
    }

    pub fn greeting(self) -> &'static str {
        match self {
            TimeOfDay::Morning => "Good morning",
            TimeOfDay::Midday => "Good afternoon",
            TimeOfDay::Evening => "Good evening",
        }
    }

    /// Heads the schedule.
    pub fn heading(self) -> &'static str {
        match self {
            TimeOfDay::Morning => "This morning",
            TimeOfDay::Midday => "This afternoon",
            TimeOfDay::Evening => "Tonight",
        }
    }
}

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

    /// How long the whole office is to take.
    pub fn minutes(self) -> Option<u32> {
        match self {
            Preset::Brief => Some(5),
            Preset::Standard => Some(15),
            Preset::Full => Some(30),
            Preset::Custom => None,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Brief => "A verse, a short reading and a prayer",
            Preset::Standard => "Adds a psalm and memory work",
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

    pub fn label(self, time: TimeOfDay) -> &'static str {
        match self {
            Part::Verse => "Verse of the day",
            Part::Psalm => match time {
                TimeOfDay::Morning => "Morning psalm",
                TimeOfDay::Midday => "Midday psalm",
                TimeOfDay::Evening => "Evening psalm",
            },
            Part::Reading => "Reading",
            Part::Memory => "Memory",
            Part::OpeningPrayer => "Opening prayer",
            Part::Prayer => "Closing prayer",
        }
    }

    fn kind(self) -> Kind {
        match self {
            Part::Verse => Kind::Verse,
            Part::OpeningPrayer | Part::Prayer => Kind::Prayer,
            Part::Psalm => Kind::Psalm,
            Part::Reading => Kind::Reading,
            Part::Memory => Kind::Memory,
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
            canon()
                .iter()
                .filter(|(id, _)| ids.contains(&id.as_str()))
                .flat_map(|(id, chapters)| (1..=chapters.len() as u16).map(move |c| (id.as_str(), c)))
                .collect()
        };
        let range = |from: usize, to: usize| -> Vec<(&'static str, u16)> {
            let ids: Vec<&str> = canon()[from..to].iter().map(|b| b.0.as_str()).collect();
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
    /// How long the reading should take in an arrangement of one's own. With a
    /// timed preset it takes what the other parts leave.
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
    /// How long it should take this reader.
    pub seconds: u32,
    /// Chapters to read, or parts of them, in King James numbering.
    #[serde(default)]
    pub passages: Vec<PassageRef>,
    /// The last chapter goes on at this verse another day; 0 if it is finished.
    #[serde(default)]
    pub resume: u16,
    #[serde(default)]
    pub words: u32,
    /// Seconds it would take at the usual pace.
    #[serde(default)]
    pub usual: u32,
    /// Seconds spent on it so far.
    #[serde(default)]
    pub spent: u32,
    /// Passages to review in a memory part.
    #[serde(default)]
    pub reviews: u32,
    /// Prayers as in [`Settings::prayers`].
    #[serde(default)]
    pub prayers: Vec<String>,
    #[serde(default)]
    pub done: bool,
}

/// The office arranged for one day. Kept on disk, so it does not change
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
    fn new(part: Part) -> Self {
        Self {
            part,
            seconds: 0,
            passages: Vec::new(),
            resume: 0,
            words: 0,
            usual: 0,
            spent: 0,
            reviews: 0,
            prayers: Vec::new(),
            done: false,
        }
    }

    pub fn minutes(&self) -> u32 {
        to_minutes(self.seconds)
    }

    /// Passages to review in a memory part.
    pub fn reviews(&self) -> u32 {
        if self.reviews > 0 { self.reviews } else { self.seconds / SECONDS_PER_REVIEW }
    }

    /// Chapters this brings to their end.
    pub fn chapters_finished(&self) -> usize {
        self.passages.len().saturating_sub(usize::from(self.resume > 0))
    }

    fn read(&mut self, choice: Choice) {
        self.words = choice.words;
        self.usual = seconds_for(choice.words);
        self.passages = choice.passages;
        self.resume = choice.resume;
    }

    fn asks_the_same(&self, other: &Step) -> bool {
        self.part == other.part
            && self.passages == other.passages
            && self.prayers == other.prayers
            && self.reviews == other.reviews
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
    /// The verse to go on at in the chapter after those; 0 for its beginning.
    pub plan_verse: u16,
    /// Psalms finished; starts over after 150.
    pub psalm_position: usize,
    /// As `plan_verse`, for a long psalm.
    pub psalm_verse: u16,
    /// Offices finished, which rotates the prayers.
    pub offices: usize,
    /// Minutes kept on each finished day.
    pub history: BTreeMap<NaiveDate, u32>,
    /// How long the parts take this reader.
    pub pace: Pace,
}

/// The day an office belongs to: after midnight it is still the same evening.
/// Streaks and time spent go by it as well.
pub fn office_date(now: DateTime<Local>) -> NaiveDate {
    (now - Duration::hours(4)).date_naive()
}

/// The day whose office and streak it is now.
pub fn today() -> NaiveDate {
    office_date(Local::now())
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
    /// `reviews` is how many seconds each of the passages to review should take.
    pub fn prepare(&mut self, date: NaiveDate, reviews: &[u32]) -> &Office {
        if self.today.as_ref().is_none_or(|t| t.date != date) {
            self.today = Some(self.arrange(date, reviews));
        }
        self.today.as_ref().expect("just arranged")
    }

    /// Rebuilds today's office after a change of settings. Parts already done
    /// stay done.
    pub fn rearrange(&mut self, date: NaiveDate, reviews: &[u32]) {
        let before = self.today.take().filter(|t| t.date == date);
        let mut office = self.arrange(date, reviews);
        if let Some(before) = before {
            if before.finished {
                self.today = Some(before);
                return;
            }
            for step in &mut office.steps {
                if let Some(old) = before.steps.iter().find(|s| s.part == step.part && s.done) {
                    *step = old.clone();
                } else if let Some(old) = before.steps.iter().find(|s| s.asks_the_same(step)) {
                    step.spent = old.spent;
                }
            }
        }
        self.today = Some(office);
    }

    /// The reading comes last, as it fills what the other parts leave of the
    /// time.
    fn arrange(&self, date: NaiveDate, reviews: &[u32]) -> Office {
        let settings = &self.settings;
        let total = settings.preset.minutes().map(|minutes| minutes * 60);
        let mut steps: Vec<Step> = settings
            .parts
            .iter()
            .filter_map(|&part| {
                let mut step = Step::new(part);
                match part {
                    Part::Verse => {
                        step.words = count_words(&verse_of_the_day(date).text);
                        step.usual = PAUSE_SECONDS + seconds_for(step.words);
                    }
                    Part::Psalm => step.read(self.next_psalm(total)),
                    Part::Reading => return Some(step),
                    Part::Memory => {
                        let ours = &reviews[..reviews.len().min(settings.memory_items as usize)];
                        if ours.is_empty() {
                            return None;
                        }
                        step.reviews = ours.len() as u32;
                        step.usual = ours.iter().sum();
                    }
                    Part::OpeningPrayer | Part::Prayer => {
                        step.prayers = self.prayers_for_today(part);
                        if step.prayers.is_empty() {
                            return None;
                        }
                        for key in &step.prayers {
                            let words = count_words(prayer_by_key(key).map_or("", |p| p.text));
                            step.words += words;
                            step.usual += PAUSE_SECONDS + seconds_for(words);
                        }
                    }
                }
                step.seconds = self.pace.seconds(part.kind(), step.usual);
                Some(step)
            })
            .collect();

        let taken: u32 = steps.iter().map(|s| s.seconds).sum();
        if let Some(step) = steps.iter_mut().find(|s| s.part == Part::Reading) {
            let wanted = match total {
                Some(total) => total.saturating_sub(taken).max(SHORTEST_READING),
                None => settings.reading_minutes * 60,
            };
            step.read(self.next_reading(wanted, slack(total.unwrap_or(taken + wanted))));
            step.seconds = self.pace.seconds(Kind::Reading, step.usual);
        }
        steps.retain(|s| s.part != Part::Reading || !s.passages.is_empty());
        Office { date, steps, page: 0, finished: false }
    }

    fn words_in_time(&self, kind: Kind, seconds: u32) -> u32 {
        self.pace.usual(kind, seconds) * WORDS_PER_MINUTE / 60
    }

    /// The next chapters of the plan, as close to `wanted` seconds as they get.
    fn next_reading(&self, wanted: u32, slack: u32) -> Choice {
        let chapters = self.settings.plan.chapters();
        if chapters.is_empty() {
            return Choice::default();
        }
        choose(
            &chapters[self.plan_position % chapters.len()..],
            self.plan_verse,
            self.words_in_time(Kind::Reading, wanted),
            self.words_in_time(Kind::Reading, slack),
        )
    }

    /// The next psalm. One that would take more than its share of the office
    /// is spread over several days.
    fn next_psalm(&self, total: Option<u32>) -> Choice {
        let psalm = (self.psalm_position % 150) as u16 + 1;
        let share = total.map_or(5 * 60, |total| (total * 3 / 10).max(2 * 60));
        let rest: u32 = sections("PSA", psalm, self.psalm_verse).iter().map(|s| s.words).sum();
        choose(
            &[("PSA", psalm)],
            self.psalm_verse,
            self.words_in_time(Kind::Psalm, share).min(rest),
            self.words_in_time(Kind::Psalm, slack(share)),
        )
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
            self.pace.record(step.part.kind(), step.words, step.usual, step.spent);
            match step.part {
                Part::Psalm => {
                    self.psalm_position = (self.psalm_position + step.chapters_finished()) % 150;
                    self.psalm_verse = step.resume;
                }
                Part::Reading => {
                    self.plan_position = (self.plan_position + step.chapters_finished()) % plan_length;
                    self.plan_verse = step.resume;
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
            self.restart_plan();
        }
    }

    pub fn restart_plan(&mut self) {
        (self.plan_position, self.plan_verse) = (0, 0);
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

/// Every chapter of the King James Bible, by book in canonical order: the first
/// verse of each section and its words, then the last verse. See
/// `scripts/chapter_sections.py`.
fn canon() -> &'static [(String, Vec<Vec<u16>>)] {
    static CHAPTERS: OnceLock<Vec<(String, Vec<Vec<u16>>)>> = OnceLock::new();
    CHAPTERS.get_or_init(|| {
        let mut books: HashMap<String, Vec<Vec<u16>>> =
            serde_json::from_str(include_str!("../data/vespers/chapters.json"))
                .expect("bundled sections are valid");
        crate::bible_api::helloao::CANON
            .iter()
            .filter_map(|(id, _)| books.remove_entry(*id))
            .collect()
    })
}

fn chapter_of(book: &str, chapter: u16) -> Option<&'static [u16]> {
    let (_, chapters) = canon().iter().find(|(id, _)| id == book)?;
    chapters.get(usize::from(chapter).checked_sub(1)?).map(Vec::as_slice)
}

/// Number of the last verse; `None` for books outside the King James canon.
pub fn last_verse(book: &str, chapter: u16) -> Option<u16> {
    chapter_of(book, chapter)?.last().copied()
}

/// Seconds a chapter usually takes to read.
pub fn chapter_seconds(book: &str, chapter: u16) -> u32 {
    const AVERAGE_WORDS: u32 = 600;
    let words = chapter_of(book, chapter)
        .map_or(AVERAGE_WORDS, |c| c[..c.len() - 1].iter().skip(1).step_by(2).map(|w| u32::from(*w)).sum());
    seconds_for(words)
}

/// Verses that belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Section {
    start: u16,
    end: u16,
    words: u32,
}

/// The sections of a chapter from verse `from` on, all of them for 0.
fn sections(book: &str, chapter: u16, from: u16) -> Vec<Section> {
    let Some(flat) = chapter_of(book, chapter) else {
        return Vec::new();
    };
    // After each section comes the start of the next, or the last verse.
    let next = |i: usize| if i + 3 < flat.len() { flat[i + 2] - 1 } else { flat[i + 2] };
    let all = (0..flat.len() - 1)
        .step_by(2)
        .map(|i| Section { start: flat[i], end: next(i), words: flat[i + 1].into() });
    let rest: Vec<Section> = all.clone().filter(|s| s.end >= from).collect();
    if rest.is_empty() { all.collect() } else { rest }
}

/// What to read next.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Choice {
    passages: Vec<PassageRef>,
    words: u32,
    /// As in [`Step::resume`].
    resume: u16,
}

/// How much closer to the time a break within a chapter has to come than the
/// end of a chapter, for the chapter to be divided.
fn slack(seconds: u32) -> u32 {
    (seconds / 12).clamp(20, 150)
}

/// The start of `chapters`, from verse `from` of the first, that comes closest
/// to `wanted` words. It ends with a chapter unless that would miss by `slack`
/// words more than a break between two sections.
fn choose(chapters: &[(&str, u16)], from: u16, wanted: u32, slack: u32) -> Choice {
    let mut best: Option<(u32, Choice)> = None;
    let mut before: Vec<PassageRef> = Vec::new();
    let mut words = 0;
    for (i, &(book, chapter)) in chapters.iter().enumerate() {
        let sections = sections(book, chapter, if i == 0 { from } else { 0 });
        let mut left: u32 = sections.iter().map(|s| s.words).sum();
        // Without its beginning, or without its end, a chapter is a range.
        let within = last_verse(book, chapter).is_some_and(|last| (2..=last).contains(&from));
        let first = if i == 0 && within { from } else { 1 };
        for section in &sections {
            words += section.words;
            left -= section.words;
            let mut cost = words.abs_diff(wanted);
            if left > 0 {
                cost += if left < SCRAP_WORDS { 3 * slack } else { slack };
            }
            if best.as_ref().is_none_or(|(least, _)| cost < *least) {
                let passage = if left == 0 && first == 1 {
                    PassageRef::chapter(book, chapter)
                } else {
                    PassageRef::verse_range(book, chapter, first, section.end)
                };
                let passages = before.iter().cloned().chain([passage]).collect();
                let resume = if left == 0 { 0 } else { section.end + 1 };
                best = Some((cost, Choice { passages, words, resume }));
            }
        }
        if words >= wanted {
            break;
        }
        before.push(if first == 1 {
            PassageRef::chapter(book, chapter)
        } else {
            PassageRef::verse_range(book, chapter, first, last_verse(book, chapter).unwrap_or(first))
        });
    }
    best.map(|(_, choice)| choice).unwrap_or_default()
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

/// The same for everyone on a calendar day: nothing but the date decides, by
/// the order of the bundled list. New verses go in by replacing old ones, as a
/// list of another length would move every day.
pub fn verse_of_the_day(date: NaiveDate) -> &'static DailyVerse {
    static VERSES: OnceLock<Vec<DailyVerse>> = OnceLock::new();
    let verses = VERSES.get_or_init(|| {
        serde_json::from_str(include_str!("../data/vespers/verses.json"))
            .expect("bundled verses are valid")
    });
    &verses[date.num_days_from_ce().rem_euclid(verses.len() as i32) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    /// Memory work waiting: each passage takes as long as John 3:16 does.
    const REVIEWS: [u32; 10] = [40; 10];

    fn finish(v: &mut Vespers, date: NaiveDate) {
        let steps = v.prepare(date, &REVIEWS).steps.len();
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

    /// The minutes of every office of a plan, from its beginning to its end.
    fn lengths(preset: Preset, plan: &Plan, pace: &Pace) -> Vec<f32> {
        let mut v = Vespers { pace: pace.clone(), ..Vespers::default() };
        v.settings.apply_preset(preset);
        v.set_plan(plan.clone());
        let mut date = day(1);
        let mut out = Vec::new();
        loop {
            let office = v.prepare(date, &REVIEWS);
            out.push(office.steps.iter().map(|s| s.seconds).sum::<u32>() as f32 / 60.0);
            let before = v.plan_position;
            finish(&mut v, date);
            if v.plan_position < before || (v.plan_position, v.plan_verse) == (0, 0) {
                // Whatever is left on the last day may be short.
                out.pop();
                return out;
            }
            date += Duration::days(1);
        }
    }

    #[test]
    fn every_office_keeps_to_its_time() {
        let mut slow = Pace::default();
        let mut quick = Pace::default();
        for _ in 0..15 {
            for kind in [Kind::Verse, Kind::Prayer, Kind::Psalm, Kind::Reading, Kind::Memory] {
                slow.record(kind, 0, 100, 140);
                quick.record(kind, 0, 100, 70);
            }
        }
        for (name, pace) in [("usual", Pace::default()), ("slow", slow), ("quick", quick)] {
            for preset in Preset::TIMED {
                let wanted = preset.minutes().unwrap() as f32;
                // The usual pace on every plan, the others on two.
                for plan in Plan::BUILT_IN {
                    if name != "usual" && !matches!(plan, Plan::Gospels | Plan::BothTestaments) {
                        continue;
                    }
                    let mut all = lengths(preset, &plan, &pace);
                    all.sort_by(f32::total_cmp);
                    let at = |share: f32| all[((all.len() - 1) as f32 * share) as usize];
                    let average = all.iter().sum::<f32>() / all.len() as f32;
                    println!(
                        "{name:5} {:10} {:22} {:4} days, average {average:4.1}, least {:4.1}, 5% {:4.1}, 95% {:4.1}, most {:4.1}",
                        preset.label(), plan.label(), all.len(), at(0.0), at(0.05), at(0.95), at(1.0),
                    );
                    assert!((average - wanted).abs() <= wanted * 0.06, "{average}");
                    let off = wanted * 0.12 + 1.0;
                    assert!(at(0.0) >= wanted - off && at(1.0) <= wanted + off, "{preset:?} {plan:?}");
                }
            }
        }
    }

    #[test]
    fn plans_are_read_without_gaps_or_repeats() {
        for preset in Preset::TIMED {
            let mut v = Vespers::default();
            v.settings.apply_preset(preset);
            v.set_plan(Plan::WholeBible);
            let mut read: HashMap<(String, u16), u16> = HashMap::new();
            let mut date = day(1);
            loop {
                let office = v.prepare(date, &REVIEWS).clone();
                let step = office.steps.iter().find(|s| s.part == Part::Reading).unwrap();
                for p in &step.passages {
                    let last = last_verse(&p.book_id, p.chapter).unwrap();
                    let (start, end) = p.selected_range().unwrap_or((1, last));
                    let reached = read.entry((p.book_id.clone(), p.chapter)).or_default();
                    assert_eq!(start, *reached + 1, "{}", p.storage_key());
                    assert!(end <= last);
                    *reached = end;
                }
                finish(&mut v, date);
                if (v.plan_position, v.plan_verse) == (0, 0) {
                    break;
                }
                date += Duration::days(1);
            }
            assert_eq!(read.len(), 1189);
            for ((book, chapter), reached) in read {
                assert_eq!(Some(reached), last_verse(&book, chapter), "{book} {chapter}");
            }
        }
    }

    #[test]
    fn a_long_psalm_is_spread_over_days() {
        let mut v = Vespers { psalm_position: 118, ..Vespers::default() };
        let mut parts = Vec::new();
        for d in 1..=4 {
            let step = v.prepare(day(d), &[]).steps[2].clone();
            assert!(step.seconds < 6 * 60, "{}", step.seconds);
            parts.push(step.passages[0].storage_key());
            finish(&mut v, day(d));
        }
        assert_eq!(parts, ["PSA:119:1-64", "PSA:119:65-120", "PSA:119:121-176", "PSA:120"]);
        assert_eq!((v.psalm_position, v.psalm_verse), (120, 0));
    }

    #[test]
    fn a_place_within_a_chapter_is_kept() {
        let mut v = Vespers { plan_position: 44, ..Vespers::default() };
        v.settings.apply_preset(Preset::Brief);
        assert_eq!(v.settings.plan.chapters()[44], ("LUK", 1));
        let first = v.prepare(day(1), &REVIEWS).steps[1].clone();
        assert!(first.resume > 1 && first.passages[0].verse == Some(1), "{first:?}");
        finish(&mut v, day(1));
        assert_eq!((v.plan_position, v.plan_verse), (44, first.resume));
        let mut v = Vespers::from_json(&serde_json::to_string(&v).unwrap()).unwrap();
        let second = &v.prepare(day(2), &REVIEWS).steps[1];
        assert_eq!(second.passages[0].verse, Some(first.resume));
        v.restart_plan();
        assert_eq!((v.plan_position, v.plan_verse), (0, 0));
    }

    #[test]
    fn sections_fill_their_chapters() {
        for (book, chapters) in canon() {
            for chapter in 1..=chapters.len() as u16 {
                let all = sections(book, chapter, 0);
                assert_eq!(all[0].start, 1);
                assert!(all.windows(2).all(|w| w[0].end + 1 == w[1].start), "{book} {chapter}");
                assert_eq!(all.last().map(|s| s.end), last_verse(book, chapter));
                assert!(all.iter().all(|s| s.start <= s.end && s.words > 0));
            }
        }
        assert_eq!(sections("PSA", 119, 170).len(), 1, "a verse within a section");
        assert_eq!(sections("PSA", 23, 99), sections("PSA", 23, 0));
        assert_eq!(chapter_seconds("PSA", 23), 118 * 60 / WORDS_PER_MINUTE);
    }

    #[test]
    fn the_pace_is_learned_from_offices() {
        let mut v = Vespers::default();
        for d in 1..=12 {
            let office = v.prepare(day(d), &REVIEWS);
            let count = office.steps.len();
            for step in &mut v.today.as_mut().unwrap().steps {
                step.spent = if step.part == Part::Reading { step.usual * 3 / 2 } else { step.usual };
            }
            (0..count).for_each(|i| assert_eq!(v.complete_step(i), i + 1 == count));
        }
        assert!((140..=150).contains(&v.pace.percent(Kind::Reading)));
        assert_eq!(v.pace.percent(Kind::Prayer), 100);
        let office = v.prepare(day(13), &REVIEWS);
        assert!((14..=16).contains(&office.minutes()));
        assert!(office.steps[3].usual < office.steps[3].seconds);
    }

    #[test]
    fn names_follow_the_clock() {
        for (hour, time, psalm) in [
            (4, TimeOfDay::Morning, "Morning psalm"),
            (11, TimeOfDay::Morning, "Morning psalm"),
            (12, TimeOfDay::Midday, "Midday psalm"),
            (17, TimeOfDay::Evening, "Evening psalm"),
            (2, TimeOfDay::Evening, "Evening psalm"),
        ] {
            assert_eq!(TimeOfDay::at(hour), time);
            assert_eq!(Part::Psalm.label(time), psalm);
        }
    }

    #[test]
    fn an_unfinished_office_remembers_its_page() {
        let mut v = Vespers::default();
        v.prepare(day(1), &[]);
        v.complete_step(0);
        v.today.as_mut().unwrap().page = 1;
        let mut later = Vespers::from_json(&serde_json::to_string(&v).unwrap()).unwrap();
        let today = later.prepare(day(1), &[]);
        assert_eq!((today.next_step(), today.page), (Some(1), 1));
        later.complete_step(1);
        assert_eq!(later.today.unwrap().page, 0);
    }

    #[test]
    fn missed_days_do_not_skip_readings() {
        let mut v = Vespers::default();
        let first = v.prepare(day(1), &[]).clone();
        let later = v.prepare(day(9), &[]).clone();
        assert_eq!(first.steps[1..], later.steps[1..], "all but the verse of the day");
        finish(&mut v, day(9));
        assert_ne!(v.prepare(day(10), &[]).steps, later.steps);
    }

    #[test]
    fn office_is_stable_and_keeps_finished_parts() {
        let mut v = Vespers::default();
        v.prepare(day(1), &REVIEWS);
        v.complete_step(0);
        let reading = v.today.clone().unwrap().steps[3].clone();
        assert_eq!(v.prepare(day(1), &[]).steps[3], reading);
        v.settings.toggle_part(Part::Memory);
        v.rearrange(day(1), &REVIEWS);
        let today = v.today.as_ref().unwrap();
        assert!(today.steps[0].done);
        assert!(today.steps.iter().all(|s| s.part != Part::Memory));
        assert_eq!(v.settings.preset, Preset::Custom);
    }

    #[test]
    fn nothing_to_review_drops_the_part() {
        let mut v = Vespers::default();
        assert!(v.prepare(day(1), &[]).steps.iter().all(|s| s.part != Part::Memory));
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
        let steps = v.prepare(day(1), &REVIEWS).steps.clone();
        assert_eq!((steps[1].part, steps.last().unwrap().part), (Part::OpeningPrayer, Part::Prayer));
        assert_eq!(steps[1].prayers, ["lords-prayer::eng"]);
        assert_eq!(steps.last().unwrap().prayers, ["glory-be::eng"]);
        v.settings.toggle_prayer("lords-prayer", "lat");
        v.rearrange(day(1), &REVIEWS);
        assert_eq!(v.today.unwrap().steps[1].prayers, ["lords-prayer::eng", "lords-prayer::lat"]);
    }

    #[test]
    fn older_settings_are_carried_over() {
        let old = r#"{"settings":{"preset":"Standard","parts":["Verse","Psalm","Reading","Memory","Prayer"],
            "prayers":["lords-prayer","glory-be"],"prayer_language":"lat"},"plan_position":7}"#;
        let v = Vespers::from_json(old).unwrap();
        assert_eq!(v.settings.prayers, ["lords-prayer::lat", "glory-be::lat"]);
        assert_eq!(v.settings.parts, Part::ALL);
        assert_eq!((v.plan_position, v.plan_verse), (7, 0));
        assert_eq!(Vespers::from_json(&serde_json::to_string(&v).unwrap()), Some(v));
    }

    #[test]
    fn everyone_has_the_same_verse_on_a_day() {
        let on = |y, m, d| verse_of_the_day(NaiveDate::from_ymd_opt(y, m, d).unwrap()).passage().storage_key();
        assert_eq!(
            [on(2026, 12, 23), on(2026, 12, 24), on(2026, 12, 25), on(2027, 1, 1), on(2028, 2, 29)],
            ["PSA:68:19", "PHP:3:13-14", "ISA:61:1", "ISA:54:10", "1PE:2:24"]
        );
    }

    #[test]
    fn an_office_begun_in_an_earlier_version_goes_on() {
        let old = r#"{"settings":{"preset":"Standard"},"plan_position":43,"psalm_position":118,"offices":9,
            "history":{"2026-11-30":15},"today":{"date":"2026-12-01","page":1,"steps":[
            {"part":"Psalm","seconds":765,"passages":[{"book_id":"PSA","chapter":119,"verse":null}],"done":true},
            {"part":"Reading","seconds":500,"passages":[{"book_id":"MRK","chapter":16,"verse":null},
                {"book_id":"LUK","chapter":1,"verse":null}]},
            {"part":"Memory","seconds":120}]}}"#;
        let mut v = Vespers::from_json(old).unwrap();
        let today = v.prepare(day(1), &REVIEWS).clone();
        assert_eq!((today.next_step(), today.page, today.steps[2].reviews()), (Some(1), 1, 2));
        v.complete_step(1);
        assert_eq!((v.plan_position, v.plan_verse), (45, 0));
        assert!(v.complete_step(2));
        assert_eq!(v.pace, Pace::default());
        assert_eq!(v.history.len(), 2);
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
