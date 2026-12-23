use crate::bible_api::{CatalogEntry, DynamicBibleRepository, Loan, SourceConfig, bundled};
use crate::commentary::{ChapterCommentary, CommentaryManager};
use crate::data::BibleRepository;
use crate::memorize::{
    ActiveSession, ClozeExercise, FirstLetterExercise, FirstLetterOutcome, FreeplayFilter,
    LearningStage, MemorizeData, MemorizeStore, MemoryItem, MemoryItemKey, PhraseOrderExercise,
    ReferenceQuizExercise, ReviewOutcome, ReviewRating, SessionPlanner, add_prayer_to_deck,
    add_verse_to_deck, stages::Tally,
};
use crate::models::{AppTab, Book, Chapter, LanguageCode, PassageRef, TranslationInfo, Verse};
use crate::parallel::{ParallelMode, VersePos};
use crate::prefs::Prefs;
use crate::study::StudyStore;
use crate::theme::{Theme, ThemeMode, TypographySettings};
use crate::ui::memorize_session::{Follow, PracticeStage};
use crate::ui::memorize_view::MemorizeFilter;
use crate::vespers::Vespers;
use chrono::Utc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Most items in a daily practice session.
pub const DAILY_ITEMS: usize = 12;

/// Which panel is active in the left sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Books,
    Bookmarks,
    Notes,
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
}

