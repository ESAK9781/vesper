//! Connects the commentary panel and the Memorize screens to the app.

use crate::commentary::CommentaryManager;
use crate::memorize::{
    ActiveSession, FreeplayFilter, LearningStage, MemoryItem, ReviewRating, SessionMode,
    stages::{Token, TokenKind, tokenize},
};
use crate::models::{AppTab, PassageRef};
use crate::platform;
use crate::state::{ActiveExercise, AppState, DAILY_ITEMS, MISTAKE_PAUSE, Overlay, SettingsTab};
use crate::ui::BibleApp;
use crate::ui::animation::FLASH;
use crate::ui::commentary_panel::{
    CommentaryCardView, CommentaryPanelCallbacks, CommentaryPanelView, CommentarySourceItem,
    render_commentary_panel,
};
use crate::ui::kit::Layout;
use crate::ui::memorize_session::{
    ExerciseView, Look, MemorizeSessionView, MissedView, OnPractice, PracticeAction,
    ResultView, SessionContentView, Tray, Unit, render_memorize_session,
};
use crate::ui::memorize_view::{
    DeckCardView, MemorizeDashboardCallbacks, MemorizeDashboardView, render_memorize_dashboard,
};
use crate::ui::study_panels::format_passage_ref;
use chrono::Utc;
use gpui::{AnyElement, Context, IntoElement, div, prelude::*, px};
use std::rc::Rc;
use std::time::Duration;

/// Words shown under a reference that is asked for, to tell which passage it is.
const CUE_WORDS: usize = 4;

/// Joins tokens that belong together on a line and gives each its look. Those
/// before `from` are left out.
fn units(tokens: &[Token], from: usize, look: impl Fn(usize) -> Look) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![Vec::new()];
    for (i, token) in tokens.iter().enumerate().skip(from) {
        if token.kind == TokenKind::Space {
            out.push(Vec::new());
        } else if let Some(unit) = out.last_mut() {
            unit.push((token.text.clone(), look(i)));
        }
    }
    out.retain(|unit| !unit.is_empty());
    out
}

/// The last of the first few words of a text that begins at `body`.
fn cue_end(tokens: &[Token], body: usize) -> usize {
    (body..tokens.len()).filter(|&i| tokens[i].is_word()).take(CUE_WORDS).last().unwrap_or(body)
}

/// A place of unknown length, so as not to help.
fn caret() -> Unit {
    vec![("\u{2003}".repeat(4), Look::Current(0))]
}

