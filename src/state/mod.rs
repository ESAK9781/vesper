use crate::bible_api::{CatalogEntry, DynamicBibleRepository, Loan, SourceConfig, bundled};
use crate::commentary::{ChapterCommentary, CommentaryManager};
use crate::data::BibleRepository;
use crate::memorize::{
    ActiveSession, ClozeExercise, FirstLetterExercise, FirstLetterOutcome, FreeplayFilter,
    DeckError, LearningStage, MemorizeData, MemorizeStore, MemoryItem, MemoryItemKey, Passage,
    PhraseOrderExercise, ReviewOutcome, ReviewRating, SessionPlanner, add_prayer_to_deck,
    add_verse_to_deck, normalize_language, stages::Tally,
};
use crate::models::{AppTab, Book, Chapter, LanguageCode, PassageRef, TranslationInfo, Verse};
use crate::parallel::{ParallelMode, VersePos, counterpart_chapters};
use crate::platform::time::{Duration, Instant};
use crate::prefs::Prefs;
use crate::study::{Favourite, Ribbon, StudyStore, canonical_book_name};
use crate::theme::{Theme, ThemeMode, TypographySettings};
use crate::ui::memorize_session::Follow;
use crate::ui::memorize_view::MemorizeFilter;
use crate::ui::study_panels::format_passage_ref;
use crate::usage::{Streak, Usage};
use crate::vespers::{Vespers, today};
use chrono::Utc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Most items in a daily practice session.
pub const DAILY_ITEMS: usize = 12;

/// After a mistake nothing is taken for an answer for this long, since it was
/// typed before the mistake was seen.
pub const MISTAKE_PAUSE: Duration = Duration::from_millis(500);

/// Which panel is active in the left sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Books,
    Places,
}

/// A translation shown next to the main one, for the chapter on screen.
#[derive(Debug, Clone)]
pub struct Side {
    pub info: TranslationInfo,
    pub text: SideText,
}

#[derive(Debug, Clone)]
pub enum SideText {
    Loading,
    /// The matching chapters, and for each main verse where its counterparts are.
    Ready {
        chapters: Vec<Arc<Chapter>>,
        rows: Vec<Vec<VersePos>>,
    },
    /// The translation does not contain this book.
    Missing,
    Failed,
}

impl Side {
    /// Verses matching the main verse at `index`, with their chapter numbers.
    pub fn verses(&self, index: usize) -> Vec<(u16, &Verse)> {
        let SideText::Ready { chapters, rows } = &self.text else {
            return Vec::new();
        };
        rows.get(index)
            .into_iter()
            .flatten()
            .map(|(c, v)| (chapters[*c].number, &chapters[*c].verses[*v]))
            .collect()
    }

    pub fn chapter(&self, number: u16) -> Option<&Chapter> {
        let SideText::Ready { chapters, .. } = &self.text else {
            return None;
        };
        chapters.iter().find(|c| c.number == number).map(|c| &**c)
    }

    /// First and last main verse, as indices, beside which verses of a passage stand.
    fn rows_of(&self, passage: &PassageRef) -> Option<(usize, usize)> {
        let (start, end) = passage.selected_range()?;
        let SideText::Ready { rows, .. } = &self.text else {
            return None;
        };
        let holds = |row: usize| {
            self.verses(row)
                .iter()
                .any(|(c, v)| *c == passage.chapter && (start..=end).contains(&v.number))
        };
        Some(((0..rows.len()).find(|i| holds(*i))?, (0..rows.len()).rfind(|i| holds(*i))?))
    }
}

/// Verses selected in a translation alongside, in its own numbering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidePick {
    pub translation: String,
    pub passage: PassageRef,
}

/// Selected verses as the translation they were tapped in has them.
#[derive(Debug, Clone, Copy)]
pub struct Picked<'a> {
    pub translation: &'a TranslationInfo,
    pub chapter: &'a Chapter,
    pub passage: &'a PassageRef,
}

impl Picked<'_> {
    pub fn title(&self) -> String {
        let (book, chapter) = (&self.chapter.book_name, self.chapter.number);
        match self.passage.selected_range() {
            Some((start, end)) if start < end => format!("{book} {chapter}:{start}\u{2013}{end}"),
            Some((start, _)) => format!("{book} {chapter}:{start}"),
            None => format!("{book} {chapter}"),
        }
    }
}

/// Something laid over the page. Only one is open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Passages,
    Translations,
    Appearance,
    Search,
    Ribbons,
    /// Passing on or keeping a text; see `ui/share.rs`.
    Share,
    Settings(SettingsTab),
}

/// The pages of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    Reading,
    Translations,
    Commentaries,
    Prayers,
    Vespers,
    Activity,
    Reminders,
    Data,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 8] = [
        SettingsTab::Reading,
        SettingsTab::Translations,
        SettingsTab::Commentaries,
        SettingsTab::Prayers,
        SettingsTab::Vespers,
        SettingsTab::Activity,
        SettingsTab::Reminders,
        SettingsTab::Data,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Reading => "Reading",
            SettingsTab::Translations => "Translations",
            SettingsTab::Commentaries => "Commentaries",
            SettingsTab::Prayers => "Prayers",
            SettingsTab::Vespers => "Vespers",
            SettingsTab::Activity => "Activity",
            SettingsTab::Reminders => "Reminders",
            SettingsTab::Data => "Your data",
        }
    }
}

/// Where the reader is in tonight's office.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfficePlace {
    pub step: usize,
    /// Which of the step's chapters or prayers is open.
    pub page: usize,
}

/// Active exercise state for the currently practiced memorization item.
#[derive(Debug, Clone)]
pub enum ActiveExercise {
    Read,
    Cloze(ClozeExercise),
    PhraseOrder(PhraseOrderExercise),
    FirstLetter(FirstLetterExercise),
    Complete {
        was_daily: bool,
        items_reviewed: usize,
        /// `None` if nothing was asked.
        right_pct: Option<u32>,
        streak_days: u32,
    },
}

impl ActiveExercise {
    /// What was right without help. `None` where there is nothing to answer.
    pub fn tally(&self) -> Option<Tally> {
        let tally = match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => return None,
            ActiveExercise::Cloze(ex) => ex.tally(),
            ActiveExercise::PhraseOrder(ex) => ex.tally(),
            ActiveExercise::FirstLetter(ex) => ex.tally(),
        };
        (tally.total > 0).then_some(tally)
    }

    fn is_answered(&self) -> bool {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => false,
            ActiveExercise::Cloze(ex) => ex.current().is_none(),
            ActiveExercise::PhraseOrder(ex) => ex.is_complete(),
            ActiveExercise::FirstLetter(ex) => ex.is_complete(),
        }
    }

    /// Whether something has already been answered wrongly or shown.
    fn has_misses(&self) -> bool {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => false,
            ActiveExercise::Cloze(ex) => ex.blanks.iter().any(|b| b.known == Some(false)),
            ActiveExercise::PhraseOrder(ex) => ex.placed.contains(&Some(false)),
            ActiveExercise::FirstLetter(ex) => ex.known.contains(&false),
        }
    }

    fn show_rest(&mut self) {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => {}
            ActiveExercise::Cloze(ex) => ex.show_rest(),
            ActiveExercise::PhraseOrder(ex) => ex.show_rest(),
            ActiveExercise::FirstLetter(ex) => ex.show_rest(),
        }
    }
}

