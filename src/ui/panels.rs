//! Connects the commentary panel and the Memorize screens to the app.

use crate::commentary::CommentaryManager;
use crate::memorize::{
    FreeplayFilter, SessionMode, builtin_prayers,
    stages::{ClozeSegment, QuizDirection, TokenKind},
};
use crate::models::{LanguageCode, PassageRef};
use crate::state::{ActiveExercise, learning_to_practice_stage};
use crate::ui::BibleApp;
use crate::ui::commentary_panel::{
    CommentaryCardView, CommentaryPanelCallbacks, CommentaryPanelView, CommentarySourceItem,
    render_commentary_panel,
};
use crate::ui::kit::Layout;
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
use crate::ui::study_panels::format_passage_ref;
use chrono::Utc;
use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};
use std::rc::Rc;

impl BibleApp {
    fn build_commentary_panel_view(&self, width_px: f32, phone: bool) -> CommentaryPanelView {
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
                    .filter(|s| CommentaryManager::is_available(s))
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
            phone,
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

    /// The commentary, beside the text or, on a phone, over it.
    pub fn render_commentary(&self, width: f32, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let entity = cx.entity();
        let view = self.build_commentary_panel_view(if layout.phone { layout.width } else { width }, layout.phone);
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
        let panel = render_commentary_panel(&view, theme, &comm_cbs);
        if !layout.phone {
            return panel.into_any_element();
        }
        div()
            .id("commentary-page")
            .absolute()
            .inset_0()
            .occlude()
            .pt(layout.insets.top)
            .pb(layout.insets.bottom.max(px(0.0)))
            .bg(theme.bg_header)
            .child(panel)
            .into_any_element()
    }

    fn build_memorize_dashboard_view(&self, layout: Layout) -> MemorizeDashboardView {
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
            phone: layout.phone,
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

    fn build_memorize_session_view(&self, progress: f32, layout: Layout) -> Option<MemorizeSessionView> {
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
            phone: layout.phone,
            embedded: self.state.office_place.is_some(),
            mode,
            progress,
            item_title,
            language_badge,
            active_stage: learning_to_practice_stage(practice.stage),
            completed_stages: practice.completed_stages.clone(),
            content,
        })
    }

    pub fn render_practice(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let progress = self.session_progress();
        let Some(view) = self.build_memorize_session_view(progress, layout) else {
            return div().into_any_element();
        };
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
        let e_letter = entity.clone();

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
                    app.after_practice(cx);
                    cx.notify();
                });
            })),
            on_continue_freeplay: Some(Rc::new(move |_w, cx| {
                e_freeplay.update(cx, |app, cx| {
                    app.state.start_freeplay_session(FreeplayFilter::all());
                    cx.notify();
                });
            })),
            on_letter: Some(Rc::new(move |letter, _w, cx| {
                e_letter.update(cx, |app, cx| {
                    app.state.practice_handle_first_letter_char(letter);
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
        render_memorize_session(&view, self.state.theme, &cbs).into_any_element()
    }

    pub fn render_memorize(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        if self.state.active_practice.is_some() {
            return self.render_practice(layout, cx);
        }
        let entity = cx.entity();
        let view = self.build_memorize_dashboard_view(layout);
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
        render_memorize_dashboard(&view, self.state.theme, &cbs).into_any_element()
    }
}
