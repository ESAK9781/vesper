//! Connects the commentary panel and the Memorize screens to the app.

use crate::commentary::CommentaryManager;
use crate::memorize::{
    ActiveSession, FreeplayFilter, MemoryItem, SessionMode, builtin_prayers,
    stages::{QuizDirection, Token, TokenKind, tokenize},
};
use crate::models::{AppTab, LanguageCode, PassageRef};
use crate::state::{ActiveExercise, DAILY_ITEMS, learning_to_practice_stage};
use crate::ui::BibleApp;
use crate::ui::commentary_panel::{
    CommentaryCardView, CommentaryPanelCallbacks, CommentaryPanelView, CommentarySourceItem,
    render_commentary_panel,
};
use crate::ui::kit::Layout;
use crate::ui::memorize_session::{
    ExerciseView, Look, MemorizeSessionView, OnPractice, OptionView, PracticeAction, PracticeStage,
    ResultView, SessionContentView, Tray, Unit, render_memorize_session,
};
use crate::ui::memorize_view::{
    DeckCardView, MemorizeDashboardCallbacks, MemorizeDashboardView, PrayerCatalogItemView,
    render_memorize_dashboard,
};
use crate::ui::study_panels::format_passage_ref;
use chrono::Utc;
use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};
use std::rc::Rc;
use std::time::Duration;

/// Joins tokens that belong together on a line and gives each its look.
fn units(tokens: &[Token], look: impl Fn(usize) -> Look) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![Vec::new()];
    for (i, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Space {
            out.push(Vec::new());
        } else if let Some(unit) = out.last_mut() {
            unit.push((token.text.clone(), look(i)));
        }
    }
    out.retain(|unit| !unit.is_empty());
    out
}

/// A word or phrase without the punctuation at its end.
fn bare(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_ascii_punctuation() || "—–…”’".contains(c))
}

impl BibleApp {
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
        let view = self.build_commentary_panel_view(if layout.phone { layout.width } else { width });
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
        // What today's session will hold, past items included.
        let daily_due_count = match deck.due_count(now) {
            0 => 0,
            _ => self.state.review_count(DAILY_ITEMS),
        };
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

