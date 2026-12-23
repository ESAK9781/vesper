use crate::bible_api::{CatalogEntry, DynamicBibleRepository, SourceConfig, bundled};
use crate::commentary::{ChapterCommentary, CommentaryManager};
use crate::data::BibleRepository;
use crate::memorize::{
    ActiveSession, ClozeExercise, FirstLetterExercise, FirstLetterOutcome, FreeplayFilter,
    LearningStage, MemorizeData, MemorizeStore, MemoryItem, MemoryItemKey, PhraseOrderExercise,
    ReferenceQuizExercise, ReviewOutcome, ReviewRating, add_prayer_to_deck, add_verse_to_deck,
};
use crate::models::{AppTab, Book, Chapter, LanguageCode, PassageRef, TranslationInfo, Verse};
use crate::parallel::{ParallelMode, VersePos};
use crate::prefs::Prefs;
use crate::study::StudyStore;
use crate::theme::{Theme, ThemeMode, TypographySettings};
use crate::ui::memorize_session::{PracticeStage, Sm2Rating};
use crate::ui::memorize_view::MemorizeFilter;
use crate::vespers::Vespers;
use chrono::Utc;
use std::sync::{Arc, Mutex};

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
    Rating {
        previous_mastery: f32,
        suggested_rating: ReviewRating,
    },
    Complete {
        was_daily: bool,
        items_reviewed: usize,
        avg_accuracy_pct: f32,
        mastery_delta_pct: f32,
        streak_days: u32,
    },
}

/// Runtime state for an active memorization session.
#[derive(Debug, Clone)]
pub struct ActivePracticeState {
    pub session: ActiveSession,
    pub stage: LearningStage,
    pub completed_stages: Vec<PracticeStage>,
    pub exercise: ActiveExercise,
    pub last_input_error: bool,
    pub accuracy_sum: f32,
    pub accuracy_count: usize,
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
    /// Where to return to after the office's readings.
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
            parallels: prefs.parallels,
            parallel_on: prefs.parallel_on,
            hide_tab_labels: prefs.hide_tab_labels,
            parallel_mode: prefs.parallel_mode,
            sides: Vec::new(),
            overlay: None,
            vespers: Vespers::load(),
            office_place: None,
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
            // Readings of the office are a detour, not the reader's place.
            passage: Some(self.resume_passage.clone().unwrap_or_else(|| self.current.clone())),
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

    /// Whether a second translation is on screen right now.
    pub fn is_parallel(&self) -> bool {
        self.parallel_on && !self.parallels.is_empty()
    }

    /// Memory items waiting for review.
    pub fn due_count(&self) -> usize {
        self.memorize_data.deck.due_count(Utc::now())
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
        let translation = self.current_translation();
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
        let session = ActiveSession::daily(&self.memorize_data.deck.items, now, 12);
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
        let stage = session
            .current()
            .and_then(|k| self.memorize_data.deck.get(k))
            .map(|i| i.review.current_stage)
            .unwrap_or(LearningStage::Read);

        let exercise = self.build_exercise_for_current(&session, stage);
        let completed_stages = completed_stages_before(stage);
        self.active_practice = Some(ActivePracticeState {
            session,
            stage,
            completed_stages,
            exercise,
            last_input_error: false,
            accuracy_sum: 0.0,
            accuracy_count: 0,
        });
    }

    fn build_exercise_for_current(
        &self,
        session: &ActiveSession,
        stage: LearningStage,
    ) -> ActiveExercise {
        let Some(key) = session.current() else {
            return ActiveExercise::Read;
        };
        let Some(item) = self.memorize_data.deck.get(key) else {
            return ActiveExercise::Read;
        };
        match stage {
            LearningStage::Read => ActiveExercise::Read,
            LearningStage::ClozeLight => ActiveExercise::Cloze(ClozeExercise::light(&item.text)),
            LearningStage::ClozeHeavy => ActiveExercise::Cloze(ClozeExercise::heavy(&item.text)),
            LearningStage::PhraseOrder => {
                ActiveExercise::PhraseOrder(PhraseOrderExercise::new(&item.text))
            }
            LearningStage::FirstLetters => ActiveExercise::FirstLetter(
                FirstLetterExercise::with_language(&item.text, &item.key.language),
            ),
            LearningStage::ReferenceQuiz => ActiveExercise::ReferenceQuiz(
                ReferenceQuizExercise::new(item, &self.memorize_data.deck.items),
            ),
        }
    }

    pub fn practice_select_stage(&mut self, ui_stage: PracticeStage) {
        let target_stage = match ui_stage {
            PracticeStage::Read => LearningStage::Read,
            PracticeStage::Cloze => LearningStage::ClozeLight,
            PracticeStage::PhraseOrder => LearningStage::PhraseOrder,
            PracticeStage::FirstLetter => LearningStage::FirstLetters,
            PracticeStage::ReferenceQuiz => LearningStage::ReferenceQuiz,
        };
        let Some(session) = self.active_practice.as_ref().map(|p| p.session.clone()) else {
            return;
        };
        let exercise = self.build_exercise_for_current(&session, target_stage);
        if let Some(practice) = &mut self.active_practice {
            practice.stage = target_stage;
            practice.exercise = exercise;
            practice.last_input_error = false;
        }
    }