/// Something laid over the page. Only one is open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Passages,
    Translations,
    Appearance,
    Search,
    Saved,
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
    Data,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::Reading,
        SettingsTab::Translations,
        SettingsTab::Commentaries,
        SettingsTab::Prayers,
        SettingsTab::Vespers,
        SettingsTab::Data,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Reading => "Reading",
            SettingsTab::Translations => "Translations",
            SettingsTab::Commentaries => "Commentaries",
            SettingsTab::Prayers => "Prayers",
            SettingsTab::Vespers => "Vespers",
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
    ReferenceQuiz(ReferenceQuizExercise),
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
            ActiveExercise::ReferenceQuiz(ex) => ex.tally(),
        };
        (tally.total > 0).then_some(tally)
    }

    fn is_answered(&self) -> bool {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => false,
            ActiveExercise::Cloze(ex) => ex.current().is_none(),
            ActiveExercise::PhraseOrder(ex) => ex.is_complete(),
            ActiveExercise::FirstLetter(ex) => ex.is_complete(),
            ActiveExercise::ReferenceQuiz(ex) => ex.is_complete(),
        }
    }

    /// Whether something has already been answered wrongly or shown.
    fn has_misses(&self) -> bool {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => false,
            ActiveExercise::Cloze(ex) => ex.blanks.iter().any(|b| b.known == Some(false)),
            ActiveExercise::PhraseOrder(ex) => ex.placed.contains(&Some(false)),
            ActiveExercise::FirstLetter(ex) => ex.known.contains(&false),
            ActiveExercise::ReferenceQuiz(ex) => ex.is_complete() && !ex.question.is_correct(),
        }
    }

    fn show_rest(&mut self) {
        match self {
            ActiveExercise::Read | ActiveExercise::Complete { .. } => {}
            ActiveExercise::Cloze(ex) => ex.show_rest(),
            ActiveExercise::PhraseOrder(ex) => ex.show_rest(),
            ActiveExercise::FirstLetter(ex) => ex.show_rest(),
            ActiveExercise::ReferenceQuiz(ex) => ex.show_rest(),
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
    pub exercise: ActiveExercise,
    /// The text was looked up, or another exercise left after a mistake.
    pub helped: bool,
    pub result: Option<PracticeResult>,
    /// What was just answered wrongly: the right word or phrase.
    pub missed: Option<String>,
    /// Wrong letters since the current word was reached.
    pub slips: usize,
    /// Never the same for two exercises, whatever the session.
    pub turn: u64,
    pub follow: Follow,
    accuracy_sum: f32,
    accuracy_count: usize,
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

    pub overlay: Option<Overlay>,

    pub vespers: Vespers,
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

    // Study tools (highlights, notes, bookmarks, history)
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
            overlay: None,
            vespers: Vespers::load(),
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
        let books = self.bible_repo.books();
        let at = books
            .iter()
            .position(|b| b.id.eq_ignore_ascii_case(&self.current.book_id))?;
        let chapter = self.current.chapter;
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

    /// Items a daily session of at most `max` would hold: those due, and some
    /// learned earlier. Zero only while there is nothing to practise at all.
    pub fn review_count(&self, max: usize) -> usize {
        SessionPlanner::build_daily_interleaved(&self.memorize_data.deck.items, Utc::now(), max).len()
    }

    pub fn select_verse(&mut self, verse: Option<u16>, extend_range: bool) {
        self.note_editor_open = false;
        match (verse, extend_range, self.current.verse) {
            (Some(v), true, Some(existing)) if v != existing => {
                let (s, e) = if existing <= v {
                    (existing, v)
                } else {
                    (v, existing)
                };
                self.current.verse = Some(s);
                self.current.verse_end = Some(e);
            }
            (Some(v), _, Some(existing)) if v == existing && self.current.verse_end.is_none() => {
                self.current.verse = None;
                self.current.verse_end = None;
            }
            (Some(v), _, _) => {
                self.current.verse = Some(v);
                self.current.verse_end = None;
            }
            (None, _, _) => {
                self.current.verse = None;
                self.current.verse_end = None;
            }
        }
    }

    /// Collects the text of the currently selected verse or verse range.
    pub fn selected_verse_text(&self) -> Option<(String, String)> {
        let (start, end) = self.current.selected_range()?;
        let chapter = self.current_chapter()?;
        let verses: Vec<&str> = chapter
            .verses
            .iter()
            .filter(|v| v.number >= start && v.number <= end)
            .map(|v| v.text.as_str())
            .collect();
        if verses.is_empty() {
            return None;
        }
        let title = if start == end {
            format!("{} {}:{start}", chapter.book_name, chapter.number)
        } else {
            format!("{} {}:{start}\u{2013}{end}", chapter.book_name, chapter.number)
        };
        Some((title, verses.join(" ")))
    }

    /// Saves the currently selected verse(s) in the active translation & language to the Memorize deck.
    pub fn save_selected_verse_to_memorize(&mut self) -> Result<String, String> {
        let (title, text) = self
            .selected_verse_text()
            .ok_or_else(|| "Select a verse first".to_string())?;
        let translation = self.shown_translation();
        let lang = LanguageCode(translation.language.clone());
        let badge = lang.badge();
        let code = translation.code.clone();

        match add_verse_to_deck(
            &mut self.memorize_data.deck,
            &self.current,
            title.clone(),
            code,
            &lang,
            text,
            Utc::now(),
        ) {
            Ok(_) => {
                let _ = self.memorize_store.save(&self.memorize_data);
                let msg = format!("Saved {title} ({badge}) to Memorize deck");
                self.toast_message = Some(msg.clone());
                Ok(msg)
            }
            Err(err) => {
                let msg = format!("{title} ({badge}): {err}");
                self.toast_message = Some(msg.clone());
                Err(msg)
            }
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
        let Some(item) = self
            .memorize_data
            .deck
            .items
            .iter()
            .find(|i| i.key.storage_id() == storage_id)
            .cloned()
        else {
            return;
        };
        let now = Utc::now();
        let mut session = ActiveSession::freeplay(&[item.clone()], FreeplayFilter::all(), now);
        session.queue = vec![item.key];
        session.position = 0;
        self.init_practice_from_session(session);
    }

    pub fn init_practice_from_session(&mut self, session: ActiveSession) {
        self.active_practice = Some(ActivePracticeState {
            session,
            item: None,
            stage: LearningStage::Read,
            exercise: ActiveExercise::Read,
            helped: false,
            result: None,
            missed: None,
            slips: 0,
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
        if let Some(stage) = item.map(exercise_stage) {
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
        practice.exercise = build_exercise(item, &deck.items, stage);
        practice.missed = None;
        practice.slips = 0;
        practice.turn = next_turn();
        practice.follow = Follow::default();
    }

    /// Another exercise for the item on screen, chosen by the learner.
    pub fn practice_select_stage(&mut self, ui_stage: PracticeStage) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        if practice.result.is_some() || matches!(practice.exercise, ActiveExercise::Complete { .. }) {
            return;
        }
        let known = (practice.item.as_ref())
            .and_then(|key| self.memorize_data.deck.get(key))
            .map_or(LearningStage::Read, |i| i.review.current_stage);
        let stage = match ui_stage {
            PracticeStage::Read => LearningStage::Read,
            PracticeStage::Cloze if known >= LearningStage::ClozeHeavy => LearningStage::ClozeHeavy,
            PracticeStage::Cloze => LearningStage::ClozeLight,
            PracticeStage::PhraseOrder => LearningStage::PhraseOrder,
            PracticeStage::FirstLetter => LearningStage::FirstLetters,
            PracticeStage::ReferenceQuiz => LearningStage::ReferenceQuiz,
        };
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
            ActiveExercise::ReferenceQuiz(ex) => (ex.choose(option), None),
            _ => return false,
        };
        let Some(right) = right else {
            return false;
        };
        practice.missed = answer.filter(|_| !right);
        self.practice_settle();
        true
    }

    /// A letter typed or tapped. Returns whether it was meant for the exercise.
    pub fn practice_letter(&mut self, ch: char) -> bool {
        let Some(practice) = &mut self.active_practice else {
            return false;
        };
        let ActiveExercise::FirstLetter(ex) = &mut practice.exercise else {
            return false;
        };
        let word = ex.current_word().map(str::to_string);
        if practice.result.is_some() {
            return false;
        }
        practice.missed = None;
        match ex.handle_char(ch) {
            FirstLetterOutcome::Matched | FirstLetterOutcome::Completed => practice.slips = 0,
            FirstLetterOutcome::Shown => {
                practice.slips = 0;
                practice.missed = word;
            }
            FirstLetterOutcome::Missed => practice.slips += 1,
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
            practice.missed = ex.current_word().map(str::to_string);
            practice.slips = 0;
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
        practice.slips = 0;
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
                .map_or(LearningStage::Read, exercise_stage);
            self.practice_open_stage(stage.max(LearningStage::ClozeLight));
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
            streak_days: self.memorize_data.streak.current,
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

pub fn learning_to_practice_stage(stage: LearningStage) -> PracticeStage {
    match stage {
        LearningStage::Read => PracticeStage::Read,
        LearningStage::ClozeLight | LearningStage::ClozeHeavy => PracticeStage::Cloze,
        LearningStage::PhraseOrder => PracticeStage::PhraseOrder,
        LearningStage::FirstLetters => PracticeStage::FirstLetter,
        LearningStage::ReferenceQuiz => PracticeStage::ReferenceQuiz,
    }
}

/// The exercise an item is ready for. Once every stage is passed, the quiz
/// takes turns with recalling the whole text.
fn exercise_stage(item: &MemoryItem) -> LearningStage {
    match item.review.current_stage {
        LearningStage::ReferenceQuiz if item.review.total_reviews % 2 == 1 => {
            LearningStage::FirstLetters
        }
        stage => stage,
    }
}

fn build_exercise(item: &MemoryItem, deck: &[MemoryItem], stage: LearningStage) -> ActiveExercise {
    let round = item.review.total_reviews;
    let exercise = match stage {
        LearningStage::Read => return ActiveExercise::Read,
        LearningStage::ClozeLight | LearningStage::ClozeHeavy => ActiveExercise::Cloze(
            ClozeExercise::for_stage(&item.text, &item.key.language, stage, round),
        ),
        LearningStage::PhraseOrder => ActiveExercise::PhraseOrder(PhraseOrderExercise::new(&item.text)),
        LearningStage::FirstLetters => ActiveExercise::FirstLetter(
            FirstLetterExercise::with_language(&item.text, &item.key.language),
        ),
        LearningStage::ReferenceQuiz => {
            // Halved, since only every other round is a quiz at the last stage.
            ActiveExercise::ReferenceQuiz(ReferenceQuizExercise::new(item, deck, round / 2))
        }
    };
    // A text too short for the exercise can still be asked for as a whole.
    if exercise.tally().is_none() {
        return ActiveExercise::ReferenceQuiz(ReferenceQuizExercise::new(item, deck, round));
    }
    exercise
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
                ex.options().iter().map(|&i| i == ex.placed.len()).collect()
            }
            ActiveExercise::ReferenceQuiz(ex) => {
                (0..4).map(|i| i == ex.question.correct_index).collect()
            }
            ActiveExercise::FirstLetter(ex) => {
                let first = ex.current_word().unwrap().chars().next().unwrap();
                if !right {
                    state.practice_letter('#');
                    return state.practice_peek();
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
        assert!(matches!(practice(&state).exercise, ActiveExercise::Cloze(_)));
        assert_eq!(state.memorize_data, before);
        // Going on without answering is not possible.
        state.practice_next();
        assert!(practice(&state).session.reviewed.is_empty());
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Easy);
        assert_eq!(state.memorize_data.deck.items[0].review.current_stage, LearningStage::ClozeHeavy);
        state.practice_next();
        assert!(matches!(
            practice(&state).exercise,
            ActiveExercise::Complete { was_daily: true, items_reviewed: 1, right_pct: Some(100), .. }
        ));
    }

    #[test]
    fn every_exercise_is_rated_by_what_was_right() {
        for stage in [
            PracticeStage::Cloze,
            PracticeStage::PhraseOrder,
            PracticeStage::FirstLetter,
            PracticeStage::ReferenceQuiz,
        ] {
            for (right, rating) in [(true, ReviewRating::Easy), (false, ReviewRating::Again)] {
                let mut state = practising(&["glory-be::eng"]);
                state.practice_select_stage(stage);
                let shown = match &practice(&state).exercise {
                    ActiveExercise::Cloze(_) => PracticeStage::Cloze,
                    ActiveExercise::PhraseOrder(_) => PracticeStage::PhraseOrder,
                    ActiveExercise::FirstLetter(_) => PracticeStage::FirstLetter,
                    ActiveExercise::ReferenceQuiz(_) => PracticeStage::ReferenceQuiz,
                    other => panic!("{other:?}"),
                };
                assert_eq!(shown, stage);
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
    fn looking_at_the_text_first_is_not_knowing_it() {
        let mut state = practising(&["glory-be::eng"]);
        state.practice_next();
        state.practice_select_stage(PracticeStage::Read);
        state.practice_next();
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Hard);
        // Nor is starting over after a mistake.
        let mut state = practising(&["glory-be::eng"]);
        state.practice_next();
        answer(&mut state, false);
        state.practice_select_stage(PracticeStage::ReferenceQuiz);
        answer_all(&mut state, true);
        assert_eq!(practice(&state).session.reviewed[0].1, ReviewRating::Hard);
    }

    #[test]
    fn a_session_of_two_shows_each_and_brings_back_the_missed_one() {
        let mut state = practising(&["glory-be::eng", "lords-prayer::lat"]);
        assert_eq!(state.review_count(3), 2);
        let mut shown = Vec::new();
        for right in [false, true, true] {
            shown.push(practice(&state).item.clone().unwrap());
            state.practice_next();
            answer_all(&mut state, right);
            // Its answers are still those of the same item.
            assert_eq!(practice(&state).item, shown.last().cloned());
            state.practice_next();
        }
        assert_eq!(shown[0], shown[2]);
        assert_ne!(shown[0], shown[1]);
        assert!(matches!(
            practice(&state).exercise,
            ActiveExercise::Complete { was_daily: true, items_reviewed: 2, right_pct: Some(67), .. }
        ));
        // Nothing is due any more, yet there is something to go over.
        assert_eq!(state.due_count(), 0);
        assert_eq!(state.review_count(1), 1);
    }
}