    fn build_memorize_session_view(&self, layout: Layout) -> Option<MemorizeSessionView> {
        let practice = self.state.active_practice.as_ref()?;
        let item = practice.item.as_ref().and_then(|k| self.state.memorize_data.deck.get(k));
        let settled = practice.result.is_some();
        let (done, total) = practice.session.progress();
        let place = match (&practice.exercise, total) {
            (ActiveExercise::Complete { .. }, _) => String::new(),
            // Once answered, the session itself is already one further.
            (_, Some(total)) => format!("{} of {total}", done + usize::from(!settled)),
            (_, None) => "Free practice".into(),
        };
        let missed = practice.missed.as_ref().map(|answer| format!("It was “{}”", bare(answer)));
        let caption = item.map(|i| match i.subtitle.as_str() {
            "" => i.title.clone(),
            subtitle => format!("{} · {subtitle}", i.title),
        });
        let hint_for = |exercise: &ActiveExercise| match exercise {
            ActiveExercise::Read => "Read it slowly, then try it from memory",
            ActiveExercise::Cloze(_) => "Which word is missing?",
            ActiveExercise::PhraseOrder(_) => "What comes next?",
            ActiveExercise::FirstLetter(_) if practice.slips > 0 => "Not quite. Try once more.",
            ActiveExercise::FirstLetter(_) if layout.phone => "Tap the first letter of each word",
            ActiveExercise::FirstLetter(_) => "Type the first letter of each word",
            ActiveExercise::ReferenceQuiz(ex) => match ex.question.direction {
                QuizDirection::TextToReference => "Where is this from?",
                QuizDirection::ReferenceToOpening => "How does it begin?",
            },
            ActiveExercise::Complete { .. } => "",
        };
        let mut title = item.map_or(String::new(), |i| i.title.clone());
        let mut view = ExerciseView {
            passage: Vec::new(),
            caption,
            hint: hint_for(&practice.exercise).into(),
            missed,
            counter: None,
            tray: Tray::Next,
            help: Some(("Show me", PracticeAction::ShowRest)),
        };
        let option = |label: &str, verdict| OptionView { label: label.to_string(), verdict };

        match &practice.exercise {
            ActiveExercise::Read => {
                view.passage = units(&tokenize(&item?.text), |_| Look::Plain);
                view.help = None;
            }
            ActiveExercise::Cloze(ex) => {
                let current = ex.current();
                view.passage = units(&ex.tokens, |token| {
                    match ex.blanks.iter().position(|b| b.token_index == token) {
                        None => Look::Plain,
                        Some(blank) => match ex.blanks[blank].known {
                            Some(true) => Look::Right,
                            Some(false) => Look::Missed,
                            None if current == Some(blank) => Look::Current,
                            None => Look::Hidden,
                        },
                    }
                });
                if let Some(blank) = current {
                    view.counter = Some(format!("{} of {}", blank + 1, ex.blanks.len()));
                    view.tray = Tray::Options {
                        options: ex.blanks[blank].options.iter().map(|o| option(o, None)).collect(),
                        lines: false,
                        step: blank,
                    };
                }
            }
            ActiveExercise::PhraseOrder(ex) => {
                let placed = ex.placed.len();
                for (i, phrase) in ex.phrases.iter().enumerate().take(placed + 1) {
                    let look = match ex.placed.get(i) {
                        Some(Some(false)) => Look::Missed,
                        Some(_) => Look::Settled,
                        // Of unknown length, so as not to help.
                        None => {
                            view.passage.push(vec![("\u{2003}".repeat(4), Look::Current)]);
                            break;
                        }
                    };
                    // One piece for each word, so that long phrases can wrap.
                    let words = phrase.split_whitespace();
                    view.passage.extend(words.map(|w| vec![(w.to_string(), look)]));
                }
                if !ex.is_complete() {
                    view.counter = Some(format!("{} of {}", placed + 1, ex.phrases.len()));
                    view.tray = Tray::Options {
                        options: ex.options().iter().map(|&i| option(&ex.phrases[i], None)).collect(),
                        lines: true,
                        step: placed,
                    };
                }
            }
            ActiveExercise::FirstLetter(ex) => {
                view.passage = units(&ex.tokens, |token| {
                    match ex.word_indices.binary_search(&token) {
                        Err(_) => Look::Plain,
                        Ok(word) => match ex.known.get(word) {
                            Some(true) => Look::Settled,
                            Some(false) => Look::Missed,
                            None if word == ex.known.len() => Look::Current,
                            None => Look::Hidden,
                        },
                    }
                });
                let keys = ex.keys();
                let always = keys.iter().flatten().any(|c| !c.is_ascii());
                view.tray = Tray::Letters { keys, always };
                view.help = Some(("Show the word", PracticeAction::Peek));
            }
            ActiveExercise::ReferenceQuiz(ex) => {
                let question = &ex.question;
                view.passage = units(&tokenize(&question.prompt), |_| Look::Plain);
                view.caption = None;
                if question.direction == QuizDirection::TextToReference && !settled {
                    title.clear();
                }
                let verdict = |i| {
                    if !settled {
                        None
                    } else if i == question.correct_index {
                        Some(true)
                    } else {
                        (question.answered == Some(i)).then_some(false)
                    }
                };
                view.tray = Tray::Options {
                    options: (question.choices.iter().enumerate())
                        .filter(|(i, _)| !settled || verdict(*i).is_some())
                        .map(|(i, choice)| option(choice, verdict(i)))
                        .collect(),
                    lines: true,
                    step: 0,
                };
            }
            ActiveExercise::Complete { .. } => title.clear(),
        }

        let content = match practice.exercise {
            ActiveExercise::Complete { was_daily, items_reviewed, right_pct, streak_days } => {
                SessionContentView::Complete { was_daily, items: items_reviewed, right_pct, streak_days }
            }
            _ => {
                let result = practice.result.as_ref().map(|r| ResultView {
                    all_right: r.tally.all_right(),
                    title: match (r.tally.all_right(), r.tally.total) {
                        (true, _) => "All right".into(),
                        (false, 1) => "Not quite".into(),
                        (false, total) => format!("{} of {total} right", r.tally.right),
                    },
                    detail: self.comes_back(item, &practice.session),
                });
                SessionContentView::Exercise(view, result)
            }
        };

        Some(MemorizeSessionView {
            layout,
            embedded: self.state.office_place.is_some(),
            place,
            progress: self.session_progress(),
            language_badge: if title.is_empty() {
                String::new()
            } else {
                item.map_or(String::new(), |i| i.key.language.badge())
            },
            title,
            stage: learning_to_practice_stage(practice.stage),
            reached: item.map_or(PracticeStage::Read, |i| {
                learning_to_practice_stage(i.review.current_stage)
            }),
            content,
            turn: practice.turn,
            slips: practice.slips,
            follow: practice.follow.clone(),
        })
    }

