//! Reminders: what the reader chose, and what the phone needs to know to send
//! them while Vesper is closed.
//!
//! Nothing here runs at the time of a reminder. Whenever Vesper is used it
//! hands over a [`HandOver`] with the schedule, the wording and the facts to
//! decide by, and `Reminders.kt` does the rest.

use crate::bible_api::BibleSource;
use crate::models::{Chapter, PassageRef, Verse};
use crate::parallel::{align, counterpart_chapters};
use crate::platform::{self, fs};
use crate::state::AppState;
use crate::ui::study_panels::format_passage_ref;
use crate::vespers::{DailyVerse, office_date, prayer_by_key, verse_of_the_day};
use chrono::{DateTime, Days as Later, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// How long the verses handed over last without Vesper being opened.
const VERSES_AHEAD: u64 = 60;
const MOST_DUE: usize = 500;
pub const MINUTES_IN_A_DAY: u16 = 24 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Vespers,
    Verse,
    Memorize,
    Reading,
    Streak,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Vespers, Kind::Verse, Kind::Memorize, Kind::Reading, Kind::Streak];

    /// Names the kind to Android, which keeps a notification channel for each.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Vespers => "vespers",
            Kind::Verse => "verse",
            Kind::Memorize => "memorize",
            Kind::Reading => "reading",
            Kind::Streak => "streak",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Vespers => "Vespers",
            Kind::Verse => "Verse of the day",
            Kind::Memorize => "Memorize",
            Kind::Reading => "Reading",
            Kind::Streak => "Streak",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Kind::Vespers => "Once or twice a day, until you have finished it",
            Kind::Verse => "The verse itself, to read at a glance",
            Kind::Memorize => "Only when something is due",
            Kind::Reading => "The chapter where you left off",
            Kind::Streak => "Only if the day has not counted yet",
        }
    }

    /// Times offered at first; a second one is there for a second reminder.
    fn usual_times(self) -> &'static [u16] {
        match self {
            Kind::Vespers => &[20 * 60, 7 * 60],
            Kind::Verse => &[7 * 60 + 30],
            Kind::Memorize => &[18 * 60],
            Kind::Reading => &[12 * 60 + 30],
            Kind::Streak => &[21 * 60],
        }
    }
}

/// Days of the week, one bit each from Monday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Weekdays(u8);

impl Weekdays {
    pub const ALL: Self = Self(0b111_1111);
    /// Initial and name of each day.
    pub const NAMES: [(&'static str, &'static str); 7] = [
        ("M", "Monday"),
        ("T", "Tuesday"),
        ("W", "Wednesday"),
        ("T", "Thursday"),
        ("F", "Friday"),
        ("S", "Saturday"),
        ("S", "Sunday"),
    ];

    pub fn has(self, day: usize) -> bool {
        self.0 >> day & 1 == 1
    }

    /// Adds or removes a day. The last one stays; that is what the switch is for.
    pub fn toggle(&mut self, day: usize) {
        let changed = self.0 ^ 1 << day;
        if changed != 0 {
            self.0 = changed;
        }
    }

    pub fn describe(self) -> String {
        match self.0 {
            0b111_1111 => "Every day".into(),
            0b001_1111 => "Weekdays".into(),
            0b110_0000 => "Weekends".into(),
            _ => {
                let days = Self::NAMES.iter().enumerate().filter(|(i, _)| self.has(*i));
                days.map(|(_, (_, name))| &name[..3]).collect::<Vec<_>>().join(", ")
            }
        }
    }

    fn tidy(&mut self) {
        self.0 &= Self::ALL.0;
        if self.0 == 0 {
            *self = Self::ALL;
        }
    }
}

/// One kind of reminder. Times are minutes after midnight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    pub on: bool,
    pub times: Vec<u16>,
    pub days: Weekdays,
}

impl Default for Daily {
    /// Without times, which [`Reminders::tidy`] fills in.
    fn default() -> Self {
        Self { on: false, times: Vec::new(), days: Weekdays::ALL }
    }
}

/// A time to pray, with a prayer to open, a name of the reader's own, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrayerTime {
    pub id: u32,
    pub on: bool,
    pub time: u16,
    pub days: Weekdays,
    pub label: String,
    /// As `id::language`, like the prayers of Vespers.
    pub prayer: Option<String>,
}