/// A finished exercise, already counted, while its answers are looked at.
#[derive(Debug, Clone)]
pub struct PracticeResult {
    pub tally: Tally,
    outcome: ReviewOutcome,
}

/// Runtime state for an active memorization session.
#[derive(Debug, Clone)]
pub struct ActivePracticeState {
    pub session: ActiveSession,
    /// The item on screen. The session is already one further once it is answered.
    pub item: Option<MemoryItemKey>,
    pub stage: LearningStage,
    /// The text asked for. Its item is already further once it is answered.
    pub passage: Passage,
    pub exercise: ActiveExercise,
    /// The text was looked up, or another exercise left after a mistake.
    pub helped: bool,
    pub result: Option<PracticeResult>,
    /// What was just answered wrongly: the right word or phrase.
    pub missed: Option<String>,
    /// Mistakes in this exercise, each of which shakes the passage.
    pub mistakes: usize,
    /// When the last one was made.
    pub mistake_at: Option<Instant>,
    /// The key it was made with.
    pub wrong_key: Option<char>,
    /// Never the same for two exercises, whatever the session.
    pub turn: u64,
    pub follow: Follow,
    accuracy_sum: f32,
    accuracy_count: usize,
}

impl ActivePracticeState {
    /// Whether a mistake was made only just now.
    pub fn is_pausing(&self) -> bool {
        self.mistake_at.is_some_and(|at| at.elapsed() < MISTAKE_PAUSE)
    }

    fn mistake(&mut self, key: Option<char>) {
        self.mistakes += 1;
        self.mistake_at = Some(Instant::now());
        self.wrong_key = key;
    }
}

fn next_turn() -> u64 {
    static TURN: AtomicU64 = AtomicU64::new(1);
    TURN.fetch_add(1, Ordering::Relaxed)
}

/// Core application state shared across all GPUI views.
pub struct AppState {
    pub bible_repo: DynamicBibleRepository,
    pub current: PassageRef,
    pub current_chapter_data: Option<Arc<Chapter>>,
    pub chapter_loading: bool,
    /// Set when the chapter could not be loaded.
    pub chapter_error: Option<String>,

    /// Translations added in Settings, the only ones offered elsewhere.
    pub library: Vec<TranslationInfo>,
    /// Books a translation lacks are taken from the most popular one in the same
    /// language that has them. Otherwise they are left out.
    pub fill_missing_books: bool,
    /// Those books, by the id of the translation without them.
    pub loans: BTreeMap<String, Vec<Loan>>,
    /// Translations picked to read alongside, and what they say here.
    pub parallels: Vec<TranslationInfo>,
    pub parallel_on: bool,
    /// Shows only icons in the phone's tab bar.
    pub hide_tab_labels: bool,
    /// `None` until chosen, which lets each screen size use its best default.
    pub parallel_mode: Option<ParallelMode>,
    pub sides: Vec<Side>,
    /// Set when the selection was made in one of them. `current` then has the
    /// verses beside it.
    pub side_pick: Option<SidePick>,

    pub overlay: Option<Overlay>,

    pub vespers: Vespers,
    /// Time spent and days in a row.
    pub usage: Usage,
    /// Set while the office is being prayed.
    pub office_place: Option<OfficePlace>,
    /// The chapter around the verse of the day is open.
    pub daily_chapter: bool,
    /// The Read tab's own place, while Vespers has the reader.
    pub resume_passage: Option<PassageRef>,

    pub active_tab: AppTab,
    pub sidebar_open: bool,
    pub sidebar_tab: SidebarTab,
    pub expanded_book_id: Option<String>,

    pub theme_mode: ThemeMode,
    pub theme: Theme,
    pub typography: TypographySettings,

    // Study tools (highlights, notes, ribbons, favourites, history)
    pub study: StudyStore,
    pub note_editor_open: bool,

    /// Everything that can be added to the library.
    pub catalog: Vec<CatalogEntry>,
    pub library_refreshing: bool,
    pub library_status: Option<String>,

    // Commentary side panel (strictly opt-in; no source loaded until added in Settings)
    pub commentary_manager: Arc<Mutex<CommentaryManager>>,
    pub commentary_open: bool,
    pub active_commentary_source_id: Option<String>,
    pub loaded_commentary: Option<ChapterCommentary>,
    pub commentary_loading: bool,
    pub commentary_error: Option<String>,

    // Memorization engine & UI state
    pub memorize_store: MemorizeStore,
    pub memorize_data: MemorizeData,
    pub memorize_filter: MemorizeFilter,
    pub active_practice: Option<ActivePracticeState>,

    // Subtle status / confirmation banner
    pub toast_message: Option<String>,
}

impl AppState {
    pub fn new() -> Self {
        let bible_repo = DynamicBibleRepository::new(SourceConfig {
            // Tests stay off the network.
            offline: cfg!(test),
            ..SourceConfig::default()
        });
        let prefs = Prefs::load();
        let current = prefs
            .passage
            .clone()
            .map(|p| PassageRef::chapter(p.book_id, p.chapter))
            .unwrap_or_else(|| PassageRef::chapter("GEN", 1));

        let study = StudyStore::load().unwrap_or_default();

        let commentary_mgr = CommentaryManager::load_default();
        let active_commentary_source_id = commentary_mgr
            .default_source()
            .map(|s| s.id.clone());

        let memorize_store = MemorizeStore::open_default();
        let memorize_data = memorize_store.load().unwrap_or_default();

        let mut state = Self {
            bible_repo,
            expanded_book_id: Some(current.book_id.clone()),
            current,
            current_chapter_data: None,
            chapter_loading: true,
            chapter_error: None,
            library: prefs.library(),
            fill_missing_books: prefs.fill_missing_books,
            loans: prefs.loans,
            parallels: prefs.parallels,
            parallel_on: prefs.parallel_on,
            hide_tab_labels: prefs.hide_tab_labels,
            parallel_mode: prefs.parallel_mode,
            sides: Vec::new(),
            side_pick: None,
            overlay: None,
            vespers: Vespers::load(),
            usage: Usage::load(),
            office_place: None,
            daily_chapter: false,
            resume_passage: None,
            active_tab: AppTab::Read,
            sidebar_open: false,
            sidebar_tab: SidebarTab::Books,
            theme_mode: prefs.theme,
            theme: prefs.theme.theme(),
            typography: prefs.typography,
            study,
            note_editor_open: false,
            catalog: bundled::bundled_catalog(),
            library_refreshing: false,
            library_status: None,
            commentary_manager: Arc::new(Mutex::new(commentary_mgr)),
            commentary_open: false,
            active_commentary_source_id,
            loaded_commentary: None,
            commentary_loading: false,
            commentary_error: None,
            memorize_store,
            memorize_data,
            memorize_filter: MemorizeFilter::All,
            active_practice: None,
            toast_message: None,
        };
        // A favourite from before there was a library belongs to it as well.
        if let Some(favourite) = state.vespers.settings.verse_translation.clone() {
            state.add_to_library(favourite);
        }
        // Whatever was finished before there was a record of it counts too.
        let practised = &state.memorize_data.streak;
        state.usage.adopt_offices(state.vespers.history.keys());
        state.usage.adopt_memorize(practised.current, practised.longest, practised.last_completed, today());
        state
    }

