use crate::bible_api::{DynamicBibleRepository, SourceConfig, bundled};
use crate::commentary::{ChapterCommentary, CommentaryManager};
use crate::data::BibleRepository;
use crate::memorize::{
    ActiveSession, ClozeExercise, FirstLetterExercise, FirstLetterOutcome, FreeplayFilter,
    LearningStage, MemorizeData, MemorizeStore, MemoryItemKey, PhraseOrderExercise,
    ReferenceQuizExercise, ReviewOutcome, ReviewRating, add_prayer_to_deck, add_verse_to_deck,
    builtin_prayers,
};
use crate::models::{AppTab, Book, Chapter, LanguageCode, PassageRef, TranslationInfo};
use crate::study::StudyStore;
use crate::theme::{Theme, ThemeMode, TypographySettings};
use crate::ui::library_modal::LanguageFilter;
use crate::ui::memorize_session::{PracticeStage, Sm2Rating};
use crate::ui::memorize_view::MemorizeFilter;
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
    pub current_chapter_data: Option<Chapter>,
    pub chapter_loading: bool,

    pub active_tab: AppTab,
    pub sidebar_open: bool,
    pub sidebar_tab: SidebarTab,
    pub expanded_book_id: Option<String>,

    pub theme_mode: ThemeMode,
    pub theme: Theme,
    pub typography: TypographySettings,
    pub typography_popover_open: bool,

    // Study tools (highlights, notes, bookmarks, history)
    pub study: StudyStore,
    pub note_editor_open: bool,
    pub note_draft: String,

    // Quick search modal
    pub search_open: bool,
    pub search_query: String,

    // Dynamic translation & material library modal
    pub library_open: bool,
    pub library_filter: LanguageFilter,
    pub library_query: String,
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
        let first_book = bible_repo
            .books()
            .first()
            .map(|b| b.id.clone())
            .unwrap_or_else(|| "GEN".into());

        let current = PassageRef::chapter(first_book.clone(), 1);
        let current_chapter_data = bible_repo.chapter(&current.book_id, current.chapter);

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
        let mut memorize_data = memorize_store.load().unwrap_or_default();
        if memorize_data.deck.is_empty() {
            let now = Utc::now();
            // Seed a calm, immediately demonstrable multilingual starter deck
            // (English + Latin Lord's Prayer as distinct items, plus John 1:1 EN)
            let _ = add_prayer_to_deck(
                &mut memorize_data.deck,
                "lords-prayer",
                &LanguageCode::english(),
                now,
            );
            let _ = add_prayer_to_deck(
                &mut memorize_data.deck,
                "lords-prayer",
                &LanguageCode::latin(),
                now,
            );
            let _ = add_verse_to_deck(
                &mut memorize_data.deck,
                &PassageRef::verse("JHN", 1, 1),
                "John 1:1",
                "BSB",
                &LanguageCode::english(),
                "In the beginning was the Word, and the Word was with God, and the Word was God.",
                now,
            );
            let _ = memorize_store.save(&memorize_data);
        }

        Self {
            bible_repo,
            current,
            current_chapter_data,
            chapter_loading: false,
            active_tab: AppTab::Read,
            sidebar_open: false,
            sidebar_tab: SidebarTab::Books,
            expanded_book_id: Some(first_book),
            theme_mode: ThemeMode::Light,
            theme: Theme::light(),
            typography: TypographySettings::default(),
            typography_popover_open: false,
            study,
            note_editor_open: false,
            note_draft: String::new(),
            search_open: false,
            search_query: String::new(),
            library_open: false,
            library_filter: LanguageFilter::All,
            library_query: String::new(),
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
        self.current_chapter_data.as_ref()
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

    pub fn navigate_to(&mut self, passage: PassageRef) -> bool {
        let normalized_book = passage.book_id.trim().to_uppercase();
        let chapter_num = self
            .bible_repo
            .book_by_id(&normalized_book)
            .map(|b| passage.chapter.clamp(1, b.chapter_count.max(1)))
            .unwrap_or_else(|| passage.chapter.max(1));

        let target = PassageRef {
            book_id: normalized_book.clone(),
            chapter: chapter_num,
            verse: passage.verse,
            verse_end: passage.verse_end,
        };

        let chapter_changed =
            self.current.book_id != target.book_id || self.current.chapter != target.chapter;

        self.current = target.clone();
        self.expanded_book_id = Some(normalized_book.clone());
        self.note_editor_open = false;
        self.active_tab = AppTab::Read;

        let book_name = self
            .bible_repo
            .book_by_id(&normalized_book)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| normalized_book.clone());
        self.study.record_history(target, book_name);
        let _ = self.study.save();

        if chapter_changed {
            self.loaded_commentary = None;
            self.commentary_error = None;
            // Try local/instant chapter load first
            let tid = self.bible_repo.translation().id.clone();
            if let Some(ch) = self.bible_repo.source().load_chapter_local(
                &tid,
                &self.current.book_id,
                self.current.chapter,
            ) {
                self.current_chapter_data = Some(ch);
                self.chapter_loading = false;
                return false; // no remote fetch needed
            }
            self.chapter_loading = true;
            return true; // caller should fetch chapter on background thread
        }
        false
    }

    pub fn select_book(&mut self, book_id: &str) -> bool {
        self.navigate_to(PassageRef::chapter(book_id, 1))
    }

    pub fn select_chapter(&mut self, book_id: &str, chapter: u16) -> bool {
        self.navigate_to(PassageRef::chapter(book_id, chapter))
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

    /// Navigate to the next chapter (or first chapter of the next book).
    /// Returns `Some(needs_network)` if navigation happened.
    pub fn next_chapter(&mut self) -> Option<bool> {
        let books = self.bible_repo.books();
        let idx = books
            .iter()
            .position(|b| b.id.eq_ignore_ascii_case(&self.current.book_id))?;

        if self.current.chapter < books[idx].chapter_count {
            let next_ref = PassageRef::chapter(books[idx].id.clone(), self.current.chapter + 1);
            return Some(self.navigate_to(next_ref));
        }

        if idx + 1 < books.len() {
            let next_ref = PassageRef::chapter(books[idx + 1].id.clone(), 1);
            return Some(self.navigate_to(next_ref));
        }

        None
    }

    /// Navigate to the previous chapter (or last chapter of the previous book).
    pub fn prev_chapter(&mut self) -> Option<bool> {
        let books = self.bible_repo.books();
        let idx = books
            .iter()
            .position(|b| b.id.eq_ignore_ascii_case(&self.current.book_id))?;

        if self.current.chapter > 1 {
            let prev_ref = PassageRef::chapter(books[idx].id.clone(), self.current.chapter - 1);
            return Some(self.navigate_to(prev_ref));
        }

        if idx > 0 {
            let prev_book = &books[idx - 1];
            let prev_ref = PassageRef::chapter(prev_book.id.clone(), prev_book.chapter_count.max(1));
            return Some(self.navigate_to(prev_ref));
        }

        None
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

    fn init_practice_from_session(&mut self, session: ActiveSession) {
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
    fn navigation_moves_between_books() {
        let mut state = AppState::new();
        assert_eq!(state.current.book_id, "GEN");
        assert!(state.prev_chapter().is_none());

        assert!(state.next_chapter().is_some());
        assert_eq!(state.current.chapter, 2);

        assert!(state.prev_chapter().is_some());
        assert_eq!(state.current.chapter, 1);
    }

    #[test]
    fn theme_cycles_across_light_dark_sepia() {
        let mut state = AppState::new();
        assert_eq!(state.theme_mode, ThemeMode::Light);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Sepia);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Dark);
        state.cycle_theme();
        assert_eq!(state.theme_mode, ThemeMode::Light);
    }
}