impl Default for PrayerTime {
    fn default() -> Self {
        Self { id: 0, on: true, time: 12 * 60, days: Weekdays::ALL, label: String::new(), prayer: None }
    }
}

impl PrayerTime {
    pub fn title(&self) -> String {
        let label = self.label.trim();
        if !label.is_empty() {
            return label.to_string();
        }
        self.prayer_title().unwrap_or("A time for prayer").to_string()
    }

    pub fn prayer_title(&self) -> Option<&'static str> {
        Some(prayer_by_key(self.prayer.as_deref()?)?.title)
    }

    fn text(&self) -> String {
        match (self.label.trim().is_empty(), self.prayer_title()) {
            (false, Some(prayer)) => prayer.to_string(),
            (false, None) => "A time for prayer".into(),
            (true, _) => String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminders {
    vespers: Daily,
    verse: Daily,
    memorize: Daily,
    reading: Daily,
    streak: Daily,
    pub prayers: Vec<PrayerTime>,
}

impl Default for Reminders {
    fn default() -> Self {
        let mut all = Self {
            vespers: Daily::default(),
            verse: Daily::default(),
            memorize: Daily::default(),
            reading: Daily::default(),
            streak: Daily::default(),
            prayers: Vec::new(),
        };
        all.tidy();
        all
    }
}

impl Reminders {
    fn path() -> PathBuf {
        platform::own_dir().join("reminders.json")
    }

    pub fn load() -> Self {
        let mut saved: Self = fs::read_to_string(Self::path())
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        saved.tidy();
        saved
    }

    pub fn save(&self) {
        crate::prefs::write_json(&Self::path(), self);
    }

    pub fn daily(&self, kind: Kind) -> &Daily {
        match kind {
            Kind::Vespers => &self.vespers,
            Kind::Verse => &self.verse,
            Kind::Memorize => &self.memorize,
            Kind::Reading => &self.reading,
            Kind::Streak => &self.streak,
        }
    }

    pub fn daily_mut(&mut self, kind: Kind) -> &mut Daily {
        match kind {
            Kind::Vespers => &mut self.vespers,
            Kind::Verse => &mut self.verse,
            Kind::Memorize => &mut self.memorize,
            Kind::Reading => &mut self.reading,
            Kind::Streak => &mut self.streak,
        }
    }

    /// Whether another time can be added.
    pub fn takes_another(&self, kind: Kind) -> bool {
        self.daily(kind).times.len() < kind.usual_times().len()
    }

    pub fn add_time(&mut self, kind: Kind) {
        if self.takes_another(kind) {
            let times = &mut self.daily_mut(kind).times;
            times.extend(kind.usual_times().iter().find(|t| !times.contains(t)).copied());
            times.sort_unstable();
        }
    }

    pub fn remove_time(&mut self, kind: Kind, at: usize) {
        let times = &mut self.daily_mut(kind).times;
        if times.len() > 1 && at < times.len() {
            times.remove(at);
        }
    }

    pub fn prayer(&self, id: u32) -> Option<&PrayerTime> {
        self.prayers.iter().find(|p| p.id == id)
    }

    pub fn prayer_mut(&mut self, id: u32) -> Option<&mut PrayerTime> {
        self.prayers.iter_mut().find(|p| p.id == id)
    }

    pub fn add_prayer(&mut self) -> u32 {
        let id = self.prayers.iter().map(|p| p.id).max().map_or(1, |id| id + 1);
        self.prayers.push(PrayerTime { id, ..PrayerTime::default() });
        id
    }

    /// How many reminders are on.
    pub fn count(&self) -> usize {
        Kind::ALL.iter().filter(|k| self.daily(**k).on).count() + self.prayers.iter().filter(|p| p.on).count()
    }

    /// Makes sense of whatever was in the file.
    fn tidy(&mut self) {
        for kind in Kind::ALL {
            let usual = kind.usual_times();
            let daily = self.daily_mut(kind);
            daily.days.tidy();
            daily.times.retain(|t| *t < MINUTES_IN_A_DAY);
            daily.times.sort_unstable();
            daily.times.dedup();
            daily.times.truncate(usual.len());
            if daily.times.is_empty() {
                daily.times.push(usual[0]);
            }
        }
        for prayer in &mut self.prayers {
            prayer.days.tidy();
            prayer.time %= MINUTES_IN_A_DAY;
        }
    }
}

// ---------------------------------------------------------------------------
// For the phone
// ---------------------------------------------------------------------------

/// A title and a line below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: String,
    pub text: String,
}

/// Verses for the days to come, by the day they belong to.
pub type Verses = BTreeMap<NaiveDate, Words>;

/// One time on the chosen days of the week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Alarm {
    id: String,
    kind: &'static str,
    minutes: u16,
    days: Weekdays,
    #[serde(flatten)]
    words: Words,
    /// What a tap opens; see [`Target`].
    open: String,
}

