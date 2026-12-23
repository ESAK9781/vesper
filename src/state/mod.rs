use crate::bible_api::{DynamicBibleRepository, SourceConfig, bundled};
use crate::commentary::{ChapterCommentary, CommentaryManager};
use crate::data::BibleRepository;
use crate::memorize::{
    ActiveSession, ClozeExercise, FirstLetterExercise, FirstLetterOutcome, FreeplayFilter,
    DeckError, LearningStage, MemorizeData, MemorizeStore, MemoryItemKey, PhraseOrderExercise,
    ReferenceQuizExercise, ReviewOutcome, ReviewRating, add_prayer_to_deck, add_verse_to_deck,
    builtin_prayers, normalize_language,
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
    /// Set when the selection was made in one of them. `current` then has the
    /// verses beside it.
    pub side_pick: Option<SidePick>,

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

    // Translation catalog
    pub catalog_translations: Vec<TranslationInfo>,
    pub library_refreshing: bool,
    pub library_status: Option<String>,

    // Commentary side panel (strictly opt-in; no source loaded until enabled in settings)
    pub commentary_manager: Arc<Mutex<CommentaryManager>>,
    pub commentary_open: bool,
    pub commentary_settings_open: bool,
    pub expanded_commentary_info_id: Option<String>,
    pub active_commentary_source_id: Option<String>,
    pub loaded_commentary: Option<ChapterCommentary>,
    pub commentary_loading: bool,
    pub commentary_error: Option<String>,

    // Memorization engine & UI state
    pub memorize_store: MemorizeStore,
    pub memorize_data: MemorizeData,
    pub memorize_filter: MemorizeFilter,
    pub prayer_picker_open: bool,
    pub prayer_picker_language: Option<String>,
    pub active_practice: Option<ActivePracticeState>,

    // Subtle status / confirmation banner
    pub toast_message: Option<String>,
}

impl AppState {
    pub fn new() -> Self {
        let bible_repo = DynamicBibleRepository::new(SourceConfig::default());
        let prefs = Prefs::load();
        let current = prefs
            .passage
            .clone()
            .map(|p| PassageRef::chapter(p.book_id, p.chapter))
            .unwrap_or_else(|| PassageRef::chapter("GEN", 1));

        let catalog_translations = bundled::bundled_library()
            .iter()
            .map(|t| t.info.clone())
            .collect();

        let study = StudyStore::load().unwrap_or_default();

        let commentary_mgr = CommentaryManager::load_default();
        let active_commentary_source_id = commentary_mgr
            .default_source()
            .map(|s| s.id.clone());

        let memorize_store = MemorizeStore::open_default();
        let memorize_data = memorize_store.load().unwrap_or_default();

        Self {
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
            side_pick: None,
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
            catalog_translations,
            library_refreshing: false,
            library_status: None,
            commentary_manager: Arc::new(Mutex::new(commentary_mgr)),
            commentary_open: false,
            commentary_settings_open: false,
            expanded_commentary_info_id: None,
            active_commentary_source_id,
            loaded_commentary: None,
            commentary_loading: false,
            commentary_error: None,
            memorize_store,
            memorize_data,
            memorize_filter: MemorizeFilter::All,
            prayer_picker_open: false,
            prayer_picker_language: None,
            active_practice: None,
            toast_message: None,
        }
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
            // Readings of the office are a detour, not the reader's place.
            passage: Some(self.resume_passage.clone().unwrap_or_else(|| self.current.clone())),
        }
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
            translation: self.current_translation(),
            chapter: self.current_chapter()?,
            passage: &self.current,
        })
    }

    fn picked_key(&self) -> Option<MemoryItemKey> {
        let picked = self.picked()?;
        let language = LanguageCode(picked.translation.language.clone());
        Some(MemoryItemKey::verse(picked.passage, language).in_edition(&picked.translation.code))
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

    pub fn add_builtin_prayer_by_catalog_id(&mut self, catalog_id: &str) {
        // catalog_id format: "<prayer_id>::<lang>"
        let Some((prayer_id, lang_str)) = catalog_id.split_once("::") else {
            return;
        };
        let lang = LanguageCode(lang_str.to_string());
        match add_prayer_to_deck(&mut self.memorize_data.deck, prayer_id, &lang, Utc::now()) {
            Ok(_) => {
                let _ = self.memorize_store.save(&self.memorize_data);
                let title = builtin_prayers()
                    .iter()
                    .find(|p| p.id == prayer_id && p.language == lang_str)
                    .map(|p| p.title)
                    .unwrap_or(prayer_id);
                self.toast_message = Some(format!("Added {title} ({}) to deck", lang.badge()));
            }
            Err(err) => {
                self.toast_message = Some(err.to_string());
            }
        }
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
}