    pub fn books(&self) -> &[Book] {
        self.bible_repo.books()
    }

    pub fn current_translation(&self) -> &TranslationInfo {
        self.bible_repo.translation()
    }

    /// The translation whose text is on the page: the one being read, or the
    /// one it takes this book from.
    pub fn shown_translation(&self) -> &TranslationInfo {
        self.bible_repo.translation_of(&self.current.book_id)
    }

    /// The reader's favourite, which gives the verse of the day and is searched.
    /// Until one is chosen, it is the one being read.
    pub fn favourite(&self) -> &TranslationInfo {
        self.vespers.settings.verse_translation.as_ref().unwrap_or(self.current_translation())
    }

    /// The books a translation takes from others, unless that is turned off.
    pub fn loans_for(&self, id: &str) -> Vec<Loan> {
        if !self.fill_missing_books {
            return Vec::new();
        }
        self.loans.get(id).cloned().unwrap_or_default()
    }

    pub fn current_chapter(&self) -> Option<&Chapter> {
        self.current_chapter_data.as_deref()
    }

    pub fn cycle_theme(&mut self) {
        self.theme_mode = self.theme_mode.next();
        self.theme = self.theme_mode.theme();
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = mode;
        self.theme = mode.theme();
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_open = !self.sidebar_open;
    }

    /// Points the reader at a passage. Returns whether the chapter changed,
    /// in which case the caller loads it.
    pub fn navigate_to(&mut self, passage: PassageRef) -> bool {
        let book_id = passage.book_id.trim().to_uppercase();
        let book = self.bible_repo.book_by_id(&book_id);
        let chapter = match book {
            Some(b) => passage.chapter.clamp(1, b.chapter_count.max(1)),
            None => passage.chapter.max(1),
        };
        let book_name = book.map_or_else(|| book_id.clone(), |b| b.name.clone());
        let target = PassageRef {
            book_id: book_id.clone(),
            chapter,
            ..passage
        };
        let changed = self.current.book_id != target.book_id || self.current.chapter != chapter;

        self.current = target.clone();
        self.side_pick = None;
        self.expanded_book_id = Some(book_id);
        self.note_editor_open = false;
        self.study.record_history(target, book_name);
        let _ = self.study.save();
        if changed {
            self.loaded_commentary = None;
            self.commentary_error = None;
        }
        changed
    }

    /// The chapter `step` places away, crossing into neighbouring books.
    pub fn neighbour(&self, step: i32) -> Option<PassageRef> {
        self.neighbour_of(&self.current.book_id, self.current.chapter, step)
    }

    pub fn neighbour_of(&self, book_id: &str, chapter: u16, step: i32) -> Option<PassageRef> {
        let books = self.bible_repo.books();
        let at = books.iter().position(|b| b.id.eq_ignore_ascii_case(book_id))?;
        if step > 0 {
            if chapter < books[at].chapter_count {
                return Some(PassageRef::chapter(books[at].id.clone(), chapter + 1));
            }
            let next = books.get(at + 1)?;
            Some(PassageRef::chapter(next.id.clone(), 1))
        } else {
            if chapter > 1 {
                return Some(PassageRef::chapter(books[at].id.clone(), chapter - 1));
            }
            let previous = books.get(at.checked_sub(1)?)?;
            Some(PassageRef::chapter(previous.id.clone(), previous.chapter_count.max(1)))
        }
    }

    pub fn prefs(&self) -> Prefs {
        Prefs {
            theme: self.theme_mode,
            typography: self.typography,
            translation: Some(self.current_translation().clone()),
            library: Some(self.library.clone()),
            parallels: self.parallels.clone(),
            parallel_on: self.parallel_on,
            hide_tab_labels: self.hide_tab_labels,
            parallel_mode: self.parallel_mode,
            // What is read in Vespers is a detour, not the reader's place.
            passage: Some(self.resume_passage.clone().unwrap_or_else(|| self.current.clone())),
            fill_missing_books: self.fill_missing_books,
            loans: self.loans.clone(),
        }
    }

    pub fn in_library(&self, id: &str) -> bool {
        self.library.iter().any(|t| t.id == id)
    }

    pub fn add_to_library(&mut self, info: TranslationInfo) {
        if !self.in_library(&info.id) {
            self.library.push(info);
        }
    }

    /// Takes a translation out of the library and out of use alongside and in
    /// Vespers. If it is the one being read, returns the one to open instead.
    /// The last one stays.
    pub fn remove_from_library(&mut self, id: &str) -> Option<TranslationInfo> {
        if self.library.len() < 2 {
            return None;
        }
        self.library.retain(|t| t.id != id);
        self.parallels.retain(|t| t.id != id);
        if self.vespers.settings.verse_translation.as_ref().is_some_and(|t| t.id == id) {
            self.vespers.settings.verse_translation = None;
        }
        let next = (self.current_translation().id == id)
            .then(|| self.parallels.first().or(self.library.first()).cloned())
            .flatten();
        if let Some(next) = &next {
            self.parallels.retain(|t| t.id != next.id);
        }
        self.parallel_on &= !self.parallels.is_empty();
        next
    }

    /// The translation of the library after the one being read, if there is
    /// another.
    pub fn next_in_library(&self) -> Option<TranslationInfo> {
        let own = &self.current_translation().id;
        let at = self.library.iter().position(|t| t.id == *own).map_or(0, |i| i + 1);
        let (before, after) = self.library.split_at(at);
        after.iter().chain(before).find(|t| t.id != *own).cloned()
    }

    /// Whether something opened from Vespers fills the screen: the office, or
    /// the chapter of the day.
    pub fn within_vespers(&self) -> bool {
        self.office_place.is_some() || self.daily_chapter
    }