/// Everything the phone decides by. Read in `Reminders.kt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandOver {
    alarms: Vec<Alarm>,
    /// Left out while they are being looked up; the phone then keeps its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    verses: Option<Verses>,
    /// When each item to memorize is due, in seconds since 1970.
    due: Vec<i64>,
    /// The day, if its Vespers is finished.
    office: Option<NaiveDate>,
    /// The day, if it has counted.
    kept: Option<NaiveDate>,
}

/// Whether today counts for the streak: Vespers was finished, or something
/// memorized. The one place that decides it for reminders.
fn today_has_counted(state: &AppState, now: DateTime<Local>) -> bool {
    let today = office_date(now);
    state.vespers.history.contains_key(&today)
        || state.memorize_data.deck.items.iter().any(|item| {
            let seen = item.review.last_reviewed_at;
            seen.is_some_and(|at| office_date(at.with_timezone(&Local)) == today)
        })
}

/// The place in the Read tab, as "John 4".
fn reading_place(state: &AppState) -> String {
    let place = state.resume_passage.as_ref().unwrap_or(&state.current);
    let book = state.books().iter().find(|b| b.id == place.book_id);
    let chapter = PassageRef::chapter(place.book_id.clone(), place.chapter);
    format_passage_ref(&chapter, book.map(|b| b.name.as_str()))
}

impl HandOver {
    pub fn new(reminders: &Reminders, state: &AppState, verses: Option<Verses>, now: DateTime<Local>) -> Self {
        let mut alarms = Vec::new();
        for kind in Kind::ALL {
            let daily = reminders.daily(kind);
            if !daily.on {
                continue;
            }
            let (title, text, target) = match kind {
                Kind::Vespers => {
                    ("Vespers", "Scripture and prayer, whenever you are ready.".into(), Target::Vespers)
                }
                Kind::Verse => ("Verse of the day", "Open Vesper to read it.".into(), Target::Verse),
                // Android counts what is due and says so.
                Kind::Memorize => ("Memorize", String::new(), Target::Memorize),
                Kind::Reading => {
                    ("Continue reading", format!("You left off at {}.", reading_place(state)), Target::Reading)
                }
                Kind::Streak => (
                    "Still time today",
                    "Vespers or a little memory work is enough to keep the day.".into(),
                    Target::Vespers,
                ),
            };
            alarms.extend(daily.times.iter().enumerate().map(|(i, minutes)| Alarm {
                id: format!("{}-{i}", kind.id()),
                kind: kind.id(),
                minutes: *minutes,
                days: daily.days,
                words: Words { title: title.into(), text: text.clone() },
                open: target.to_string(),
            }));
        }
        alarms.extend(reminders.prayers.iter().filter(|p| p.on).map(|prayer| Alarm {
            id: format!("prayer-{}", prayer.id),
            kind: "prayer",
            minutes: prayer.time,
            days: prayer.days,
            words: Words { title: prayer.title(), text: prayer.text() },
            open: Target::Prayer(prayer.prayer.clone()).to_string(),
        }));

        let mut due: Vec<i64> = Vec::new();
        if reminders.memorize.on {
            due.extend(state.memorize_data.deck.items.iter().map(|i| i.review.due_at.timestamp()));
            due.sort_unstable();
            due.truncate(MOST_DUE);
        }
        let today = office_date(now);
        Self {
            alarms,
            verses: if reminders.verse.on { verses } else { Some(Verses::new()) },
            due,
            office: state.vespers.history.contains_key(&today).then_some(today),
            kept: today_has_counted(state, now).then_some(today),
        }
    }
}

/// Where a notification leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Vespers,
    Verse,
    Memorize,
    Reading,
    /// A prayer by its key, or the list of them.
    Prayer(Option<String>),
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Vespers => f.write_str("vespers"),
            Target::Verse => f.write_str("verse"),
            Target::Memorize => f.write_str("memorize"),
            Target::Reading => f.write_str("reading"),
            Target::Prayer(None) => f.write_str("prayer"),
            Target::Prayer(Some(key)) => write!(f, "prayer:{key}"),
        }
    }
}