/// A word or phrase without the punctuation at its end.
fn bare(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_ascii_punctuation() || "—–…”’".contains(c))
}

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
            .map(|manager| {
                manager
                    .enabled_sources()
                    .into_iter()
                    .filter(|s| CommentaryManager::is_available(s))
                    .map(|s| CommentarySourceItem {
                        id: s.id.clone(),
                        short_name: s.name.split(" — ").next().unwrap_or(&s.name).to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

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
            is_loading: self.state.commentary_loading,
            is_offline: self.state.commentary_error.is_some() && cards.is_empty(),
            status_message: self.state.commentary_error.clone(),
            cards,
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
        let e_retry = entity.clone();

        let comm_cbs = CommentaryPanelCallbacks {
            on_close: Some(Rc::new(move |_w, cx| {
                e_close.update(cx, |app, cx| app.toggle_commentary_panel(cx));
            })),
            on_open_settings: Some(Rc::new(move |window, cx| {
                e_settings.update(cx, |app, cx| {
                    app.open_overlay(Overlay::Settings(SettingsTab::Commentaries), window, cx);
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
        // What today's session will hold.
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
                subtitle: match item.key.edition.as_str() {
                    "" => item.key.language.badge(),
                    edition => edition.into(),
                },
                language_badge: item.key.language.badge(),
                kind_label: item.key.kind.label().into(),
                stage_label: match item.unfinished() {
                    Some(portions) => {
                        let label = portions.label();
                        format!("{} · {}", label.trim_end_matches(" together"), item.stage().label())
                    }
                    None => item.stage().label().into(),
                },
                mastery: item.review.mastery_score,
                is_due: item.is_due(now),
                completed: !item.is_learning(),
            })
            .collect();

        MemorizeDashboardView {
            phone: layout.phone,
            daily_due_count,
            daily_completed_count: 0,
            streak_days: self.state.streak().current,
            overall_mastery,
            deck_items,
            active_filter: self.state.memorize_filter,
        }
    }

    fn build_memorize_session_view(&self, layout: Layout, reduce_motion: bool) -> Option<MemorizeSessionView> {
        let practice = self.state.active_practice.as_ref()?;
        let item = practice.item.as_ref().and_then(|k| self.state.memorize_data.deck.get(k));
        let settled = practice.result.is_some();
        let (done, total) = practice.session.progress();
        let place = match (&practice.exercise, total) {
            (ActiveExercise::Complete { .. }, _) => String::new(),
            // Once answered, the session itself is already one further.
            (_, Some(total)) => format!("{} of {total}", done + usize::from(!settled)),
            (_, None) if practice.session.freeplay_filter.only.is_some() => "Only this one".into(),
            (_, None) => "Free practice".into(),
        };
        let missed = practice.missed.as_ref().map(|answer| MissedView {
            answer: format!("“{}”", bare(answer)),
            then: None,
        });
        let passage = &practice.passage;
        let caption = item.map(|i| i.subtitle.clone()).filter(|s| !s.is_empty());
        let mut view = ExerciseView {
            heading: units(&tokenize(&passage.title), 0, |_| Look::Plain),
            part: passage.part.clone(),
            before: passage.before.clone(),
            after: passage.after.clone(),
            passage: Vec::new(),
            caption,
            hint: String::new(),
            missed,
            counter: None,
            tray: Tray::Next,
            help: Some(("Show me", PracticeAction::ShowRest)),
        };
        // Named at the top of the screen, unless that is the question.
        let mut asks_title = false;

        match &practice.exercise {
            ActiveExercise::Read => {
                view.passage = units(&tokenize(&passage.text), 0, |_| Look::Plain);
                view.hint = "Read it slowly, then try it from memory".into();
                view.help = None;
            }
            ActiveExercise::Cloze(ex) => {
                let current = ex.current();
                asks_title = ex.blanks.iter().any(|b| b.token_index < ex.body && b.known.is_none());
                let cue = cue_end(&ex.tokens, ex.body);
                let look = |token| {
                    // Where most is missing, nothing else would tell which text it is.
                    let missing = if asks_title && (ex.body..=cue).contains(&token) {
                        Look::Cue
                    } else {
                        Look::Hidden(ex.guide(token).len())
                    };
                    match ex.blanks.iter().position(|b| b.token_index == token) {
                        None if ex.is_veiled(token) => missing,
                        None => Look::Plain,
                        Some(blank) => match ex.blanks[blank].known {
                            Some(true) => Look::Right,
                            Some(false) => Look::Missed,
                            None if current == Some(blank) => Look::Current(ex.guide(token).len()),
                            None => missing,
                        },
                    }
                };
                if ex.body > 0 {
                    view.heading = units(&ex.tokens[..ex.body], 0, look);
                }
                view.passage = units(&ex.tokens, ex.body, look);
                let reference = current.map(|b| ex.blanks[b].token_index).filter(|&t| t < ex.body);
                view.hint = match (reference, layout.phone) {
                    // Chapter and verse have no letter to type.
                    (Some(0), false) => "Where is it from? Pick the book, or type its first letter",
                    (Some(_), _) => "Where is it from?",
                    (None, true) => "Which word is missing?",
                    (None, false) => "Pick the missing word, or type its first letter",
                }
                .into();
                if let Some(blank) = current {
                    view.counter = Some(format!("{} of {}", blank + 1, ex.blanks.len()));
                    view.tray = Tray::Options {
                        options: ex.blanks[blank].options.clone(),
                        lines: false,
                        step: blank,
                    };
                }
            }
            ActiveExercise::PhraseOrder(ex) => {
                let placed = ex.placed.len();
                asks_title = ex.asks_title() && placed == 0;
                // One piece for each word, so that long phrases can wrap.
                let words = |phrase: &str, look| -> Vec<Unit> {
                    phrase.split_whitespace().map(|w| vec![(w.to_string(), look)]).collect()
                };
                for (i, phrase) in ex.phrases.iter().enumerate().take(placed + 1) {
                    let shown = match ex.placed.get(i) {
                        Some(Some(false)) => words(phrase, Look::Missed),
                        Some(_) => words(phrase, Look::Settled),
                        None => vec![caret()],
                    };
                    if i == 0 && ex.asks_title() {
                        view.heading = shown;
                    } else {
                        view.passage.extend(shown);
                    }
                }
                if asks_title && let Some(opening) = ex.phrases.get(1) {
                    view.passage = words(opening, Look::Plain);
                }
                view.hint = match (asks_title, layout.phone) {
                    (true, true) => "Where is it from?",
                    (true, false) => "Where is it from? Pick it, or type its first letter",
                    (false, true) => "What comes next?",
                    (false, false) => "Pick what comes next, or type its first letter",
                }
                .into();
                if !ex.is_complete() {
                    view.counter = Some(format!("{} of {}", placed + 1, ex.phrases.len()));
                    view.tray = Tray::Options {
                        options: ex.options().into_iter().map(|(label, _)| label).collect(),
                        lines: true,
                        step: placed,
                    };
                }
            }
            ActiveExercise::FirstLetter(ex) => {
                asks_title = ex.asks_title();
                let at = ex.at();
                let cue = cue_end(&ex.tokens, ex.body);
                let look = |token| {
                    match ex.word_indices.binary_search(&token) {
                        Err(_) => Look::Plain,
                        Ok(word) => match ex.known.get(word) {
                            Some(_) if word == at => Look::Again,
                            Some(true) => Look::Settled,
                            Some(false) => Look::Missed,
                            None if asks_title && (ex.body..=cue).contains(&token) => Look::Cue,
                            None if word == at => Look::Current(0),
                            None => Look::Hidden(0),
                        },
                    }
                };
                if ex.by_heart && !ex.is_complete() {
                    // As far as the learner has come, and not a comma further.
                    let end = ex.known.len().checked_sub(1).map_or(0, |last| ex.word_indices[last] + 1);
                    let caret = (!ex.retype).then(caret);
                    let heading = ex.body.min(end);
                    if ex.body > 0 {
                        view.heading = units(&ex.tokens[..heading], 0, look);
                    }
                    if asks_title {
                        view.heading.extend(caret);
                        view.passage = units(&ex.tokens[..cue + 1], ex.body, |_| Look::Cue);
                    } else {
                        view.passage = units(&ex.tokens[..end], ex.body, look);
                        view.passage.extend(caret);
                    }
                } else {
                    if ex.body > 0 {
                        view.heading = units(&ex.tokens[..ex.body], 0, look);
                    }
                    view.passage = units(&ex.tokens, ex.body, look);
                }
                view.hint = match (asks_title, ex.by_heart, layout.phone) {
                    (true, ..) => "Begin with the reference",
                    (_, true, true) => "By heart: tap each first letter",
                    (_, true, false) => "By heart: type the first letter of each word",
                    (_, _, true) => "Tap the first letter of each word",
                    (_, _, false) => "Type the first letter of each word",
                }
                .into();
                if ex.retype && let Some(word) = ex.current_word() {
                    let key = word.chars().next().unwrap_or_default().to_uppercase();
                    let verb = if layout.phone { "Tap" } else { "Type" };
                    view.missed = Some(MissedView {
                        answer: format!("“{word}”"),
                        then: Some(format!("{verb} {key} to go on")),
                    });
                }
                let keys = ex.keys();
                let always = keys.iter().flatten().any(|c| !c.is_ascii());
                view.tray = Tray::Letters { keys, always };
                view.help = Some(("Show the word", PracticeAction::Peek));
            }
            ActiveExercise::Complete { .. } => {}
        }
        let complete = matches!(practice.exercise, ActiveExercise::Complete { .. });
        let title = item
            .filter(|_| !complete && (settled || !asks_title))
            .map_or(String::new(), |i| i.title.clone());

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
            stage: practice.stage,
            reached: item.map_or(LearningStage::Read, MemoryItem::stage),
            content,
            turn: practice.turn,
            mistakes: practice.mistakes,
            pausing: practice.is_pausing(),
            fresh_mistake: practice.mistake_at.is_some_and(|at| at.elapsed() < FLASH),
            wrong_key: practice.wrong_key,
            follow: practice.follow.clone(),
            reduce_motion,
        })
    }

    /// When an item just practised is asked for again.
    fn comes_back(&self, item: Option<&MemoryItem>, session: &ActiveSession) -> String {
        let Some(item) = item else {
            return String::new();
        };
        let alone = session.freeplay_filter.only.is_some();
        if (alone || session.mode == SessionMode::DailyInterleaved)
            && session.queue[session.position..].contains(&item.key)
        {
            let missed = session.reviewed.last().is_some_and(|(_, rating)| *rating == ReviewRating::Again);
            return if missed { "It comes back in a moment" } else { "The next step comes in a moment" }.into();
        }
        match (item.review.due_at - Utc::now()).num_hours() {
            ..18 => "It comes back later today".into(),
            18..36 => "It comes back tomorrow".into(),
            hours => format!("It comes back in {} days", (hours + 12) / 24),
        }
    }

    /// Whether the practice screen is the one in front.
    fn practice_on_screen(&self) -> bool {
        self.state.active_practice.is_some()
            && match self.state.active_tab {
                AppTab::Memorize => true,
                AppTab::Vespers => self.state.office_place.is_some(),
                AppTab::Read | AppTab::Search | AppTab::Places => false,
            }
    }

    /// Letters and numbers answer, Return goes on. A key held down counts once.
    /// Returns whether the key was used.
    pub(super) fn practice_key(
        &mut self,
        key: &str,
        typed: Option<char>,
        held: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.practice_on_screen() {
            return false;
        }
        let open = (self.state.active_practice.as_ref()).filter(|p| p.result.is_none()).map(|p| &p.exercise);
        let letters = matches!(open, Some(ActiveExercise::FirstLetter(_)));
        let options = matches!(open, Some(ActiveExercise::Cloze(_) | ActiveExercise::PhraseOrder(_)));
        let action = match (key, typed) {
            ("enter" | "space", _) => PracticeAction::Next,
            (_, Some(letter)) if letters => PracticeAction::Letter(letter),
            (_, Some(digit @ '1'..='9')) => PracticeAction::Choose(digit as usize - '1' as usize),
            (_, Some(letter)) if options && letter.is_alphabetic() => PracticeAction::Letter(letter),
            _ => return false,
        };
        if !held {
            self.practice_act(action, cx);
        }
        true
    }

    pub fn practice_act(&mut self, action: PracticeAction, cx: &mut Context<Self>) {
        /// How long an all-right answer is shown before moving on by itself.
        const MOMENT: Duration = Duration::from_millis(1000);
        const BUZZ: Duration = Duration::from_millis(70);

        let state = &mut self.state;
        let mistakes = |app: &AppState| app.active_practice.as_ref().map_or(0, |p| p.mistakes);
        let before = mistakes(state);
        if state.active_practice.as_ref().is_some_and(|p| p.is_pausing())
            && matches!(action, PracticeAction::Letter(_) | PracticeAction::Choose(_) | PracticeAction::Peek)
        {
            return;
        }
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
            PracticeAction::KeepGoing => state.keep_practising(),
            PracticeAction::Next => {
                state.practice_next();
                self.after_practice(cx);
            }
        }
        cx.notify();

        if mistakes(&self.state) > before {
            platform::vibrate(BUZZ);
            // The answer changes colour once the flash is over.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(MISTAKE_PAUSE).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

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
        let Some(view) = self.build_memorize_session_view(layout, cx.reduce_motion()) else {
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
        let e_prayers = entity.clone();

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
                    app.remove_from_deck(&id, cx);
                });
            })
            .on_open_prayers(move |window, cx| {
                e_prayers.update(cx, |app, cx| {
                    app.open_overlay(Overlay::Settings(SettingsTab::Prayers), window, cx);
                });
            });
        render_memorize_dashboard(&view, self.state.theme, &cbs).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::{MemorizeData, MemorizeStore, add_verse_to_deck};
    use crate::models::LanguageCode;
    use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};

    fn with_verses(app: &mut BibleApp, name: &str, verses: &[(u16, &str)]) {
        let file = std::env::temp_dir().join(format!("vesper-{name}-{}", std::process::id()));
        app.state.memorize_store = MemorizeStore::at(file);
        app.state.memorize_data = MemorizeData::default();
        app.state.active_tab = AppTab::Memorize;
        for (verse, text) in verses {
            let john = PassageRef::verse("JHN", 11, *verse);
            let (title, deck) = (format!("John 11:{verse}"), &mut app.state.memorize_data.deck);
            add_verse_to_deck(deck, &john, title, "KJV", &LanguageCode::english(), *text, Utc::now()).unwrap();
        }
    }

    /// Presses a key after letting go of the last one, or goes on holding it.
    fn press(key: &str, is_held: bool, cx: &mut VisualTestContext) {
        let keystroke = Keystroke {
            key: key.into(),
            key_char: Some(key.into()),
            ..Keystroke::default()
        };
        if !is_held {
            cx.simulate_event(KeyUpEvent { keystroke: keystroke.clone() });
        }
        cx.simulate_event(KeyDownEvent { keystroke, is_held, prefer_character_input: false });
    }

    /// The options on screen and which is right, and how many were answered.
    fn question(app: &BibleApp) -> (Vec<(String, bool)>, usize) {
        match &app.state.active_practice.as_ref().unwrap().exercise {
            ActiveExercise::Cloze(ex) => {
                let at = ex.current().unwrap();
                let options = ex.blanks[at].options.iter();
                (options.map(|o| (o.clone(), o == ex.answer(at))).collect(), at)
            }
            ActiveExercise::PhraseOrder(ex) => (ex.options(), ex.placed.len()),
            other => panic!("{other:?}"),
        }
    }

    #[gpui::test]
    fn first_letters_answer_like_a_tap(cx: &mut TestAppContext) {
        const TEXT: &str = "Then said the Jews, Behold how he loved him, and some of them went away again.";
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, window, cx| {
            with_verses(app, "typed", &[(36, TEXT)]);
            window.focus(&app.focus_handle(), cx);
        });
        cx.run_until_parked();
        let first = |option: &str| option.chars().find(|c| c.is_alphabetic()).map(|c| c.to_ascii_lowercase());
        let mistakes = |app: &BibleApp| app.state.active_practice.as_ref().unwrap().mistakes;
        for stage in [LearningStage::PhraseOrder, LearningStage::WordStarts, LearningStage::ClozeMost] {
            app.update_in(cx, |app, _, cx| {
                app.state.start_practice_single_item("verse/JHN:11:36/eng/KJV");
                app.practice_act(PracticeAction::Stage(stage), cx);
            });
            // The reference, the book by its letter and numbers by their place.
            let asked = if stage == LearningStage::PhraseOrder { 1 } else { 3 };
            for part in 0..asked {
                let (options, at) = app.read_with(cx, |app, _| question(app));
                assert!(at == part);
                if part > 0 {
                    // A letter is no answer to a number.
                    press("e", false, cx);
                    assert_eq!(app.read_with(cx, |app, _| question(app).1), at);
                }
                let right = options.iter().position(|o| o.1).unwrap();
                let key = if part == 0 { "j".to_string() } else { (right + 1).to_string() };
                press(&key, false, cx);
                assert!(app.read_with(cx, |app, _| question(app).1) > at, "{stage:?} {part}");
            }
            assert_eq!(app.read_with(cx, |app, _| mistakes(app)), 0);

            // No option begins so: nothing happens.
            let (options, at) = app.read_with(cx, |app, _| question(app));
            let none = ('a'..='z').find(|c| options.iter().all(|o| first(&o.0) != Some(*c))).unwrap();
            press(&none.to_string(), false, cx);
            assert_eq!(app.read_with(cx, |app, _| (question(app).1, mistakes(app))), (at, 0));

            // The right one. Held down, the key does not answer the next.
            let right = first(&options.iter().find(|o| o.1).unwrap().0).unwrap().to_string();
            press(&right, false, cx);
            for _ in 0..5 {
                press(&right, true, cx);
            }
            assert_eq!(app.read_with(cx, |app, _| (question(app).1, mistakes(app))), (at + 1, 0));

            // A wrong one is counted, and the next press waits.
            let wrong = loop {
                let (options, _) = app.read_with(cx, |app, _| question(app));
                let right = options.iter().find(|o| o.1).unwrap();
                let wrong = options.iter().filter_map(|o| first(&o.0)).find(|c| Some(*c) != first(&right.0));
                match wrong {
                    Some(wrong) => break wrong,
                    None => press(&first(&right.0).unwrap().to_string(), false, cx),
                }
                if app.read_with(cx, |app, _| app.state.active_practice.as_ref().unwrap().result.is_some()) {
                    break ' ';
                }
            };
            if wrong != ' ' {
                let at = app.read_with(cx, |app, _| question(app).1);
                let answer = app.read_with(cx, |app, _| question(app).0.into_iter().find(|o| o.1).unwrap().0);
                press(&wrong.to_string(), false, cx);
                app.read_with(cx, |app, _| {
                    let practice = app.state.active_practice.as_ref().unwrap();
                    assert_eq!((practice.mistakes, practice.missed.as_ref()), (1, Some(&answer)));
                    assert!(practice.is_pausing());
                    let known = match &practice.exercise {
                        ActiveExercise::Cloze(ex) => ex.blanks[at].known,
                        ActiveExercise::PhraseOrder(ex) => ex.placed[at],
                        _ => None,
                    };
                    assert_eq!(known, Some(false));
                });
                press("1", false, cx);
                assert_eq!(app.read_with(cx, |app, _| mistakes(app)), 1, "nothing is taken during the pause");
            } else {
                assert_ne!(stage, LearningStage::PhraseOrder);
            }
        }
        // Off the practice screen letters are not taken.
        app.update_in(cx, |app, _, cx| {
            assert!(app.practice_key("a", Some('a'), false, cx));
            app.practice_act(PracticeAction::Exit, cx);
            assert!(!app.practice_key("a", Some('a'), false, cx));
        });
    }

    #[gpui::test]
    fn every_stage_draws_and_a_mistake_makes_it_pause(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, _, _| {
            with_verses(app, "panels", &[
                (35, "Jesus wept."),
                (36, "Then said the Jews, Behold how he loved him!"),
            ]);
        });
        for id in ["verse/JHN:11:35/eng/KJV", "verse/JHN:11:36/eng/KJV"] {
            for stage in LearningStage::ALL {
                app.update_in(cx, |app, _, cx| {
                    app.state.start_practice_single_item(id);
                    app.practice_act(PracticeAction::Stage(stage), cx);
                });
                cx.run_until_parked();
                app.update_in(cx, |app, _, cx| app.practice_act(PracticeAction::ShowRest, cx));
                cx.run_until_parked();
            }
        }

        app.update_in(cx, |app, _, cx| {
            app.state.start_practice_single_item("verse/JHN:11:35/eng/KJV");
            app.practice_act(PracticeAction::Stage(LearningStage::FromMemory), cx);
            let known = |app: &BibleApp| match &app.state.active_practice.as_ref().unwrap().exercise {
                ActiveExercise::FirstLetter(ex) => (ex.known.len(), ex.retype),
                other => panic!("{other:?}"),
            };
            for letter in "jx1111".chars() {
                app.practice_act(PracticeAction::Letter(letter), cx);
            }
            assert_eq!(known(app), (2, true));
            assert_eq!(app.state.active_practice.as_ref().unwrap().mistakes, 1);
            std::thread::sleep(MISTAKE_PAUSE);
            app.practice_act(PracticeAction::Letter('1'), cx);
            assert_eq!(known(app), (2, false));
        });
    }
}
