use crate::bible_api::bundled;
use crate::memorize::{
    FreeplayFilter, SessionMode, builtin_prayers,
    stages::{ClozeSegment, QuizDirection, TokenKind},
};
use crate::models::{AppTab, LanguageCode, PassageRef};
use crate::state::{ActiveExercise, AppState, learning_to_practice_stage};
use crate::ui::animation::AnimatedValue;
use crate::ui::commentary_panel::{
    COMMENTARY_PANEL_OPEN_WIDTH, CommentaryCardView, CommentaryPanelCallbacks, CommentaryPanelView,
    CommentarySourceItem, panel_width_animation, render_commentary_panel,
};
use crate::ui::header::render_header;
use crate::ui::library_modal::{
    LibraryModalCallbacks, LibraryModalView, TranslationItemView, TranslationStatus,
    render_library_modal,
};
use crate::ui::memorize_session::{
    ClozeStageView, ClozeTokenView, FirstLetterStageView, FirstLetterWordView,
    MemorizeSessionCallbacks, MemorizeSessionView, PhraseChipView, PhraseOrderStageView,
    PracticeMode, QuizChoiceView, RatingPromptView, ReadStageView, ReferenceQuizStageView,
    SessionCompleteView, SessionContentView, render_memorize_session,
};
use crate::ui::memorize_view::{
    DeckCardView, MemorizeDashboardCallbacks, MemorizeDashboardView, PrayerCatalogItemView,
    render_memorize_dashboard,
};
use crate::ui::reader::{render_reader, render_typography_popover};
use crate::ui::sidebar::{SIDEBAR_OPEN_WIDTH, render_sidebar};
use crate::ui::study_panels::{
    SearchModalProps, SearchResultItem, format_passage_ref, render_search_modal,
};
use chrono::Utc;
use gpui::{
    Context, FocusHandle, IntoElement, KeyDownEvent, ParentElement, Render, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;
use std::sync::Arc;

/// Root GPUI view for the Verbum Bible application.
pub struct BibleApp {
    pub state: AppState,
    focus_handle: FocusHandle,
    sidebar_anim: AnimatedValue,
    commentary_anim: AnimatedValue,
    session_progress_anim: AnimatedValue,
}

impl BibleApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        crate::ui::ornaments::init_png_ornaments(cx.svg_renderer());
        let state = AppState::new();
        let sidebar_anim = AnimatedValue::for_panel(if state.sidebar_open {
            SIDEBAR_OPEN_WIDTH
        } else {
            0.0
        });
        let commentary_anim = panel_width_animation(state.commentary_open);
        let session_progress_anim = AnimatedValue::for_progress(0.0);

        Self {
            state,
            focus_handle: cx.focus_handle(),
            sidebar_anim,
            commentary_anim,
            session_progress_anim,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.toggle_sidebar();
        self.sidebar_anim.set_target(if self.state.sidebar_open {
            SIDEBAR_OPEN_WIDTH
        } else {
            0.0
        });
        cx.notify();
    }

    /// Snaps all panel animations immediately to their current target state.
    pub fn snap_animations(&mut self) {
        self.sidebar_anim.snap(if self.state.sidebar_open {
            SIDEBAR_OPEN_WIDTH
        } else {
            0.0
        });
        self.commentary_anim.snap(if self.state.commentary_open {
            COMMENTARY_PANEL_OPEN_WIDTH
        } else {
            0.0
        });
    }

    pub fn toggle_commentary_panel(&mut self, cx: &mut Context<Self>) {
        self.state.commentary_open = !self.state.commentary_open;
        self.commentary_anim
            .set_target(if self.state.commentary_open {
                COMMENTARY_PANEL_OPEN_WIDTH
            } else {
                0.0
            });
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    pub fn open_commentary_for_selection(&mut self, cx: &mut Context<Self>) {
        self.state.commentary_open = true;
        self.commentary_anim.set_target(COMMENTARY_PANEL_OPEN_WIDTH);
        self.refresh_commentary_if_needed(cx);
        cx.notify();
    }

    pub fn refresh_commentary_if_needed(&mut self, cx: &mut Context<Self>) {
        // Strictly opt-in: never fetch commentary unless the user has enabled a source.
        let Some(source_id) = self.state.active_commentary_source_id.clone() else {
            self.state.loaded_commentary = None;
            self.state.commentary_loading = false;
            self.state.commentary_error = None;
            return;
        };
        let is_enabled = self
            .state
            .commentary_manager
            .lock()
            .ok()
            .and_then(|mgr| mgr.sources().get(&source_id).map(|s| s.enabled))
            .unwrap_or(false);
        if !is_enabled {
            self.state.loaded_commentary = None;
            self.state.commentary_loading = false;
            return;
        }
        let book_id = self.state.current.book_id.clone();
        let chapter = self.state.current.chapter;

        if let Some(loaded) = &self.state.loaded_commentary
            && loaded.source_id == source_id
            && loaded.book_id.eq_ignore_ascii_case(&book_id)
            && loaded.chapter == chapter
        {
            return;
        }

        // Instant check in local disk cache
        if let Ok(mgr) = self.state.commentary_manager.lock()
            && let Some(cached) = mgr.cached(&source_id, &book_id, chapter)
        {
            self.state.loaded_commentary = Some(cached);
            self.state.commentary_loading = false;
            self.state.commentary_error = None;
            return;
        }

        self.state.commentary_loading = true;
        self.state.commentary_error = None;
        let mgr = Arc::clone(&self.state.commentary_manager);

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let guard = mgr
                        .lock()
                        .map_err(|_| anyhow::anyhow!("commentary manager lock poisoned"))?;
                    guard.fetch_or_offline(&source_id, &book_id, chapter)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.state.commentary_loading = false;
                match result {
                    Ok(comm) => {
                        app.state.loaded_commentary = Some(comm);
                        app.state.commentary_error = None;
                    }
                    Err(err) => {
                        app.state.commentary_error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn navigate_and_fetch(&mut self, passage: PassageRef, cx: &mut Context<Self>) {
        let needs_fetch = self.state.navigate_to(passage);
        if needs_fetch {
            self.fetch_current_chapter_bg(cx);
        }
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    pub fn select_book_and_fetch(&mut self, book_id: &str, cx: &mut Context<Self>) {
        let needs_fetch = self.state.select_book(book_id);
        if needs_fetch {
            self.fetch_current_chapter_bg(cx);
        }
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    pub fn select_chapter_and_fetch(&mut self, book_id: &str, ch: u16, cx: &mut Context<Self>) {
        let needs_fetch = self.state.select_chapter(book_id, ch);
        if needs_fetch {
            self.fetch_current_chapter_bg(cx);
        }
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    pub fn go_prev_chapter(&mut self, cx: &mut Context<Self>) {
        if let Some(needs_fetch) = self.state.prev_chapter() {
            if needs_fetch {
                self.fetch_current_chapter_bg(cx);
            }
            if self.state.commentary_open {
                self.refresh_commentary_if_needed(cx);
            }
            cx.notify();
        }
    }

    pub fn go_next_chapter(&mut self, cx: &mut Context<Self>) {
        if let Some(needs_fetch) = self.state.next_chapter() {
            if needs_fetch {
                self.fetch_current_chapter_bg(cx);
            }
            if self.state.commentary_open {
                self.refresh_commentary_if_needed(cx);
            }
            cx.notify();
        }
    }

    fn fetch_current_chapter_bg(&mut self, cx: &mut Context<Self>) {
        let source = self.state.bible_repo.source();
        let tid = self.state.current_translation().id.clone();
        let book = self.state.current.book_id.clone();
        let ch = self.state.current.chapter;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { source.load_chapter(&tid, &book, ch) })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.state.chapter_loading = false;
                if let Ok(loaded) = res {
                    app.state.current_chapter_data = Some(loaded);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_library_modal(&mut self, cx: &mut Context<Self>) {
        self.state.library_open = true;
        self.state.library_query.clear();
        if self.state.catalog_translations.len() <= 6 && !self.state.library_refreshing {
            self.refresh_translation_catalog_bg(cx);
        }
        cx.notify();
    }

    pub fn refresh_translation_catalog_bg(&mut self, cx: &mut Context<Self>) {
        self.state.library_refreshing = true;
        self.state.library_status = Some("Fetching catalog from HelloAO…".into());
        let source = self.state.bible_repo.source();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { source.list_translations() })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.state.library_refreshing = false;
                match res {
                    Ok(list) => {
                        app.state.library_status =
                            Some(format!("{} translations available", list.len()));
                        app.state.catalog_translations = list;
                    }
                    Err(err) => {
                        app.state.library_status =
                            Some(format!("Offline — showing bundled/cached ({err})"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn switch_translation_bg(&mut self, translation_id: String, cx: &mut Context<Self>) {
        self.state.library_open = false;
        self.state.chapter_loading = true;
        let source = self.state.bible_repo.source();
        let book = self.state.current.book_id.clone();
        let ch = self.state.current.chapter;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let (info, books) = source.prepare_translation(&translation_id)?;
                    let loaded = source.load_chapter(&info.id, &book, ch).ok();
                    Ok::<_, anyhow::Error>((info, books, loaded))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.state.chapter_loading = false;
                match res {
                    Ok((info, books, maybe_ch)) => {
                        let label = format!(
                            "Switched to {} ({})",
                            info.name,
                            LanguageCode(info.language.clone()).badge()
                        );
                        app.state.bible_repo.apply_translation(info, books);
                        if let Some(c) = maybe_ch {
                            app.state.current_chapter_data = Some(c);
                        }
                        app.state.toast_message = Some(label);
                    }
                    Err(err) => {
                        app.state.toast_message = Some(format!("Could not switch: {err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_note_draft(&mut self, cx: &mut Context<Self>) {
        let body = self.state.note_draft.trim().to_string();
        if !body.is_empty() {
            let book_name = self
                .state
                .current_chapter()
                .map(|c| c.book_name.clone())
                .unwrap_or_else(|| self.state.current.book_id.clone());
            self.state
                .study
                .upsert_note(self.state.current.clone(), book_name, body);
            let _ = self.state.study.save();
            self.state.toast_message = Some("Saved study note".into());
        }
        self.state.note_editor_open = false;
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        // Cmd+K / Ctrl+K opens quick search
        if (mods.platform || mods.control) && key.eq_ignore_ascii_case("k") {
            self.state.search_open = !self.state.search_open;
            if self.state.search_open {
                self.state.search_query.clear();
            }
            cx.notify();
            return;
        }

        // Escape dismisses modals / editors
        if key == "escape" {
            if self.state.search_open {
                self.state.search_open = false;
            } else if self.state.library_open {
                self.state.library_open = false;
            } else if self.state.typography_popover_open {
                self.state.typography_popover_open = false;
            } else if self.state.note_editor_open {
                self.state.note_editor_open = false;
            } else if self.state.prayer_picker_open {
                self.state.prayer_picker_open = false;
            } else if self.state.current.verse.is_some() {
                self.state.select_verse(None, false);
            }
            cx.notify();
            return;
        }

        // Route typing to active text modal/editor
        if self.state.search_open {
            if key == "backspace" {
                self.state.search_query.pop();
                cx.notify();
            } else if key == "enter" {
                if let Some(p) = crate::study::parse_reference(&self.state.search_query) {
                    self.state.search_open = false;
                    self.navigate_and_fetch(p, cx);
                }
            } else if let Some(ch) = &event.keystroke.key_char
                && !mods.platform
                && !mods.control
            {
                self.state.search_query.push_str(ch);
                cx.notify();
            }
            return;
        }

        if self.state.library_open {
            if key == "backspace" {
                self.state.library_query.pop();
                cx.notify();
            } else if let Some(ch) = &event.keystroke.key_char
                && !mods.platform
                && !mods.control
            {
                self.state.library_query.push_str(ch);
                cx.notify();
            }
            return;
        }

        if self.state.note_editor_open {
            if key == "backspace" {
                self.state.note_draft.pop();
                cx.notify();
            } else if key == "enter" {
                self.save_note_draft(cx);
            } else if let Some(ch) = &event.keystroke.key_char
                && !mods.platform
                && !mods.control
            {
                self.state.note_draft.push_str(ch);
                cx.notify();
            }
            return;
        }

        // First-Letter Recall typing in active Memorize session
        if self.state.active_tab == AppTab::Memorize
            && let Some(ch_str) = &event.keystroke.key_char
            && !mods.platform
            && !mods.control
            && let Some(ch) = ch_str.chars().next()
            && self.state.practice_handle_first_letter_char(ch)
        {
            cx.notify();
        }
    }

    fn build_commentary_panel_view(&self, width_px: f32) -> CommentaryPanelView {
        let focused_reference = self.state.current.selected_range().map(|(s, e)| {
            let p = PassageRef::verse_range(
                &self.state.current.book_id,
                self.state.current.chapter,
                s,
                e,
            );
            let bname = self.state.current_chapter().map(|c| c.book_name.as_str());
            format_passage_ref(&p, bname)
        });

        let sources: Vec<CommentarySourceItem> = self
            .state
            .commentary_manager
            .lock()
            .map(|mgr| {
                mgr.sources()
                    .all()
                    .iter()
                    .map(|s| {
                        let (fallback_trad, fallback_sum) =
                            crate::commentary::config::default_theological_info(&s.id);
                        CommentarySourceItem {
                            id: s.id.clone(),
                            name: s.name.clone(),
                            short_name: s
                                .name
                                .split(" — ")
                                .next()
                                .unwrap_or(&s.name)
                                .to_string(),
                            enabled: s.enabled,
                            is_custom: s.provider
                                == crate::commentary::CommentaryProviderKind::CustomJsonUrl,
                            url_template: s.url_template.clone(),
                            tradition: if s.tradition.is_empty() {
                                fallback_trad.into()
                            } else {
                                s.tradition.clone()
                            },
                            theological_summary: if s.theological_summary.is_empty() {
                                fallback_sum.into()
                            } else {
                                s.theological_summary.clone()
                            },
                        }
                    })
                    .collect()
            })
            .unwrap_or_else(|_| CommentaryPanelView::default_sources());

        let cards: Vec<CommentaryCardView> = match &self.state.loaded_commentary {
            Some(comm) => {
                let matched = match self.state.current.selected_range() {
                    Some((s, e)) => comm.for_verse_range(s, e),
                    None => comm.sections.iter().collect(),
                };
                matched
                    .into_iter()
                    .map(|sec| CommentaryCardView {
                        verse_range: sec.verse_badge().unwrap_or_else(|| "Overview".into()),
                        heading: sec.heading.clone(),
                        paragraphs: sec.paragraphs.clone(),
                        source_label: comm.attribution.clone(),
                        source_url_label: comm.source_url.clone(),
                    })
                    .collect()
            }
            None => Vec::new(),
        };

        CommentaryPanelView {
            width_px,
            focused_reference,
            active_source_id: self
                .state
                .active_commentary_source_id
                .clone()
                .unwrap_or_default(),
            sources,
            settings_open: self.state.commentary_settings_open,
            expanded_info_source_id: self.state.expanded_commentary_info_id.clone(),
            is_loading: self.state.commentary_loading,
            is_offline: self.state.commentary_error.is_some() && cards.is_empty(),
            status_message: self.state.commentary_error.clone(),
            cards,
            custom_url_template: Some(
                "https://enduringword.com/bible-commentary/{book}-{chapter}/".into(),
            ),
        }
    }

    fn build_library_modal_view(&self) -> LibraryModalView {
        let active_id = self.state.current_translation().id.clone();
        let bundled_ids: Vec<&str> = bundled::bundled_library()
            .iter()
            .map(|b| b.info.id.as_str())
            .collect();
        let cached_ids: Vec<String> = self
            .state
            .bible_repo
            .source()
            .cache()
            .map(|c| c.cached_translations())
            .unwrap_or_default();

        let translations = self
            .state
            .catalog_translations
            .iter()
            .map(|info| {
                let status = if bundled_ids.iter().any(|b| b.eq_ignore_ascii_case(&info.id)) {
                    TranslationStatus::Bundled
                } else if cached_ids.iter().any(|c| c.eq_ignore_ascii_case(&info.id)) {
                    TranslationStatus::Cached
                } else {
                    TranslationStatus::Download
                };
                TranslationItemView::from_info(
                    info,
                    status,
                    info.id.eq_ignore_ascii_case(&active_id),
                )
            })
            .collect();

        LibraryModalView {
            is_open: self.state.library_open,
            active_filter: self.state.library_filter,
            search_query: self.state.library_query.clone(),
            translations,
            is_refreshing: self.state.library_refreshing,
            status_message: self.state.library_status.clone(),
        }
    }

    fn build_memorize_dashboard_view(&self) -> MemorizeDashboardView {
        let now = Utc::now();
        let deck = &self.state.memorize_data.deck;
        let daily_due_count = deck.due_count(now);
        let overall_mastery = deck.overall_retention();

        let deck_items = deck
            .items
            .iter()
            .map(|item| DeckCardView {
                id: item.key.storage_id(),
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                language_badge: item.key.language.badge(),
                kind_label: item.key.kind.label().into(),
                stage_label: learning_to_practice_stage(item.review.current_stage)
                    .short_label()
                    .into(),
                mastery: item.review.mastery_score,
                is_due: item.is_due(now),
            })
            .collect();

        let prayer_catalog = builtin_prayers()
            .iter()
            .map(|p| {
                let lang = LanguageCode(p.language.to_string());
                let key = crate::memorize::MemoryItemKey::prayer(p.id, lang.clone());
                let preview: String = p.text.chars().take(90).collect();
                PrayerCatalogItemView {
                    id: format!("{}::{}", p.id, p.language),
                    title: p.title.into(),
                    language_badge: lang.badge(),
                    preview: format!("{preview}…"),
                    already_in_deck: deck.contains(&key),
                }
            })
            .collect();

        MemorizeDashboardView {
            daily_due_count,
            daily_completed_count: 0,
            streak_days: self.state.memorize_data.streak.current,
            overall_mastery,
            deck_items,
            active_filter: self.state.memorize_filter,
            prayer_catalog,
            prayer_picker_open: self.state.prayer_picker_open,
            prayer_picker_language: self.state.prayer_picker_language.clone(),
        }
    }

    fn build_memorize_session_view(&self, progress: f32) -> Option<MemorizeSessionView> {
        let practice = self.state.active_practice.as_ref()?;
        let (done, total_opt) = practice.session.progress();
        let mode = match practice.session.mode {
            SessionMode::DailyInterleaved => PracticeMode::DailyInterleaved {
                current_index: (done + 1).min(total_opt.unwrap_or(1).max(1)),
                total_items: total_opt.unwrap_or(1).max(1),
            },
            SessionMode::Freeplay => PracticeMode::Freeplay,
        };

        let current_item = practice
            .session
            .current()
            .and_then(|k| self.state.memorize_data.deck.get(k));

        let item_title = current_item
            .map(|i| i.title.clone())
            .unwrap_or_else(|| "Session".into());
        let language_badge = current_item
            .map(|i| i.key.language.badge())
            .unwrap_or_else(|| "EN".into());

        let content = match &practice.exercise {
            ActiveExercise::Read => {
                let item = current_item?;
                SessionContentView::Read(ReadStageView {
                    text: item.text.clone(),
                    reference_or_source: item.title.clone(),
                    translation_label: (!item.subtitle.is_empty()).then(|| item.subtitle.clone()),
                })
            }
            ActiveExercise::Cloze(ex) => {
                let mut tokens = Vec::new();
                for (i, seg) in ex.segments().into_iter().enumerate() {
                    match seg {
                        ClozeSegment::Text(t) => tokens.push(ClozeTokenView {
                            index: i,
                            text: t,
                            is_blank: false,
                            is_revealed: true,
                            is_correct: None,
                        }),
                        ClozeSegment::Blank {
                            blank_index,
                            shown,
                            len,
                        } => {
                            let blank = &ex.blanks[blank_index];
                            tokens.push(ClozeTokenView {
                                index: blank_index,
                                text: shown.unwrap_or_else(|| "_".repeat(len.max(3))),
                                is_blank: true,
                                is_revealed: blank.is_resolved(),
                                is_correct: blank.correct,
                            });
                        }
                    }
                }
                let revealed_count = ex.blanks.iter().filter(|b| b.is_resolved()).count();
                SessionContentView::Cloze(ClozeStageView {
                    tokens,
                    revealed_count,
                    total_blanks: ex.blanks.len(),
                    all_revealed: ex.is_complete(),
                })
            }
            ActiveExercise::PhraseOrder(ex) => {
                let assembled_phrases = ex
                    .selected
                    .iter()
                    .map(|&idx| PhraseChipView {
                        id: idx,
                        text: ex.phrases[idx].clone(),
                        is_placed: true,
                    })
                    .collect();
                let available_phrases = ex
                    .chips()
                    .into_iter()
                    .map(|(idx, text, used)| PhraseChipView {
                        id: idx,
                        text: text.to_string(),
                        is_placed: used,
                    })
                    .collect();
                let is_complete = ex.is_complete();
                let is_correct = is_complete.then(|| {
                    ex.selected
                        .iter()
                        .enumerate()
                        .all(|(pos, &i)| ex.phrases[i] == ex.phrases[pos])
                });
                SessionContentView::PhraseOrder(PhraseOrderStageView {
                    assembled_phrases,
                    available_phrases,
                    is_complete,
                    is_correct,
                })
            }
            ActiveExercise::FirstLetter(ex) => {
                let mut words = Vec::new();
                let mut pending_leading = String::new();
                let mut word_idx = 0;

                for seg in ex.segments() {
                    match seg.kind {
                        TokenKind::Word => {
                            words.push(FirstLetterWordView {
                                index: word_idx,
                                word: seg.text,
                                leading_punct: std::mem::take(&mut pending_leading),
                                trailing_punct: String::new(),
                                is_revealed: seg.revealed,
                                is_current: seg.is_current,
                                was_peeked: false,
                            });
                            word_idx += 1;
                        }
                        TokenKind::Punct => {
                            if let Some(last) = words.last_mut() {
                                last.trailing_punct.push_str(&seg.text);
                            } else {
                                pending_leading.push_str(&seg.text);
                            }
                        }
                        TokenKind::Space => {}
                    }
                }

                SessionContentView::FirstLetter(FirstLetterStageView {
                    words,
                    accuracy_pct: ex.accuracy() * 100.0,
                    mistakes: ex.mistakes as usize,
                    last_input_error: practice.last_input_error,
                    is_complete: ex.is_complete(),
                })
            }
            ActiveExercise::ReferenceQuiz(ex) => {
                let q = ex.current_question().or_else(|| ex.questions.last())?;
                let prompt_label = match q.direction {
                    QuizDirection::TextToReference => "Which passage or prayer is this?".into(),
                    QuizDirection::ReferenceToOpening => "How does this passage begin?".into(),
                };
                let choices = q
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(idx, label)| QuizChoiceView {
                        index: idx,
                        label: label.clone(),
                        is_selected: q.answered == Some(idx),
                        is_correct: idx == q.correct_index,
                    })
                    .collect();
                SessionContentView::ReferenceQuiz(ReferenceQuizStageView {
                    prompt_label,
                    prompt_text: q.prompt.clone(),
                    choices,
                    answered: q.answered.is_some(),
                    selected_is_correct: q.answered.map(|a| a == q.correct_index),
                })
            }
            ActiveExercise::Rating {
                previous_mastery, ..
            } => SessionContentView::Rating(RatingPromptView {
                item_title: item_title.clone(),
                language_badge: language_badge.clone(),
                previous_mastery: *previous_mastery,
                new_mastery: (*previous_mastery + 0.12).min(1.0),
                interval_hints: [
                    "< 10m".into(),
                    "1d".into(),
                    "3d".into(),
                    "6d".into(),
                ],
            }),
            ActiveExercise::Complete {
                was_daily,
                items_reviewed,
                avg_accuracy_pct,
                mastery_delta_pct,
                streak_days,
            } => SessionContentView::Complete(SessionCompleteView {
                was_daily_session: *was_daily,
                items_reviewed: *items_reviewed,
                average_accuracy_pct: *avg_accuracy_pct,
                mastery_delta_pct: *mastery_delta_pct,
                streak_days: *streak_days,
            }),
        };

        Some(MemorizeSessionView {
            mode,
            progress,
            item_title,
            language_badge,
            active_stage: learning_to_practice_stage(practice.stage),
            completed_stages: practice.completed_stages.clone(),
            content,
        })
    }
}

impl Render for BibleApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let entity = cx.entity().clone();

        // Step frame-timed animations (0% CPU when settled)
        let sidebar_width = self.sidebar_anim.sample(window);
        let commentary_width = self.commentary_anim.sample(window);
        let target_progress = self
            .state
            .active_practice
            .as_ref()
            .map(|p| p.session.progress_fraction())
            .unwrap_or(0.0);
        self.session_progress_anim.set_target(target_progress);
        let session_progress = self.session_progress_anim.sample(window);

        let main_body = match self.state.active_tab {
            AppTab::Read => {
                let comm_view = self.build_commentary_panel_view(commentary_width);
                let e_close = entity.clone();
                let e_settings = entity.clone();
                let e_select = entity.clone();
                let e_toggle = entity.clone();
                let e_info = entity.clone();
                let e_retry = entity.clone();

                let comm_cbs = CommentaryPanelCallbacks {
                    on_close: Some(Rc::new(move |_w, cx| {
                        e_close.update(cx, |app, cx| app.toggle_commentary_panel(cx));
                    })),
                    on_toggle_settings: Some(Rc::new(move |_w, cx| {
                        e_settings.update(cx, |app, cx| {
                            app.state.commentary_settings_open =
                                !app.state.commentary_settings_open;
                            cx.notify();
                        });
                    })),
                    on_select_source: Some(Rc::new(move |id, _w, cx| {
                        e_select.update(cx, |app, cx| {
                            app.state.active_commentary_source_id = Some(id);
                            app.state.loaded_commentary = None;
                            app.refresh_commentary_if_needed(cx);
                            cx.notify();
                        });
                    })),
                    on_toggle_source_enabled: Some(Rc::new(move |id, _w, cx| {
                        e_toggle.update(cx, |app, cx| {
                            let mut now_enabled = false;
                            let mut next_default = None;
                            if let Ok(mut mgr) = app.state.commentary_manager.lock() {
                                if let Ok(enabled) = mgr.toggle_source(&id) {
                                    now_enabled = enabled;
                                }
                                next_default = mgr.default_source().map(|s| s.id.clone());
                            }
                            if now_enabled {
                                app.state.active_commentary_source_id = Some(id);
                                app.state.loaded_commentary = None;
                                app.refresh_commentary_if_needed(cx);
                            } else if app.state.active_commentary_source_id.as_deref()
                                == Some(id.as_str())
                            {
                                app.state.active_commentary_source_id = next_default;
                                app.state.loaded_commentary = None;
                                app.refresh_commentary_if_needed(cx);
                            }
                            cx.notify();
                        });
                    })),
                    on_toggle_source_info: Some(Rc::new(move |id, _w, cx| {
                        e_info.update(cx, |app, cx| {
                            if app.state.expanded_commentary_info_id.as_deref() == Some(id.as_str())
                            {
                                app.state.expanded_commentary_info_id = None;
                            } else {
                                app.state.expanded_commentary_info_id = Some(id);
                            }
                            cx.notify();
                        });
                    })),
                    on_retry: Some(Rc::new(move |_w, cx| {
                        e_retry.update(cx, |app, cx| {
                            app.state.loaded_commentary = None;
                            app.refresh_commentary_if_needed(cx);
                            cx.notify();
                        });
                    })),
                };

                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .child(render_sidebar(&self.state, sidebar_width, cx))
                    .child(render_reader(&self.state, cx))
                    .child(render_commentary_panel(&comm_view, theme, &comm_cbs))
                    .into_any_element()
            }
            AppTab::Memorize => {
                if let Some(session_view) = self.build_memorize_session_view(session_progress) {
                    let e_exit = entity.clone();
                    let e_stage = entity.clone();
                    let e_next = entity.clone();
                    let e_cloze = entity.clone();
                    let e_reveal = entity.clone();
                    let e_phrase = entity.clone();
                    let e_undo = entity.clone();
                    let e_reset = entity.clone();
                    let e_peek = entity.clone();
                    let e_quiz = entity.clone();
                    let e_rate = entity.clone();
                    let e_freeplay = entity.clone();
                    let e_dash = entity.clone();

                    let cbs = MemorizeSessionCallbacks {
                        on_exit: Some(Rc::new(move |_w, cx| {
                            e_exit.update(cx, |app, cx| {
                                app.state.active_practice = None;
                                cx.notify();
                            });
                        })),
                        on_select_stage: Some(Rc::new(move |st, _w, cx| {
                            e_stage.update(cx, |app, cx| {
                                app.state.practice_select_stage(st);
                                cx.notify();
                            });
                        })),
                        on_next_stage: Some(Rc::new(move |_w, cx| {
                            e_next.update(cx, |app, cx| {
                                app.state.practice_advance_stage_or_rate();
                                cx.notify();
                            });
                        })),
                        on_cloze_click_blank: Some(Rc::new(move |idx, _w, cx| {
                            e_cloze.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::Cloze(ex) = &mut p.exercise
                                {
                                    ex.reveal(idx);
                                    cx.notify();
                                }
                            });
                        })),
                        on_cloze_reveal_all: Some(Rc::new(move |_w, cx| {
                            e_reveal.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::Cloze(ex) = &mut p.exercise
                                {
                                    ex.reveal_all();
                                    cx.notify();
                                }
                            });
                        })),
                        on_phrase_select: Some(Rc::new(move |idx, _w, cx| {
                            e_phrase.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::PhraseOrder(ex) = &mut p.exercise
                                {
                                    ex.select(idx);
                                    if ex.is_complete() {
                                        ex.validate();
                                    }
                                    cx.notify();
                                }
                            });
                        })),
                        on_phrase_undo: Some(Rc::new(move |_w, cx| {
                            e_undo.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::PhraseOrder(ex) = &mut p.exercise
                                {
                                    ex.undo();
                                    cx.notify();
                                }
                            });
                        })),
                        on_phrase_reset: Some(Rc::new(move |_w, cx| {
                            e_reset.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::PhraseOrder(ex) = &mut p.exercise
                                {
                                    ex.reset();
                                    cx.notify();
                                }
                            });
                        })),
                        on_first_letter_peek: Some(Rc::new(move |_w, cx| {
                            e_peek.update(cx, |app, cx| {
                                if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::FirstLetter(ex) = &mut p.exercise
                                    && let Some(word) = ex.peek_current_word()
                                    && let Some(ch) = word.chars().next()
                                {
                                    let _ = app.state.practice_handle_first_letter_char(ch);
                                    cx.notify();
                                }
                            });
                        })),
                        on_quiz_select_choice: Some(Rc::new(move |choice_idx, _w, cx| {
                            e_quiz.update(cx, |app, cx| {
                                let advance = if let Some(p) = &mut app.state.active_practice
                                    && let ActiveExercise::ReferenceQuiz(ex) = &mut p.exercise
                                {
                                    ex.answer(choice_idx);
                                    ex.is_complete()
                                } else {
                                    false
                                };
                                if advance {
                                    app.state.practice_advance_stage_or_rate();
                                }
                                cx.notify();
                            });
                        })),
                        on_rate_item: Some(Rc::new(move |rating, _w, cx| {
                            e_rate.update(cx, |app, cx| {
                                app.state.practice_rate_current(rating);
                                cx.notify();
                            });
                        })),
                        on_continue_freeplay: Some(Rc::new(move |_w, cx| {
                            e_freeplay.update(cx, |app, cx| {
                                app.state.start_freeplay_session(FreeplayFilter::all());
                                cx.notify();
                            });
                        })),
                        on_return_dashboard: Some(Rc::new(move |_w, cx| {
                            e_dash.update(cx, |app, cx| {
                                app.state.active_practice = None;
                                cx.notify();
                            });
                        })),
                    };

                    render_memorize_session(&session_view, theme, &cbs).into_any_element()
                } else {
                    let dash_view = self.build_memorize_dashboard_view();
                    let e_daily = entity.clone();
                    let e_fp = entity.clone();
                    let e_flt = entity.clone();
                    let e_prac = entity.clone();
                    let e_rem = entity.clone();
                    let e_pick = entity.clone();
                    let e_plang = entity.clone();
                    let e_padd = entity.clone();

                    let cbs = MemorizeDashboardCallbacks::new()
                        .on_start_daily(move |_w, cx| {
                            e_daily.update(cx, |app, cx| {
                                app.state.start_daily_memorize_session();
                                cx.notify();
                            });
                        })
                        .on_start_freeplay(move |_w, cx| {
                            e_fp.update(cx, |app, cx| {
                                app.state.start_freeplay_session(FreeplayFilter::all());
                                cx.notify();
                            });
                        })
                        .on_select_filter(move |f, _w, cx| {
                            e_flt.update(cx, |app, cx| {
                                app.state.memorize_filter = f;
                                cx.notify();
                            });
                        })
                        .on_practice_item(move |id, _w, cx| {
                            e_prac.update(cx, |app, cx| {
                                app.state.start_practice_single_item(&id);
                                cx.notify();
                            });
                        })
                        .on_remove_item(move |id, _w, cx| {
                            e_rem.update(cx, |app, cx| {
                                app.state.remove_memorize_item_by_storage_id(&id);
                                cx.notify();
                            });
                        })
                        .on_toggle_prayer_picker(move |open, _w, cx| {
                            e_pick.update(cx, |app, cx| {
                                app.state.prayer_picker_open = open;
                                cx.notify();
                            });
                        })
                        .on_filter_prayer_language(move |lang, _w, cx| {
                            e_plang.update(cx, |app, cx| {
                                app.state.prayer_picker_language = lang;
                                cx.notify();
                            });
                        })
                        .on_add_prayer(move |id, _w, cx| {
                            e_padd.update(cx, |app, cx| {
                                app.state.add_builtin_prayer_by_catalog_id(&id);
                                cx.notify();
                            });
                        });

                    render_memorize_dashboard(&dash_view, theme, &cbs).into_any_element()
                }
            }
        };

        // Library Modal overlay
        let lib_view = self.build_library_modal_view();
        let e_lclose = entity.clone();
        let e_lflt = entity.clone();
        let e_lclr = entity.clone();
        let e_lsel = entity.clone();
        let e_lref = entity.clone();
        let lib_cbs = LibraryModalCallbacks {
            on_close: Some(Rc::new(move |_w, cx| {
                e_lclose.update(cx, |app, cx| {
                    app.state.library_open = false;
                    cx.notify();
                });
            })),
            on_select_filter: Some(Rc::new(move |f, _w, cx| {
                e_lflt.update(cx, |app, cx| {
                    app.state.library_filter = f;
                    cx.notify();
                });
            })),
            on_clear_search: Some(Rc::new(move |_w, cx| {
                e_lclr.update(cx, |app, cx| {
                    app.state.library_query.clear();
                    cx.notify();
                });
            })),
            on_select_translation: Some(Rc::new(move |tid, _w, cx| {
                e_lsel.update(cx, |app, cx| {
                    app.switch_translation_bg(tid, cx);
                });
            })),
            on_refresh_catalog: Some(Rc::new(move |_w, cx| {
                e_lref.update(cx, |app, cx| {
                    app.refresh_translation_catalog_bg(cx);
                });
            })),
        };

        // Search Modal overlay
        let search_results: Vec<SearchResultItem> = if self.state.search_open
            && self.state.search_query.trim().len() >= 2
        {
            self.state
                .bible_repo
                .search_text(&self.state.search_query)
                .into_iter()
                .take(12)
                .map(|hit| SearchResultItem {
                    passage: PassageRef::verse(hit.book_id.clone(), hit.chapter, hit.verse),
                    reference_label: format!("{} {}:{}", hit.book_name, hit.chapter, hit.verse),
                    snippet: hit.text,
                })
                .collect()
        } else {
            Vec::new()
        };

        let search_overlay = self.state.search_open.then(|| {
            let e_jump = entity.clone();
            let e_clear = entity.clone();
            let e_close = entity.clone();
            render_search_modal(SearchModalProps {
                theme,
                query: &self.state.search_query,
                results: &search_results,
                recent: &self.state.study.history,
                on_jump_passage: Some(Rc::new(move |passage, _w, cx| {
                    e_jump.update(cx, |app, cx| {
                        app.state.search_open = false;
                        app.navigate_and_fetch(passage, cx);
                    });
                })),
                on_clear_query: Some(Rc::new(move |_w, cx| {
                    e_clear.update(cx, |app, cx| {
                        app.state.search_query.clear();
                        cx.notify();
                    });
                })),
                on_close: Some(Rc::new(move |_w, cx| {
                    e_close.update(cx, |app, cx| {
                        app.state.search_open = false;
                        cx.notify();
                    });
                })),
            })
        });

        let toast = self.state.toast_message.clone();

        div()
            .id("bible-app-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .text_color(theme.text_primary)
            .child(render_header(&self.state, cx))
            .child(main_body)
            .child(render_library_modal(&lib_view, theme, &lib_cbs))
            .when(self.state.typography_popover_open, |d| {
                d.child(render_typography_popover(&self.state, cx))
            })
            .when_some(search_overlay, |d, modal| d.child(modal))
            .when_some(toast, |d, msg| {
                d.child(
                    div()
                        .id("toast-banner")
                        .absolute()
                        .bottom(px(18.0))
                        .right(px(20.0))
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.accent)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _e, _w, cx| {
                            app.state.toast_message = None;
                            cx.notify();
                        }))
                        .child(msg),
                )
            })
    }
}