    pub fn practice_advance_stage_or_rate(&mut self) {
        let Some(practice) = &mut self.active_practice else {
            return;
        };
        let ui_stage = learning_to_practice_stage(practice.stage);
        if !practice.completed_stages.contains(&ui_stage) {
            practice.completed_stages.push(ui_stage);
        }

        // Record accuracy sample if exercise produced one
        let suggested = match &practice.exercise {
            ActiveExercise::Cloze(ex) => {
                let s = ex.score();
                practice.accuracy_sum += s;
                practice.accuracy_count += 1;
                ReviewRating::from_accuracy(s)
            }
            ActiveExercise::FirstLetter(ex) => {
                let a = ex.accuracy();
                practice.accuracy_sum += a;
                practice.accuracy_count += 1;
                ReviewRating::from_accuracy(a)
            }
            ActiveExercise::PhraseOrder(ex) => {
                let a = if ex.mistakes == 0 { 1.0 } else { 0.7 };
                practice.accuracy_sum += a;
                practice.accuracy_count += 1;
                ReviewRating::from_accuracy(a)
            }
            ActiveExercise::ReferenceQuiz(ex) => {
                let a = ex.score();
                practice.accuracy_sum += a;
                practice.accuracy_count += 1;
                ReviewRating::from_accuracy(a)
            }
            _ => ReviewRating::Good,
        };

        // Transition straight to rating prompt after completing the current stage
        let prev_mastery = practice
            .session
            .current()
            .and_then(|k| self.memorize_data.deck.get(k))
            .map(|i| i.review.mastery_score)
            .unwrap_or(0.0);

        practice.exercise = ActiveExercise::Rating {
            previous_mastery: prev_mastery,
            suggested_rating: suggested,
        };
        practice.last_input_error = false;
    }

    pub fn practice_handle_first_letter_char(&mut self, ch: char) -> bool {
        let Some(practice) = &mut self.active_practice else {
            return false;
        };
        let ActiveExercise::FirstLetter(ex) = &mut practice.exercise else {
            return false;
        };
        match ex.handle_char(ch) {
            FirstLetterOutcome::Matched => {
                practice.last_input_error = false;
                true
            }
            FirstLetterOutcome::Missed => {
                practice.last_input_error = true;
                true
            }
            FirstLetterOutcome::Completed => {
                practice.last_input_error = false;
                self.practice_advance_stage_or_rate();
                true
            }
            FirstLetterOutcome::Ignored => false,
        }
    }

    pub fn practice_rate_current(&mut self, rating: Sm2Rating) {
        let engine_rating = match rating {
            Sm2Rating::Again => ReviewRating::Again,
            Sm2Rating::Hard => ReviewRating::Hard,
            Sm2Rating::Good => ReviewRating::Good,
            Sm2Rating::Easy => ReviewRating::Easy,
        };

        let now = Utc::now();
        let outcome = {
            let Some(practice) = &mut self.active_practice else {
                return;
            };
            practice.session.record_review(
                &mut self.memorize_data.deck.items,
                engine_rating,
                now,
                &mut self.memorize_data.streak,
            )
        };
        let _ = self.memorize_store.save(&self.memorize_data);

        match outcome {
            ReviewOutcome::Next(_) => {
                let (session, next_stage) = {
                    let Some(p) = &self.active_practice else {
                        return;
                    };
                    let st = p
                        .session
                        .current()
                        .and_then(|k| self.memorize_data.deck.get(k))
                        .map(|i| i.review.current_stage)
                        .unwrap_or(LearningStage::Read);
                    (p.session.clone(), st)
                };
                let exercise = self.build_exercise_for_current(&session, next_stage);
                if let Some(p) = &mut self.active_practice {
                    p.stage = next_stage;
                    p.completed_stages = completed_stages_before(next_stage);
                    p.exercise = exercise;
                    p.last_input_error = false;
                }
            }
            ReviewOutcome::DailyComplete { reviewed, streak } => {
                if let Some(p) = &mut self.active_practice {
                    let avg = if p.accuracy_count > 0 {
                        (p.accuracy_sum / p.accuracy_count as f32) * 100.0
                    } else {
                        100.0
                    };
                    let delta = p.session.mastery_delta * 100.0;
                    p.exercise = ActiveExercise::Complete {
                        was_daily: true,
                        items_reviewed: reviewed,
                        avg_accuracy_pct: avg,
                        mastery_delta_pct: delta,
                        streak_days: streak,
                    };
                }
            }
            ReviewOutcome::FreeplayComplete { .. } | ReviewOutcome::NoActiveItem => {
                let streak = self.memorize_data.streak.current;
                if let Some(p) = &mut self.active_practice {
                    let avg = if p.accuracy_count > 0 {
                        (p.accuracy_sum / p.accuracy_count as f32) * 100.0
                    } else {
                        100.0
                    };
                    let delta = p.session.mastery_delta * 100.0;
                    p.exercise = ActiveExercise::Complete {
                        was_daily: false,
                        items_reviewed: p.session.reviewed.len(),
                        avg_accuracy_pct: avg,
                        mastery_delta_pct: delta,
                        streak_days: streak,
                    };
                }
            }
        }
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

fn completed_stages_before(stage: LearningStage) -> Vec<PracticeStage> {
    let target = learning_to_practice_stage(stage).index();
    PracticeStage::ALL
        .into_iter()
        .filter(|s| s.index() < target)
        .collect()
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
}