    /// When an item just practised is asked for again.
    fn comes_back(&self, item: Option<&MemoryItem>, session: &ActiveSession) -> String {
        let Some(item) = item else {
            return String::new();
        };
        if session.mode == SessionMode::DailyInterleaved
            && session.queue[session.position..].contains(&item.key)
        {
            return "It comes back in a moment".into();
        }
        match (item.review.due_at - Utc::now()).num_hours() {
            ..20 => "It comes back later today".into(),
            20..36 => "It comes back tomorrow".into(),
            hours => format!("It comes back in {} days", (hours + 12) / 24),
        }
    }

    /// Whether the practice screen is the one in front.
    fn practice_on_screen(&self) -> bool {
        self.state.active_practice.is_some()
            && match self.state.active_tab {
                AppTab::Memorize => true,
                AppTab::Vespers => self.state.office_place.is_some(),
                AppTab::Read => false,
            }
    }

    /// Letters and numbers answer, Return goes on. Returns whether the key was used.
    pub(super) fn practice_key(
        &mut self,
        key: &str,
        typed: Option<char>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.practice_on_screen() {
            return false;
        }
        let letters = (self.state.active_practice.as_ref())
            .is_some_and(|p| p.result.is_none() && matches!(p.exercise, ActiveExercise::FirstLetter(_)));
        let action = match (key, typed) {
            ("enter" | "space", _) => PracticeAction::Next,
            (_, Some(letter)) if letters => PracticeAction::Letter(letter),
            (_, Some(digit @ '1'..='9')) => PracticeAction::Choose(digit as usize - '1' as usize),
            _ => return false,
        };
        self.practice_act(action, cx);
        true
    }

    pub fn practice_act(&mut self, action: PracticeAction, cx: &mut Context<Self>) {
        /// How long an all-right answer is shown before moving on by itself.
        const MOMENT: Duration = Duration::from_millis(1000);

        let state = &mut self.state;
        match action {
            PracticeAction::Exit => state.active_practice = None,
            PracticeAction::Stage(stage) => state.practice_select_stage(stage),
            PracticeAction::Choose(option) => {
                state.practice_choose(option);
            }
            PracticeAction::Letter(letter) => {
                state.practice_letter(letter);
            }
            PracticeAction::Peek => state.practice_peek(),
            PracticeAction::ShowRest => state.practice_show_rest(),
            PracticeAction::KeepGoing => state.start_freeplay_session(FreeplayFilter::all()),
            PracticeAction::Next => {
                state.practice_next();
                self.after_practice(cx);
            }
        }
        cx.notify();

        let waiting = |app: &Self| {
            let practice = app.state.active_practice.as_ref()?;
            practice.result.as_ref()?.tally.all_right().then_some(practice.turn)
        };
        if let Some(turn) = waiting(self) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(MOMENT).await;
                let _ = this.update(cx, |app, cx| {
                    if waiting(app) == Some(turn) {
                        app.practice_act(PracticeAction::Next, cx);
                    }
                });
            })
            .detach();
        }
    }

    pub fn render_practice(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = self.build_memorize_session_view(layout) else {
            return div().into_any_element();
        };
        let entity = cx.entity();
        let on: OnPractice = Rc::new(move |action, _, cx| {
            entity.update(cx, |app, cx| app.practice_act(action, cx));
        });
        render_memorize_session(&view, self.state.theme, &on).into_any_element()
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