impl Target {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "vespers" => Target::Vespers,
            "verse" => Target::Verse,
            "memorize" => Target::Memorize,
            "reading" => Target::Reading,
            "prayer" => Target::Prayer(None),
            _ => Target::Prayer(Some(name.strip_prefix("prayer:")?.to_string())),
        })
    }
}

/// The verses from `from` on, in a translation as far as it is on the device
/// and otherwise from the King James Version.
pub fn verses_ahead(from: NaiveDate, translation: Option<(&BibleSource, &str)>) -> Verses {
    (0..VERSES_AHEAD)
        .map(|i| {
            let date = from + Later::new(i);
            let verse = verse_of_the_day(date);
            let own = translation.and_then(|(source, id)| verse_in(source, id, verse));
            let words = own.unwrap_or_else(|| Words {
                title: format_passage_ref(&verse.passage(), None),
                text: verse.text.clone(),
            });
            (date, words)
        })
        .collect()
}

fn verse_in(source: &BibleSource, id: &str, verse: &DailyVerse) -> Option<Words> {
    /// The numbering that the verses of the day are given in.
    const LISTED_IN: &str = "eng_kjv";
    let chapters: Vec<Chapter> = counterpart_chapters(LISTED_IN, id, &verse.book, verse.chapter)
        .into_iter()
        .map(|c| source.load_chapter_local(id, &verse.book, c))
        .collect::<Option<_>>()?;
    // Matching needs only the numbers, so the listed chapter may be blank. It
    // is longer than any psalm, for later verses not to join the last one.
    let listed = Chapter {
        book_id: verse.book.clone(),
        number: verse.chapter,
        verses: (1..=200).map(|number| Verse { number, ..Verse::default() }).collect(),
        ..chapters.first()?.clone()
    };
    let rows = align(LISTED_IN, &listed, id, &chapters);
    let found: Vec<(&Chapter, &Verse)> = rows[verse.start as usize - 1..verse.end as usize]
        .iter()
        .flatten()
        .map(|(c, v)| (&chapters[*c], &chapters[*c].verses[*v]))
        .collect();
    let (first, last) = (found.first()?, found.last()?);
    let end = if last.0.number == first.0.number { last.1.number } else { first.1.number };
    let place = PassageRef::verse_range(verse.book.clone(), first.0.number, first.1.number, end);
    Some(Words {
        title: format_passage_ref(&place, Some(&first.0.book_name)),
        text: found.iter().map(|(_, v)| v.text.as_str()).collect::<Vec<_>>().join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::ReviewRating;
    use chrono::{Duration, TimeZone, Utc};

    fn noon() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap()
    }

    fn json(reminders: &Reminders, state: &AppState) -> serde_json::Value {
        let verses = verses_ahead(office_date(noon()), None);
        serde_json::to_value(HandOver::new(reminders, state, Some(verses), noon())).unwrap()
    }

    #[test]
    fn everything_is_off_at_first() {
        let reminders = Reminders::default();
        assert_eq!(reminders.count(), 0);
        let sent = json(&reminders, &AppState::new());
        assert_eq!(sent["alarms"], serde_json::json!([]));
        assert_eq!(sent["verses"], serde_json::json!({}));
        assert_eq!(sent["due"], serde_json::json!([]));
    }

    #[test]
    fn odd_files_are_made_sense_of() {
        let mut odd: Reminders = serde_json::from_str(
            r#"{"vespers":{"on":true,"times":[1200,9999,420,420,3],"days":0},"verse":{"times":[]},
                "prayers":[{"id":4,"label":"Angelus","time":1500}],"later":1}"#,
        )
        .unwrap();
        odd.tidy();
        assert_eq!((odd.vespers.times.as_slice(), odd.vespers.days), ([3, 420].as_slice(), Weekdays::ALL));
        assert_eq!(odd.verse.times, [450]);
        assert_eq!((odd.prayers[0].time, odd.prayers[0].on), (60, true));
        assert_eq!(odd.add_prayer(), 5);
        assert_eq!(serde_json::from_str::<Reminders>(&serde_json::to_string(&odd).unwrap()).unwrap(), odd);
    }

    #[test]
    fn days_and_times() {
        let mut days = Weekdays::ALL;
        days.toggle(5);
        days.toggle(6);
        assert_eq!(days.describe(), "Weekdays");
        for day in 0..5 {
            days.toggle(day);
        }
        assert_eq!(days.describe(), "Fri", "the last day stays");

        let mut reminders = Reminders::default();
        assert!(reminders.takes_another(Kind::Vespers) && !reminders.takes_another(Kind::Verse));
        reminders.add_time(Kind::Vespers);
        reminders.add_time(Kind::Vespers);
        assert_eq!(reminders.daily(Kind::Vespers).times, [420, 1200]);
        // The usual time may already be taken.
        reminders.daily_mut(Kind::Vespers).times = vec![420];
        reminders.add_time(Kind::Vespers);
        assert_eq!(reminders.daily(Kind::Vespers).times, [420, 1200]);
    }

    #[test]
    fn the_phone_gets_what_it_needs() {
        let mut state = AppState::new();
        state.navigate_to(PassageRef::chapter("JHN", 4));
        // What is open in Vespers is not the reader's place.
        state.resume_passage = Some(state.current.clone());
        state.current = PassageRef::chapter("PSA", 1);
        let mut reminders = Reminders::default();
        for kind in Kind::ALL {
            reminders.daily_mut(kind).on = true;
        }
        let id = reminders.add_prayer();
        let prayer = reminders.prayer_mut(id).unwrap();
        (prayer.label, prayer.prayer) = (" At table ".into(), Some("lords-prayer::lat".into()));
        let sent = json(&reminders, &state);
        let alarms = sent["alarms"].as_array().unwrap();
        assert_eq!(alarms.len(), 6);
        assert_eq!(alarms[3]["text"], "You left off at John 4.");
        assert_eq!(
            alarms[5],
            serde_json::json!({"id": "prayer-1", "kind": "prayer", "minutes": 720, "days": 127,
                "title": "At table", "text": "Pater Noster", "open": "prayer:lords-prayer::lat"})
        );
        let verse = verse_of_the_day(office_date(noon()));
        assert_eq!(sent["verses"]["2026-12-23"]["text"], verse.text);
        assert_eq!(sent["verses"].as_object().unwrap().len(), VERSES_AHEAD as usize);
        assert_eq!(sent["kept"], serde_json::Value::Null);
    }

    #[test]
    fn a_day_counts_with_vespers_or_memory_work() {
        let mut state = AppState::new();
        state.memorize_prayer("glory-be", "eng");
        assert!(!today_has_counted(&state, noon()));
        let review = &mut state.memorize_data.deck.items[0].review;
        review.apply(ReviewRating::Good, noon().with_timezone(&Utc) - Duration::hours(3));
        assert!(today_has_counted(&state, noon()));
        // After midnight it is still the same evening.
        assert!(today_has_counted(&state, noon() + Duration::hours(14)));
        assert!(!today_has_counted(&state, noon() + Duration::hours(17)));

        state.vespers.history.insert(office_date(noon()), 15);
        let mut reminders = Reminders::default();
        reminders.daily_mut(Kind::Memorize).on = true;
        let sent = json(&reminders, &state);
        assert_eq!((&sent["office"], &sent["kept"]), (&"2026-12-23".into(), &"2026-12-23".into()));
        assert_eq!(sent["due"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn verses_are_in_the_readers_translation() {
        let state = AppState::new();
        let source = state.bible_repo.source();
        let psalm = DailyVerse { book: "PSA".into(), chapter: 23, start: 1, end: 1, text: String::new() };
        assert_eq!(verse_in(&source, "eng_kjv", &psalm).unwrap().title, "Psalms 23:1");
        let latin = verse_in(&source, "lat_clv", &psalm).unwrap();
        assert!(latin.title.ends_with("22:1"), "{latin:?}");
        assert!(latin.text.contains("Dominus regit me"), "{latin:?}");
        assert_eq!(verse_in(&source, "not-there", &psalm), None);
    }

    #[test]
    fn targets_come_back_as_they_were_sent() {
        for target in [
            Target::Vespers,
            Target::Verse,
            Target::Memorize,
            Target::Reading,
            Target::Prayer(None),
            Target::Prayer(Some("lords-prayer::lat".into())),
        ] {
            assert_eq!(Target::parse(&target.to_string()), Some(target));
        }
        assert_eq!(Target::parse("elsewhere"), None);
    }
}