    /// Whether a second translation is on screen right now.
    pub fn is_parallel(&self) -> bool {
        self.parallel_on && !self.parallels.is_empty()
    }

    /// Memory items waiting for review.
    pub fn due_count(&self) -> usize {
        self.memorize_data.deck.due_count(Utc::now())
    }

    /// Days in a row, whichever part of Vesper kept them.
    pub fn streak(&self) -> Streak {
        self.usage.streak(today())
    }

    /// Whether today already counts for the streak.
    pub fn day_kept(&self) -> bool {
        self.usage.kept(today())
    }

    /// Whether today's office is still to be prayed or finished.
    pub fn office_left(&self) -> bool {
        let finished = self.vespers.today.as_ref().is_some_and(|t| t.date == today() && t.finished);
        !finished && !self.vespers.settings.parts.is_empty()
    }

    /// How many seconds each passage of the office's memory part should take.
    pub fn review_times(&self) -> Vec<u32> {
        let items = &self.memorize_data.deck.items;
        let most = self.vespers.settings.memory_items as usize;
        SessionPlanner::build_daily_interleaved(items, Utc::now(), most)
            .iter()
            .filter_map(|key| self.memorize_data.deck.get(key))
            .map(MemoryItem::expected_seconds)
            .collect()
    }

    /// Items a daily session of at most `max` would hold. Zero only while there is nothing to practise at all.
    pub fn review_count(&self, max: usize) -> usize {
        SessionPlanner::build_daily_interleaved(&self.memorize_data.deck.items, Utc::now(), max).len()
    }

    pub fn select_verse(&mut self, verse: Option<u16>, extend_range: bool) {
        self.note_editor_open = false;
        if self.side_pick.take().is_some() {
            // Verses are tapped anew in another translation.
            (self.current.verse, self.current.verse_end) = (None, None);
        }
        pick(&mut self.current, verse, extend_range);
    }

    /// Selects a verse in a translation alongside, by its own numbering.
    pub fn select_side_verse(&mut self, side: usize, chapter: u16, verse: u16, extend_range: bool) {
        self.note_editor_open = false;
        let Some(side) = self.sides.get(side) else {
            return;
        };
        let mut passage = self
            .side_pick
            .take()
            .filter(|p| p.translation == side.info.id && p.passage.chapter == chapter)
            .map_or_else(|| PassageRef::chapter(self.current.book_id.clone(), chapter), |p| p.passage);
        pick(&mut passage, Some(verse), extend_range);

        let numbers = side.rows_of(&passage).and_then(|(first, last)| {
            let verses = &self.current_chapter()?.verses;
            Some((verses.get(first)?.number, verses.get(last)?.number))
        });
        let translation = side.info.id.clone();
        self.current.verse = numbers.map(|(start, _)| start);
        self.current.verse_end = numbers.filter(|(s, e)| s < e).map(|(_, end)| end);
        self.side_pick = numbers.map(|_| SidePick { translation, passage });
    }

    /// The translation alongside in which the selection was made, by position.
    pub fn picked_side(&self) -> Option<usize> {
        let pick = self.side_pick.as_ref()?;
        self.sides
            .iter()
            .position(|s| s.info.id == pick.translation && s.chapter(pick.passage.chapter).is_some())
    }

    /// The selection as the translation it was made in has it.
    pub fn picked(&self) -> Option<Picked<'_>> {
        if let (Some(at), Some(pick)) = (self.picked_side(), &self.side_pick) {
            return Some(Picked {
                translation: &self.sides[at].info,
                chapter: self.sides[at].chapter(pick.passage.chapter)?,
                passage: &pick.passage,
            });
        }
        self.current.verse?;
        Some(Picked {
            translation: self.shown_translation(),
            chapter: self.current_chapter()?,
            passage: &self.current,
        })
    }

    fn picked_key(&self) -> Option<MemoryItemKey> {
        let picked = self.picked()?;
        let language = LanguageCode(picked.translation.language.clone());
        Some(MemoryItemKey::verse(picked.passage, language).in_edition(&picked.translation.code))
    }

    /// Takes the selected verses out of the deck again and returns their entry
    /// with its place in it, so that this can be undone.
    pub fn forget_selection(&mut self) -> Option<(usize, MemoryItem)> {
        let key = self.picked_key()?;
        let at = self.memorize_data.deck.items.iter().position(|i| i.key == key)?;
        let item = self.memorize_data.deck.remove(&key)?;
        let _ = self.memorize_store.save(&self.memorize_data);
        Some((at, item))
    }

    /// "John 3:16" in the words of the translation being read.
    pub fn place_name(&self, passage: &PassageRef) -> String {
        let book = self.books().iter().find(|b| b.id.eq_ignore_ascii_case(&passage.book_id));
        format_passage_ref(passage, book.map(|b| b.name.as_str()))
    }

    /// The book's name as the translation being read has it.
    pub fn book_name(&self, book_id: &str) -> String {
        let book = self.books().iter().find(|b| b.id.eq_ignore_ascii_case(book_id));
        book.map_or_else(|| canonical_book_name(book_id).unwrap_or(book_id).to_string(), |b| b.name.clone())
    }

    /// The chapter in which a saved place is found in the translation being read.
    fn chapter_here(&self, passage: &PassageRef, translation: &str) -> u16 {
        if translation.is_empty() {
            return passage.chapter;
        }
        let shown = &self.bible_repo.translation_of(&passage.book_id).id;
        let chapters = counterpart_chapters(translation, shown, &passage.book_id, passage.chapter);
        chapters.first().copied().unwrap_or(passage.chapter)
    }

    /// Whether a ribbon lies in a chapter.
    pub fn lies_in(&self, ribbon: &Ribbon, book_id: &str, chapter: u16) -> bool {
        ribbon.passage.book_id.eq_ignore_ascii_case(book_id)
            && self.chapter_here(&ribbon.passage, &ribbon.translation) == chapter
    }

    /// The ribbon that goes along from a chapter to the next one: of those in
    /// it, the one last used.
    pub fn followed_ribbon(&self, book_id: &str, chapter: u16) -> Option<&Ribbon> {
        let here = self.study.ribbons.iter().filter(|r| self.lies_in(r, book_id, chapter));
        here.max_by_key(|r| r.used_at)
    }

    /// The favourite for exactly this passage of the translation being read.
    pub fn favourite_at(&self, passage: &PassageRef) -> Option<&Favourite> {
        self.study.favourites.iter().find(|f| {
            f.passage.book_id.eq_ignore_ascii_case(&passage.book_id)
                && f.passage.selected_range() == passage.selected_range()
                && self.chapter_here(&f.passage, &f.translation) == passage.chapter
        })
    }

    /// Whether exactly the selected verses are in the deck.
    pub fn is_selection_memorized(&self) -> bool {
        self.picked_key().is_some_and(|key| self.memorize_data.deck.contains(&key))
    }

    /// Passages of a chapter that are being memorized in a translation.
    pub fn memorized_in(&self, translation: &TranslationInfo, book_id: &str) -> Vec<&MemoryItemKey> {
        let language = normalize_language(&LanguageCode(translation.language.clone()));
        let of_book = |key: &&MemoryItemKey| {
            key.edition == translation.code.trim()
                && key.language == language
                && key.canonical_id.get(..book_id.len()).is_some_and(|b| b.eq_ignore_ascii_case(book_id))
        };
        self.memorize_data.deck.items.iter().map(|item| &item.key).filter(of_book).collect()
    }

    /// Collects the text of the currently selected verse or verse range.
    pub fn selected_verse_text(&self) -> Option<(String, String)> {
        let picked = self.picked()?;
        let (start, end) = picked.passage.selected_range()?;
        let verses: Vec<&str> = picked
            .chapter
            .verses
            .iter()
            .filter(|v| v.number >= start && v.number <= end)
            .map(|v| v.text.as_str())
            .collect();
        if verses.is_empty() {
            return None;
        }
        Some((picked.title(), verses.join(" ")))
    }

    /// Adds the selected verses to the deck, in the translation they were selected in.
    pub fn save_selected_verse_to_memorize(&mut self) -> Result<String, String> {
        let (title, text) = self
            .selected_verse_text()
            .ok_or_else(|| "Select a verse first".to_string())?;
        let picked = self.picked().ok_or_else(|| "Select a verse first".to_string())?;
        let lang = LanguageCode(picked.translation.language.clone());
        let code = picked.translation.code.clone();
        let passage = picked.passage.clone();

        match add_verse_to_deck(
            &mut self.memorize_data.deck,
            &passage,
            title.clone(),
            code.clone(),
            &lang,
            text,
            Utc::now(),
        ) {
            Ok(_) => {
                let _ = self.memorize_store.save(&self.memorize_data);
                Ok(format!("Added {title} ({code}) to Memorize"))
            }
            Err(DeckError::AlreadyExists(_)) => Err(format!("{title} ({code}) is already in Memorize")),
            Err(err) => Err(format!("{title} ({code}): {err}")),
        }
    }

    // -----------------------------------------------------------------------
    // Memorization Session Lifecycle
    // -----------------------------------------------------------------------

    pub fn start_daily_memorize_session(&mut self) {
        let now = Utc::now();
        let session = ActiveSession::daily(&self.memorize_data.deck.items, now, DAILY_ITEMS);
        if session.current().is_none() {
            self.start_freeplay_session(FreeplayFilter::all());
            return;
        }
        self.init_practice_from_session(session);
    }

    pub fn start_freeplay_session(&mut self, filter: FreeplayFilter) {
        let now = Utc::now();
        let session = ActiveSession::freeplay(&self.memorize_data.deck.items, filter, now);
        if session.current().is_none() {
            self.toast_message = Some("Add a verse or prayer to your deck first.".into());
            return;
        }
        self.init_practice_from_session(session);
    }

    pub fn start_practice_single_item(&mut self, storage_id: &str) {
        let items = &self.memorize_data.deck.items;
        if let Some(item) = items.iter().find(|i| i.key.storage_id() == storage_id) {
            self.start_freeplay_session(FreeplayFilter::only(item.key.clone()));
        }
    }

    /// Goes on after a finished session: with the same passage if it was about
    /// only one, otherwise with all of them.
    pub fn keep_practising(&mut self) {
        let only = self.active_practice.as_ref().and_then(|p| p.session.freeplay_filter.only.clone());
        self.start_freeplay_session(FreeplayFilter { only, ..FreeplayFilter::all() });
    }

    pub fn init_practice_from_session(&mut self, session: ActiveSession) {
        self.active_practice = Some(ActivePracticeState {
            session,
            item: None,
            stage: LearningStage::Read,
            passage: Passage::default(),
            exercise: ActiveExercise::Read,
            helped: false,
            result: None,
            missed: None,
            mistakes: 0,
            mistake_at: None,
            wrong_key: None,
            turn: 0,
            follow: Follow::default(),
            accuracy_sum: 0.0,
            accuracy_count: 0,
        });
        self.practice_open_item();
    }

    /// Shows the session's current item in the exercise it is ready for.
    fn practice_open_item(&mut self) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        practice.item = practice.session.current().cloned();
        practice.helped = false;
        practice.result = None;
        let item = practice.item.as_ref().and_then(|key| self.memorize_data.deck.get(key));
        if let Some(stage) = item.map(MemoryItem::stage) {
            self.practice_open_stage(stage);
        }
    }

    fn practice_open_stage(&mut self, stage: LearningStage) {
        let deck = &self.memorize_data.deck;
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        let Some(item) = practice.item.as_ref().and_then(|key| deck.get(key)) else {
            return;
        };
        practice.stage = stage;
        practice.passage = item.passage();
        practice.exercise = build_exercise(item, &practice.passage, stage);
        practice.missed = None;
        practice.mistakes = 0;
        practice.mistake_at = None;
        practice.wrong_key = None;
        practice.turn = next_turn();
        practice.follow = Follow::default();
    }

    /// Another exercise for the item on screen, chosen by the learner.
    pub fn practice_select_stage(&mut self, stage: LearningStage) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        if practice.result.is_some() || matches!(practice.exercise, ActiveExercise::Complete { .. }) {
            return;
        }
        practice.helped |= stage == LearningStage::Read || practice.exercise.has_misses();
        self.practice_open_stage(stage);
    }

    /// Answers with one of the options on screen.
    pub fn practice_choose(&mut self, option: usize) -> bool {
        let Some(practice) = &mut self.active_practice else {
            return false;
        };
        let (right, answer) = match &mut practice.exercise {
            ActiveExercise::Cloze(ex) => {
                let answer = ex.current().map(|i| ex.answer(i).to_string());
                (ex.choose(option), answer)
            }
            ActiveExercise::PhraseOrder(ex) => {
                let answer = ex.phrases.get(ex.placed.len()).cloned();
                (ex.choose(option), answer)
            }
            _ => return false,
        };
        let Some(right) = right else {
            return false;
        };
        practice.missed = answer.filter(|_| !right);
        if !right {
            practice.mistake(None);
        }
        self.practice_settle();
        true
    }

    /// A letter typed or tapped. Where there is something to choose, it stands
    /// for the option that begins with it, and is a slip if there is none.
    /// Returns whether it was meant for the exercise.
    pub fn practice_letter(&mut self, ch: char) -> bool {
        let Some(practice) = &mut self.active_practice else {
            return false;
        };
        if practice.result.is_some() {
            return false;
        }
        let ex = match &mut practice.exercise {
            ActiveExercise::FirstLetter(ex) => ex,
            ActiveExercise::Cloze(ex) => {
                let option = ex.typed(ch);
                return option.is_some_and(|option| self.practice_choose(option));
            }
            ActiveExercise::PhraseOrder(ex) => {
                let option = ex.typed(ch);
                return option.is_some_and(|option| self.practice_choose(option));
            }
            ActiveExercise::Read | ActiveExercise::Complete { .. } => return false,
        };
        match ex.handle_char(ch) {
            FirstLetterOutcome::Matched | FirstLetterOutcome::Completed => {}
            FirstLetterOutcome::Missed => practice.mistake(Some(ch)),
            FirstLetterOutcome::Ignored => return false,
        }
        self.practice_settle();
        true
    }

    /// Shows the word asked for.
    pub fn practice_peek(&mut self) {
        if let Some(practice) = &mut self.active_practice
            && let ActiveExercise::FirstLetter(ex) = &mut practice.exercise
        {
            ex.peek();
            self.practice_settle();
        }
    }

    /// Shows all that is still hidden, which then counts as not known.
    pub fn practice_show_rest(&mut self) {
        if let Some(practice) = &mut self.active_practice {
            practice.exercise.show_rest();
            self.practice_settle();
        }
    }

    /// Counts the exercise once its last question is answered.
    fn practice_settle(&mut self) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        if practice.result.is_some() || !practice.exercise.is_answered() {
            return;
        }
        let Some(tally) = practice.exercise.tally() else {
            return;
        };
        let accuracy = tally.accuracy();
        practice.accuracy_sum += accuracy;
        practice.accuracy_count += 1;
        let rating = match ReviewRating::from_accuracy(accuracy) {
            ReviewRating::Good | ReviewRating::Easy if practice.helped => ReviewRating::Hard,
            rating => rating,
        };
        let outcome = practice.session.record_review(
            &mut self.memorize_data.deck.items,
            practice.stage,
            rating,
            Utc::now(),
            &mut self.memorize_data.streak,
        );
        if matches!(outcome, ReviewOutcome::DailyComplete { .. } | ReviewOutcome::FreeplayComplete { .. }) {
            self.usage.finish_session(today(), practice.session.distinct_reviewed());
            self.usage.save(today());
        }
        practice.result = Some(PracticeResult { tally, outcome });
        let _ = self.memorize_store.save(&self.memorize_data);
    }

    /// From reading to the exercise, and from an answered exercise to the next
    /// item or the end. Does nothing while there is something to answer.
    pub fn practice_next(&mut self) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        if matches!(practice.exercise, ActiveExercise::Read) {
            let stage = (practice.item.as_ref())
                .and_then(|key| self.memorize_data.deck.get(key))
                .map_or(LearningStage::Read, MemoryItem::stage);
            self.practice_open_stage(stage.max(LearningStage::PhraseOrder));
            return;
        }
        let Some(result) = practice.result.take() else {
            return;
        };
        let was_daily = match result.outcome {
            ReviewOutcome::Next(_) => return self.practice_open_item(),
            ReviewOutcome::DailyComplete { .. } => true,
            ReviewOutcome::FreeplayComplete { .. } | ReviewOutcome::NoActiveItem => false,
        };
        practice.exercise = ActiveExercise::Complete {
            was_daily,
            items_reviewed: practice.session.distinct_reviewed(),
            right_pct: (practice.accuracy_count > 0)
                .then(|| (practice.accuracy_sum / practice.accuracy_count as f32 * 100.0).round() as u32),
            streak_days: self.usage.streak(today()).current,
        };
        practice.turn = next_turn();
        practice.follow = Follow::default();
    }

    /// Puts a prayer in one language into the deck.
    pub fn memorize_prayer(&mut self, id: &str, language: &str) {
        let language = LanguageCode(language.into());
        if add_prayer_to_deck(&mut self.memorize_data.deck, id, &language, Utc::now()).is_ok() {
            let _ = self.memorize_store.save(&self.memorize_data);
        }
    }

    /// The deck's entry for a prayer in one language.
    pub fn memorized_prayer(&self, id: &str, language: &str) -> Option<&MemoryItem> {
        self.memorize_data
            .deck
            .get(&MemoryItemKey::prayer(id, LanguageCode(language.into())))
    }

    pub fn remove_memorize_item_by_storage_id(&mut self, storage_id: &str) {
        if let Some(key) = self
            .memorize_data
            .deck
            .items
            .iter()
            .find(|i| i.key.storage_id() == storage_id)
            .map(|i| i.key.clone())
        {
            self.memorize_data.deck.remove(&key);
            let _ = self.memorize_store.save(&self.memorize_data);
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// Selects a verse, extends the selection to it, or lets go of it again.
fn pick(passage: &mut PassageRef, verse: Option<u16>, extend: bool) {
    let (verse, end) = match (verse, passage.verse) {
        (Some(v), Some(existing)) if extend && v != existing => {
            (Some(existing.min(v)), Some(existing.max(v)))
        }
        (Some(v), Some(existing)) if v == existing && passage.verse_end.is_none() => (None, None),
        (verse, _) => (verse, None),
    };
    (passage.verse, passage.verse_end) = (verse, end);
}

fn build_exercise(item: &MemoryItem, passage: &Passage, stage: LearningStage) -> ActiveExercise {
    let language = &item.key.language;
    let letters = |by_heart| {
        ActiveExercise::FirstLetter(FirstLetterExercise::new(passage, language, by_heart))
    };
    let exercise = match stage {
        LearningStage::Read => return ActiveExercise::Read,
        LearningStage::WordStarts | LearningStage::ClozeMost => ActiveExercise::Cloze(
            ClozeExercise::new(passage, language, stage, item.review.total_reviews),
        ),
        LearningStage::PhraseOrder => {
            ActiveExercise::PhraseOrder(PhraseOrderExercise::new(passage, language))
        }
        LearningStage::FirstLetters => letters(false),
        LearningStage::FromMemory => letters(true),
    };
    // A single word leaves nothing to put in order.
    if exercise.tally().is_none() { letters(false) } else { exercise }
}

pub fn format_memory_key_badge(key: &MemoryItemKey) -> String {
    key.language.badge()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_cross_into_other_books() {
        let mut state = AppState::new();
        state.current = PassageRef::chapter("GEN", 1);
        assert_eq!(state.neighbour(-1), None);
        assert_eq!(state.neighbour(1), Some(PassageRef::chapter("GEN", 2)));
        state.current = PassageRef::chapter("GEN", 50);
        assert_eq!(state.neighbour(1), Some(PassageRef::chapter("EXO", 1)));
        state.current = PassageRef::chapter("EXO", 1);
        assert_eq!(state.neighbour(-1), Some(PassageRef::chapter("GEN", 50)));
        state.current = PassageRef::chapter("REV", 22);
        assert_eq!(state.neighbour(1), None);
    }

    fn translation(id: &str) -> TranslationInfo {
        bundled::bundled_translation(id).unwrap().info.clone()
    }

    fn library(state: &AppState) -> Vec<&str> {
        state.library.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn library_grows_and_shrinks_but_never_empties() {
        let mut state = AppState::new();
        state.library = vec![translation("eng_kjv")];
        assert_eq!(state.remove_from_library("eng_kjv"), None);
        assert_eq!(library(&state), ["eng_kjv"]);
        assert_eq!(state.next_in_library(), None);

        state.add_to_library(translation("lat_clv"));
        state.add_to_library(translation("lat_clv"));
        state.add_to_library(translation("deu_l12"));
        assert_eq!(library(&state), ["eng_kjv", "lat_clv", "deu_l12"]);
        assert_eq!(state.next_in_library().unwrap().id, "lat_clv");
    }

    #[test]
    fn a_removed_translation_is_no_longer_used_anywhere() {
        let mut state = AppState::new();
        state.library = ["eng_kjv", "lat_clv", "deu_l12"].map(translation).to_vec();
        state.parallels = vec![translation("lat_clv")];
        state.parallel_on = true;
        state.vespers.settings.verse_translation = Some(translation("lat_clv"));
        assert_eq!(state.remove_from_library("lat_clv"), None, "another one is being read");
        assert!(state.parallels.is_empty() && !state.parallel_on);
        assert_eq!(state.vespers.settings.verse_translation, None);

        // The one alongside takes the place of the one being read.
        state.parallels = vec![translation("deu_l12")];
        state.parallel_on = true;
        assert_eq!(state.remove_from_library("eng_kjv").unwrap().id, "deu_l12");
        assert_eq!(library(&state), ["deu_l12"]);
        assert!(!state.is_parallel());
    }

    /// Psalm 23 in English with the Vulgate, which has it as 22, alongside.
    fn shepherd_psalm() -> AppState {
        let mut state = AppState::new();
        state.memorize_data = MemorizeData::default();
        state.current = PassageRef::chapter("PSA", 23);
        let english = bundled::bundled_chapter("eng_kjv", "PSA", 23).unwrap();
        let latin = bundled::bundled_chapter("lat_clv", "PSA", 22).unwrap();
        state.sides = vec![Side {
            info: bundled::bundled_translation("lat_clv").unwrap().info.clone(),
            text: SideText::Ready {
                rows: crate::parallel::align("eng_kjv", &english, "lat_clv", std::slice::from_ref(&latin)),
                chapters: vec![Arc::new(latin)],
            },
        }];
        state.current_chapter_data = Some(Arc::new(english));
        state
    }

    fn save(state: &mut AppState) -> MemoryItemKey {
        state.memorize_store = MemorizeStore::at(
            std::env::temp_dir().join(format!("vesper-state-test-{}.json", std::process::id())),
        );
        state.save_selected_verse_to_memorize().unwrap();
        state.memorize_data.deck.items.last().unwrap().key.clone()
    }

    #[test]
    fn a_verse_is_memorized_in_the_translation_it_was_tapped_in() {
        let mut state = shepherd_psalm();
        state.select_side_verse(0, 22, 4, false);
        assert_eq!(state.current.verse, Some(4), "the English verse beside it");
        assert_eq!(state.picked().unwrap().translation.id, "lat_clv");
        let (_, text) = state.selected_verse_text().unwrap();
        assert!(text.contains("mortis"), "{text}");
        assert!(!state.is_selection_memorized());
        let latin = save(&mut state);
        assert_eq!((latin.canonical_id.as_str(), latin.language.0.as_str()), ("PSA:22:4", "lat"));
        assert!(state.is_selection_memorized());

        state.select_verse(Some(4), false);
        assert_eq!(state.current.verse, Some(4), "a tap on the other column moves the selection");
        assert_eq!(state.picked_side(), None);
        assert!(!state.is_selection_memorized());
        assert_eq!(save(&mut state).canonical_id, "PSA:23:4");

        let marked = |state: &AppState, id: &str| {
            state.memorized_in(&bundled::bundled_translation(id).unwrap().info, "PSA").len()
        };
        assert_eq!((marked(&state, "lat_clv"), marked(&state, "eng_kjv"), marked(&state, "BSB")), (1, 1, 0));
    }

    #[test]
    fn memorizing_again_takes_the_verse_out_and_keeps_what_was_learned() {
        let mut state = shepherd_psalm();
        state.select_side_verse(0, 22, 4, false);
        save(&mut state);
        state.select_verse(Some(4), false);
        save(&mut state);
        assert!(state.forget_selection().is_some() && !state.is_selection_memorized());
        assert!(state.forget_selection().is_none());
        state.select_side_verse(0, 22, 4, false);
        assert!(state.is_selection_memorized(), "the Latin verse is still there");
        state.memorize_data.deck.items[0].review.total_reviews = 7;
        let (at, item) = state.forget_selection().unwrap();
        assert_eq!((at, item.review.total_reviews), (0, 7));
    }

    #[test]
    fn a_ribbon_is_found_where_psalms_are_numbered_differently() {
        let mut state = AppState::new();
        state.study = StudyStore::new();
        state.study.add_ribbon("Psalms", PassageRef::chapter("PSA", 22), "lat_clv");
        state.study.add_ribbon("John", PassageRef::chapter("JHN", 3), "lat_clv");
        assert_eq!(state.current_translation().id, "eng_kjv");
        assert_eq!(state.followed_ribbon("PSA", 23).unwrap().label, "Psalms");
        assert!(state.followed_ribbon("PSA", 22).is_none());
        assert_eq!(state.followed_ribbon("JHN", 3).unwrap().label, "John");
        state.study.add_favourite(PassageRef::verse("PSA", 22, 1), "lat_clv", "");
        assert!(state.favourite_at(&PassageRef::verse("PSA", 23, 1)).is_some());
        assert!(state.favourite_at(&PassageRef::chapter("PSA", 23)).is_none());
    }

    #[test]
    fn selecting_alongside_extends_and_lets_go() {
        let mut state = shepherd_psalm();
        state.select_side_verse(0, 22, 4, false);
        state.select_side_verse(0, 22, 2, true);
        assert_eq!(state.current.selected_range(), Some((2, 4)));
        assert!(state.picked().unwrap().title().ends_with("22:2–4"));
        state.select_side_verse(0, 22, 3, false);
        state.select_side_verse(0, 22, 3, false);
        assert_eq!((state.current.verse, &state.side_pick), (None, &None));
        assert!(state.picked().is_none());
    }

    #[test]
    fn theme_cycles_across_light_dark_sepia() {
        let mut state = AppState::new();
        state.set_theme_mode(ThemeMode::Light);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Sepia);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Dark);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Light);
    }

    fn practising(prayers: &[&str]) -> AppState {
        let mut state = AppState::new();
        state.memorize_store = MemorizeStore::at(
            std::env::temp_dir().join(format!("vesper-practice-{}", next_turn())),
        );
        state.memorize_data = MemorizeData::default();
        for id in prayers {
            let (id, language) = id.split_once("::").unwrap();
            state.memorize_prayer(id, language);
        }
        state.start_daily_memorize_session();
        state
    }

    fn practice(state: &AppState) -> &ActivePracticeState {
        state.active_practice.as_ref().unwrap()
    }

    /// Answers the next question right or wrong.
    fn answer(state: &mut AppState, right: bool) {
        let options: Vec<bool> = match &practice(state).exercise {
            ActiveExercise::Cloze(ex) => {
                let i = ex.current().unwrap();
                ex.blanks[i].options.iter().map(|o| o == ex.answer(i)).collect()
            }
            ActiveExercise::PhraseOrder(ex) => {
                ex.options().iter().map(|o| o.1).collect()
            }
            ActiveExercise::FirstLetter(ex) => {
                let first = ex.current_word().unwrap().chars().next().unwrap();
                if !right {
                    assert!(state.practice_letter('0'));
                    assert!(practice(state).is_pausing() && !practice(state).exercise.is_answered());
                }
                assert!(state.practice_letter(first));
                return;
            }
            other => panic!("nothing to answer in {other:?}"),
        };
        assert!(state.practice_choose(options.iter().position(|o| *o == right).unwrap()));
    }

    fn answer_all(state: &mut AppState, right: bool) {
        while practice(state).result.is_none() {
            answer(state, right);
        }
    }

    #[test]
    fn an_empty_deck_starts_no_session() {
        let mut state = practising(&[]);
        assert!(state.active_practice.is_none());
        assert_eq!(state.review_count(3), 0);
        state.start_freeplay_session(FreeplayFilter::all());
        assert!(state.active_practice.is_none());
    }

    #[test]
    fn reading_leads_to_an_exercise_and_is_not_a_success() {
        let mut state = practising(&["glory-be::eng"]);
        assert!(matches!(practice(&state).exercise, ActiveExercise::Read));
        let before = state.memorize_data.clone();
        state.practice_next();
        assert!(matches!(practice(&state).exercise, ActiveExercise::PhraseOrder(_)));
        assert_eq!(state.memorize_data, before);
        // Going on without answering is not possible.
        state.practice_next();
        assert!(practice(&state).session.reviewed.is_empty());
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Easy);
        assert_eq!(state.memorize_data.deck.items[0].review.current_stage, LearningStage::WordStarts);
        // The next step follows on the same day, and then it is enough.
        state.practice_next();
        answer_all(&mut state, true);
        state.practice_next();
        assert!(matches!(
            practice(&state).exercise,
            ActiveExercise::Complete { was_daily: true, items_reviewed: 1, right_pct: Some(100), .. }
        ));
    }

    #[test]
    fn every_exercise_is_rated_by_what_was_right() {
        for stage in [
            LearningStage::PhraseOrder,
            LearningStage::WordStarts,
            LearningStage::ClozeMost,
            LearningStage::FirstLetters,
            LearningStage::FromMemory,
        ] {
            for (right, rating) in [(true, ReviewRating::Easy), (false, ReviewRating::Again)] {
                let mut state = practising(&["glory-be::eng"]);
                state.practice_select_stage(stage);
                assert_eq!(practice(&state).stage, stage);
                answer_all(&mut state, right);
                assert_eq!(practice(&state).session.reviewed[0].1, rating, "{stage:?}");
                assert_eq!(practice(&state).result.as_ref().unwrap().tally.all_right(), right);
            }
            // Giving up counts as not known.
            let mut state = practising(&["glory-be::eng"]);
            state.practice_select_stage(stage);
            state.practice_show_rest();
            assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Again);
        }
    }

    #[test]
    fn a_word_typed_wrong_is_counted_once_and_has_to_be_typed() {
        let mut state = practising(&["glory-be::eng"]);
        state.practice_select_stage(LearningStage::FromMemory);
        answer(&mut state, true);
        assert!(!practice(&state).is_pausing());
        for _ in 0..3 {
            state.practice_letter('0');
        }
        let now = practice(&state);
        assert_eq!((now.mistakes, now.wrong_key), (3, Some('0')));
        assert!(now.is_pausing());
        answer_all(&mut state, true);
        let tally = practice(&state).result.as_ref().unwrap().tally;
        assert_eq!(tally.right + 1, tally.total);
    }

    #[test]
    fn a_long_prayer_goes_on_with_its_next_step_the_same_day() {
        let mut state = practising(&["nicene-creed::eng"]);
        assert_eq!(practice(&state).passage.part.as_deref(), Some("Part 1 of 6"));
        state.practice_next();
        answer_all(&mut state, true);
        assert_eq!(practice(&state).passage.part.as_deref(), Some("Part 1 of 6"));
        state.practice_next();
        assert_eq!(practice(&state).stage, LearningStage::WordStarts);
        answer_all(&mut state, true);
        state.practice_next();
        assert!(matches!(practice(&state).exercise, ActiveExercise::Complete { was_daily: true, .. }));
    }

    #[test]
    fn looking_at_the_text_first_is_not_knowing_it() {
        let mut state = practising(&["glory-be::eng"]);
        state.practice_next();
        state.practice_select_stage(LearningStage::Read);
        state.practice_next();
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Hard);
        // Nor is starting over after a mistake.
        let mut state = practising(&["glory-be::eng"]);
        state.practice_next();
        answer(&mut state, false);
        state.practice_select_stage(LearningStage::FromMemory);
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Hard);
    }

    #[test]
    fn a_session_of_two_shows_each_and_brings_back_the_missed_one() {
        let mut state = practising(&["glory-be::eng", "lords-prayer::lat"]);
        assert_eq!(state.review_count(3), 2);
        let mut shown = Vec::new();
        // The other one comes again for its next step.
        for right in [false, true, true, true] {
            shown.push(practice(&state).item.clone().unwrap());
            state.practice_next();
            answer_all(&mut state, right);
            // Its answers are still those of the same item.
            assert_eq!(practice(&state).item, shown.last().cloned());
            state.practice_next();
        }
        assert_ne!(shown[0], shown[1]);
        assert_eq!(shown.iter().filter(|key| **key == shown[0]).count(), 2);
        assert!(matches!(
            practice(&state).exercise,
            ActiveExercise::Complete { was_daily: true, items_reviewed: 2, right_pct: Some(75), .. }
        ));
        assert!(state.day_kept());
        assert_eq!((state.streak().current, state.usage.day(today()).passages), (1, 2));
        // Nothing is due any more, yet there is something to go over.
        assert_eq!(state.due_count(), 0);
        assert_eq!(state.review_count(1), 1);
    }
}
