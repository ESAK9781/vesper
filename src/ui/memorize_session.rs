use crate::theme::Theme;
use crate::ui::memorize_view::{render_language_badge, solid_button_fg};
use gpui::{
    App, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px,
    relative,
};
use std::rc::Rc;

/// Active memorization session mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeMode {
    DailyInterleaved {
        /// 1-based index of the current item in the daily queue.
        current_index: usize,
        total_items: usize,
    },
    Freeplay,
}

impl PracticeMode {
    pub fn pill_label(self) -> String {
        match self {
            PracticeMode::DailyInterleaved {
                current_index,
                total_items,
            } => format!("Daily Interleaved · {current_index}/{total_items}"),
            PracticeMode::Freeplay => "Freeplay".into(),
        }
    }
}

/// The five progressive memorization stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PracticeStage {
    Read,
    Cloze,
    PhraseOrder,
    FirstLetter,
    ReferenceQuiz,
}

impl PracticeStage {
    pub const ALL: [PracticeStage; 5] = [
        PracticeStage::Read,
        PracticeStage::Cloze,
        PracticeStage::PhraseOrder,
        PracticeStage::FirstLetter,
        PracticeStage::ReferenceQuiz,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            PracticeStage::Read => "Read",
            PracticeStage::Cloze => "Cloze",
            PracticeStage::PhraseOrder => "Phrases",
            PracticeStage::FirstLetter => "1st Letters",
            PracticeStage::ReferenceQuiz => "Ref Quiz",
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            PracticeStage::Read => "Read & Absorb",
            PracticeStage::Cloze => "Fill in the Blanks",
            PracticeStage::PhraseOrder => "Assemble the Phrases",
            PracticeStage::FirstLetter => "First-Letter Recall",
            PracticeStage::ReferenceQuiz => "Reference Quiz",
        }
    }

    pub fn index(self) -> usize {
        match self {
            PracticeStage::Read => 0,
            PracticeStage::Cloze => 1,
            PracticeStage::PhraseOrder => 2,
            PracticeStage::FirstLetter => 3,
            PracticeStage::ReferenceQuiz => 4,
        }
    }
}

/// SM-2 self-rating choices presented after finishing an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sm2Rating {
    Again,
    Hard,
    Good,
    Easy,
}

impl Sm2Rating {
    pub const ALL: [Sm2Rating; 4] = [
        Sm2Rating::Again,
        Sm2Rating::Hard,
        Sm2Rating::Good,
        Sm2Rating::Easy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sm2Rating::Again => "Again",
            Sm2Rating::Hard => "Hard",
            Sm2Rating::Good => "Good",
            Sm2Rating::Easy => "Easy",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Sm2Rating::Again => 0,
            Sm2Rating::Hard => 1,
            Sm2Rating::Good => 2,
            Sm2Rating::Easy => 3,
        }
    }
}

/// Stage 1 — Read view model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadStageView {
    pub text: String,
    pub reference_or_source: String,
    pub translation_label: Option<String>,
}

/// A single word/token in Stage 2 — Cloze.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClozeTokenView {
    pub index: usize,
    pub text: String,
    pub is_blank: bool,
    pub is_revealed: bool,
    pub is_correct: Option<bool>,
}

/// Stage 2 — Cloze view model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClozeStageView {
    pub tokens: Vec<ClozeTokenView>,
    pub revealed_count: usize,
    pub total_blanks: usize,
    pub all_revealed: bool,
}

/// A clickable phrase chip in Stage 3 — Phrase Order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhraseChipView {
    pub id: usize,
    pub text: String,
    pub is_placed: bool,
}

/// Stage 3 — Phrase Order view model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhraseOrderStageView {
    pub assembled_phrases: Vec<PhraseChipView>,
    pub available_phrases: Vec<PhraseChipView>,
    pub is_complete: bool,
    pub is_correct: Option<bool>,
}

/// A single word slot in Stage 4 — First-Letter Recall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstLetterWordView {
    pub index: usize,
    pub word: String,
    pub leading_punct: String,
    pub trailing_punct: String,
    pub is_revealed: bool,
    pub is_current: bool,
    pub was_peeked: bool,
}

/// Stage 4 — First-Letter Recall view model.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstLetterStageView {
    pub words: Vec<FirstLetterWordView>,
    /// Live accuracy percentage (`0.0..=100.0`).
    pub accuracy_pct: f32,
    pub mistakes: usize,
    pub last_input_error: bool,
    pub is_complete: bool,
}

/// A single option card in Stage 5 — Reference Quiz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuizChoiceView {
    pub index: usize,
    pub label: String,
    pub is_selected: bool,
    pub is_correct: bool,
}

/// Stage 5 — Reference Quiz view model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceQuizStageView {
    pub prompt_label: String,
    pub prompt_text: String,
    pub choices: Vec<QuizChoiceView>,
    pub answered: bool,
    pub selected_is_correct: Option<bool>,
}

/// SM-2 rating card shown after completing an item's practice stages.
#[derive(Debug, Clone, PartialEq)]
pub struct RatingPromptView {
    pub item_title: String,
    pub language_badge: String,
    pub previous_mastery: f32,
    pub new_mastery: f32,
    /// Optional interval labels for `[Again, Hard, Good, Easy]`, e.g. `["< 10m", "1d", "3d", "7d"]`.
    pub interval_hints: [String; 4],
}

/// Celebratory summary shown when a Daily or Freeplay session finishes.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionCompleteView {
    pub was_daily_session: bool,
    pub items_reviewed: usize,
    pub average_accuracy_pct: f32,
    pub mastery_delta_pct: f32,
    pub streak_days: u32,
}

/// Active screen inside the focus practice session.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionContentView {
    Read(ReadStageView),
    Cloze(ClozeStageView),
    PhraseOrder(PhraseOrderStageView),
    FirstLetter(FirstLetterStageView),
    ReferenceQuiz(ReferenceQuizStageView),
    Rating(RatingPromptView),
    Complete(SessionCompleteView),
}

/// Top-level decoupled view model for an active memorization session.
#[derive(Debug, Clone, PartialEq)]
pub struct MemorizeSessionView {
    pub mode: PracticeMode,
    /// Animated-ready session progress in `0.0..=1.0`.
    pub progress: f32,
    pub item_title: String,
    pub language_badge: String,
    pub active_stage: PracticeStage,
    pub completed_stages: Vec<PracticeStage>,
    pub content: SessionContentView,
}

impl MemorizeSessionView {
    /// Sample first-letter session useful for previews and unit tests.
    pub fn sample_first_letter() -> Self {
        Self {
            mode: PracticeMode::DailyInterleaved {
                current_index: 3,
                total_items: 8,
            },
            progress: 0.375,
            item_title: "Pater Noster".into(),
            language_badge: "LA".into(),
            active_stage: PracticeStage::FirstLetter,
            completed_stages: vec![
                PracticeStage::Read,
                PracticeStage::Cloze,
                PracticeStage::PhraseOrder,
            ],
            content: SessionContentView::FirstLetter(FirstLetterStageView {
                words: vec![
                    FirstLetterWordView {
                        index: 0,
                        word: "Pater".into(),
                        leading_punct: String::new(),
                        trailing_punct: String::new(),
                        is_revealed: true,
                        is_current: false,
                        was_peeked: false,
                    },
                    FirstLetterWordView {
                        index: 1,
                        word: "noster".into(),
                        leading_punct: String::new(),
                        trailing_punct: ",".into(),
                        is_revealed: true,
                        is_current: false,
                        was_peeked: false,
                    },
                    FirstLetterWordView {
                        index: 2,
                        word: "qui".into(),
                        leading_punct: String::new(),
                        trailing_punct: String::new(),
                        is_revealed: false,
                        is_current: true,
                        was_peeked: false,
                    },
                    FirstLetterWordView {
                        index: 3,
                        word: "es".into(),
                        leading_punct: String::new(),
                        trailing_punct: String::new(),
                        is_revealed: false,
                        is_current: false,
                        was_peeked: false,
                    },
                    FirstLetterWordView {
                        index: 4,
                        word: "in".into(),
                        leading_punct: String::new(),
                        trailing_punct: String::new(),
                        is_revealed: false,
                        is_current: false,
                        was_peeked: false,
                    },
                    FirstLetterWordView {
                        index: 5,
                        word: "caelis".into(),
                        leading_punct: String::new(),
                        trailing_punct: ",".into(),
                        is_revealed: false,
                        is_current: false,
                        was_peeked: false,
                    },
                ],
                accuracy_pct: 94.0,
                mistakes: 1,
                last_input_error: false,
                is_complete: false,
            }),
        }
    }
}

/// Callback hooks for wiring `render_memorize_session` into `BibleApp` + `src/memorize/`.
#[derive(Clone, Default)]
pub struct MemorizeSessionCallbacks {
    pub on_exit: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_select_stage: Option<Rc<dyn Fn(PracticeStage, &mut Window, &mut App)>>,
    pub on_next_stage: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_cloze_click_blank: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
    pub on_cloze_reveal_all: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_phrase_select: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
    pub on_phrase_undo: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_phrase_reset: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_first_letter_peek: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_quiz_select_choice: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
    pub on_rate_item: Option<Rc<dyn Fn(Sm2Rating, &mut Window, &mut App)>>,
    pub on_continue_freeplay: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_return_dashboard: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl MemorizeSessionCallbacks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_exit(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_exit = Some(Rc::new(f));
        self
    }

    pub fn on_select_stage(
        mut self,
        f: impl Fn(PracticeStage, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_stage = Some(Rc::new(f));
        self
    }

    pub fn on_next_stage(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_next_stage = Some(Rc::new(f));
        self
    }

    pub fn on_cloze_click_blank(
        mut self,
        f: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_cloze_click_blank = Some(Rc::new(f));
        self
    }

    pub fn on_cloze_reveal_all(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cloze_reveal_all = Some(Rc::new(f));
        self
    }

    pub fn on_phrase_select(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_phrase_select = Some(Rc::new(f));
        self
    }

    pub fn on_phrase_undo(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_phrase_undo = Some(Rc::new(f));
        self
    }

    pub fn on_phrase_reset(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_phrase_reset = Some(Rc::new(f));
        self
    }

    pub fn on_first_letter_peek(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_first_letter_peek = Some(Rc::new(f));
        self
    }

    pub fn on_quiz_select_choice(
        mut self,
        f: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_quiz_select_choice = Some(Rc::new(f));
        self
    }

    pub fn on_rate_item(mut self, f: impl Fn(Sm2Rating, &mut Window, &mut App) + 'static) -> Self {
        self.on_rate_item = Some(Rc::new(f));
        self
    }

    pub fn on_continue_freeplay(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_continue_freeplay = Some(Rc::new(f));
        self
    }

    pub fn on_return_dashboard(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_return_dashboard = Some(Rc::new(f));
        self
    }
}

/// Renders the distraction-free active practice session view.
pub fn render_memorize_session(
    view: &MemorizeSessionView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let show_stage_pills = !matches!(view.content, SessionContentView::Complete(_));

    div()
        .flex_1()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.bg_app)
        .text_color(theme.text_primary)
        .child(render_focus_header(view, theme, callbacks))
        .child(
            div()
                .id("memorize-session-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(680.0))
                        .mx_auto()
                        .py(px(32.0))
                        .px(px(24.0))
                        .flex()
                        .flex_col()
                        .gap(px(20.0))
                        .when(show_stage_pills, |d| {
                            d.child(render_stage_indicator_bar(view, theme, callbacks))
                        })
                        .child(match &view.content {
                            SessionContentView::Read(stage) => {
                                render_read_stage(stage, theme, callbacks).into_any_element()
                            }
                            SessionContentView::Cloze(stage) => {
                                render_cloze_stage(stage, theme, callbacks).into_any_element()
                            }
                            SessionContentView::PhraseOrder(stage) => {
                                render_phrase_order_stage(stage, theme, callbacks)
                                    .into_any_element()
                            }
                            SessionContentView::FirstLetter(stage) => {
                                render_first_letter_stage(stage, theme, callbacks)
                                    .into_any_element()
                            }
                            SessionContentView::ReferenceQuiz(stage) => {
                                render_reference_quiz_stage(stage, theme, callbacks)
                                    .into_any_element()
                            }
                            SessionContentView::Rating(rating) => {
                                render_rating_card(rating, theme, callbacks).into_any_element()
                            }
                            SessionContentView::Complete(complete) => {
                                render_session_complete_card(complete, theme, callbacks)
                                    .into_any_element()
                            }
                        }),
                ),
        )
}

fn render_focus_header(
    view: &MemorizeSessionView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_exit = callbacks.on_exit.clone();
    let progress = view.progress.clamp(0.0, 1.0);

    div()
        .w_full()
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(20.0))
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("session-exit-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_exit {
                                        cb(window, cx);
                                    }
                                })
                                .child("← Exit"),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded_full()
                                .bg(theme.bg_accent_soft)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .child(view.mode.pill_label()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(view.item_title.clone()),
                        )
                        .child(render_language_badge(&view.language_badge, theme)),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(3.0))
                .bg(theme.bg_surface_hover)
                .overflow_hidden()
                .child(div().h_full().w(relative(progress)).bg(theme.accent)),
        )
}

fn render_stage_indicator_bar(
    view: &MemorizeSessionView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap(px(6.0))
        .children(PracticeStage::ALL.into_iter().enumerate().map(|(idx, stage)| {
            let is_active = stage == view.active_stage
                && !matches!(view.content, SessionContentView::Rating(_));
            let is_done = view.completed_stages.contains(&stage);
            let on_select = callbacks.on_select_stage.clone();
            let elem_id = SharedString::from(format!("stage-pill-{}", stage.short_label()));

            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id(elem_id)
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded_full()
                        .border_1()
                        .text_xs()
                        .cursor_pointer()
                        .when(is_active, |d| {
                            d.bg(theme.bg_accent_soft)
                                .border_color(theme.accent)
                                .text_color(theme.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!is_active && is_done, |d| {
                            d.bg(theme.hl_sage)
                                .border_color(theme.success)
                                .text_color(theme.success)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!is_active && !is_done, |d| {
                            d.bg(theme.bg_surface)
                                .border_color(theme.border)
                                .text_color(theme.text_muted)
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                        })
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_select {
                                cb(stage, window, cx);
                            }
                        })
                        .child(if is_done && !is_active {
                            format!("✓ {}", stage.short_label())
                        } else {
                            stage.short_label().to_string()
                        }),
                )
                .when(idx + 1 < PracticeStage::ALL.len(), |d| {
                    d.child(div().text_xs().text_color(theme.text_muted).child("→"))
                })
        }))
}

fn render_read_stage(
    stage: &ReadStageView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_next = callbacks.on_next_stage.clone();

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("STAGE 1 · READ & ABSORB"),
                )
                .when_some(stage.translation_label.clone(), |d, label| {
                    d.child(div().text_xs().text_color(theme.text_muted).child(label))
                }),
        )
        .child(
            div()
                .text_xl()
                .line_height(px(32.0))
                .text_color(theme.text_primary)
                .child(stage.text.clone()),
        )
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child(stage.reference_or_source.clone()),
                )
                .child(
                    div()
                        .id("read-stage-next-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(theme.accent)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(solid_button_fg(theme))
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.9))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_next {
                                cb(window, cx);
                            }
                        })
                        .child("Next Stage →"),
                ),
        )
}

fn render_cloze_stage(
    stage: &ClozeStageView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_reveal_all = callbacks.on_cloze_reveal_all.clone();
    let on_next = callbacks.on_next_stage.clone();

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("STAGE 2 · FILL IN THE BLANKS"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(format!(
                            "{} / {} revealed",
                            stage.revealed_count, stage.total_blanks
                        )),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_secondary)
                .child("Recall each hidden word in your mind, then click a blank pill to reveal and check it."),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .children(stage.tokens.iter().map(|token| {
                    if !token.is_blank {
                        div()
                            .text_lg()
                            .line_height(px(30.0))
                            .text_color(theme.text_primary)
                            .child(token.text.clone())
                            .into_any_element()
                    } else if token.is_revealed {
                        let (bg, fg) = match token.is_correct {
                            Some(false) => (theme.hl_rose, theme.danger),
                            _ => (theme.hl_sage, theme.success),
                        };
                        div()
                            .px(px(10.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(bg)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(token.text.clone())
                            .into_any_element()
                    } else {
                        let idx = token.index;
                        let on_click_blank = callbacks.on_cloze_click_blank.clone();
                        let mask_len = token.text.chars().count().clamp(3, 10);
                        let mask: String = "•".repeat(mask_len);

                        div()
                            .id(SharedString::from(format!("cloze-blank-{idx}")))
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_accent_soft)
                            .border_1()
                            .border_color(theme.accent)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(move |_event, window, cx| {
                                if let Some(cb) = &on_click_blank {
                                    cb(idx, window, cx);
                                }
                            })
                            .child(mask)
                            .into_any_element()
                    }
                })),
        )
        .child(
            div()
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("cloze-reveal-all-btn")
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_reveal_all {
                                cb(window, cx);
                            }
                        })
                        .child("Reveal All"),
                )
                .child(
                    div()
                        .id("cloze-continue-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(if stage.all_revealed {
                            theme.accent
                        } else {
                            theme.bg_accent_soft
                        })
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if stage.all_revealed {
                            solid_button_fg(theme)
                        } else {
                            theme.accent
                        })
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.9))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_next {
                                cb(window, cx);
                            }
                        })
                        .child("Continue →"),
                ),
        )
}

fn render_phrase_order_stage(
    stage: &PhraseOrderStageView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_undo = callbacks.on_phrase_undo.clone();
    let on_reset = callbacks.on_phrase_reset.clone();
    let on_next = callbacks.on_next_stage.clone();

    let tray_border = match stage.is_correct {
        Some(true) => theme.success,
        Some(false) => theme.danger,
        None => theme.border,
    };

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("STAGE 3 · PHRASE ORDER"),
                )
                .when_some(stage.is_correct, |d, ok| {
                    d.child(
                        div()
                            .px(px(9.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(if ok { theme.hl_sage } else { theme.hl_rose })
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if ok { theme.success } else { theme.danger })
                            .child(if ok { "Order Correct ✓" } else { "Check Order" }),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .min_h(px(96.0))
                .p(px(16.0))
                .rounded(px(10.0))
                .bg(theme.bg_app)
                .border_1()
                .border_color(tray_border)
                .flex()
                .flex_wrap()
                .items_start()
                .gap(px(8.0))
                .child(if stage.assembled_phrases.is_empty() {
                    div()
                        .text_sm()
                        .text_color(theme.text_muted)
                        .child("Click phrases below in order to assemble the passage...")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .children(stage.assembled_phrases.iter().map(|chip| {
                            div()
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(theme.bg_accent_soft)
                                .border_1()
                                .border_color(theme.accent)
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(chip.text.clone())
                        }))
                        .into_any_element()
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .children(stage.available_phrases.iter().map(|chip| {
                    let chip_id = chip.id;
                    let on_select = callbacks.on_phrase_select.clone();
                    let placed = chip.is_placed;

                    div()
                        .id(SharedString::from(format!("phrase-chip-{chip_id}")))
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .border_1()
                        .text_sm()
                        .when(placed, |d| {
                            d.bg(theme.bg_sidebar)
                                .border_color(theme.border)
                                .text_color(theme.text_muted)
                                .opacity(0.45)
                        })
                        .when(!placed, |d| {
                            d.bg(theme.bg_surface)
                                .border_color(theme.border)
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(theme.bg_accent_soft).border_color(theme.accent)
                                })
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_select {
                                        cb(chip_id, window, cx);
                                    }
                                })
                        })
                        .child(chip.text.clone())
                })),
        )
        .child(
            div()
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("phrase-undo-btn")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme.bg_app)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_undo {
                                        cb(window, cx);
                                    }
                                })
                                .child("Undo"),
                        )
                        .child(
                            div()
                                .id("phrase-reset-btn")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme.bg_app)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_reset {
                                        cb(window, cx);
                                    }
                                })
                                .child("Reset"),
                        ),
                )
                .child(
                    div()
                        .id("phrase-continue-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(if stage.is_complete {
                            theme.accent
                        } else {
                            theme.bg_accent_soft
                        })
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if stage.is_complete {
                            solid_button_fg(theme)
                        } else {
                            theme.accent
                        })
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.9))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_next {
                                cb(window, cx);
                            }
                        })
                        .child("Continue →"),
                ),
        )
}

fn render_first_letter_stage(
    stage: &FirstLetterStageView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_peek = callbacks.on_first_letter_peek.clone();
    let on_next = callbacks.on_next_stage.clone();
    let accuracy_rounded = stage.accuracy_pct.clamp(0.0, 100.0).round() as u32;

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("STAGE 4 · FIRST-LETTER RECALL"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .px(px(9.0))
                                .py(px(3.0))
                                .rounded_full()
                                .bg(if accuracy_rounded >= 85 {
                                    theme.hl_sage
                                } else {
                                    theme.hl_gold
                                })
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if accuracy_rounded >= 85 {
                                    theme.success
                                } else {
                                    theme.warning
                                })
                                .child(format!("{accuracy_rounded}% accuracy")),
                        ),
                ),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(theme.bg_app)
                .border_1()
                .border_color(if stage.last_input_error {
                    theme.danger
                } else {
                    theme.border
                })
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if stage.last_input_error {
                    theme.danger
                } else {
                    theme.text_secondary
                })
                .child(if stage.last_input_error {
                    "Not quite — try the first letter of the highlighted word, or click Peek Word."
                } else {
                    "Type the first letter of each word"
                }),
        )
        .child(
            div()
                .p(px(16.0))
                .rounded(px(10.0))
                .bg(theme.bg_app)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(px(8.0))
                .gap_y(px(10.0))
                .children(stage.words.iter().map(|slot| {
                    if slot.is_revealed {
                        div()
                            .text_lg()
                            .font_weight(if slot.was_peeked {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if slot.was_peeked {
                                theme.warning
                            } else {
                                theme.text_primary
                            })
                            .child(format!(
                                "{}{}{}",
                                slot.leading_punct, slot.word, slot.trailing_punct
                            ))
                            .into_any_element()
                    } else if slot.is_current {
                        let placeholder = "_".repeat(slot.word.chars().count().clamp(2, 8));
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(theme.bg_accent_soft)
                            .border_1()
                            .border_color(if stage.last_input_error {
                                theme.danger
                            } else {
                                theme.accent
                            })
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.accent)
                            .child(format!(
                                "{}{}{}",
                                slot.leading_punct, placeholder, slot.trailing_punct
                            ))
                            .into_any_element()
                    } else {
                        let dots = "·".repeat(slot.word.chars().count().clamp(2, 6));
                        div()
                            .px(px(4.0))
                            .text_base()
                            .text_color(theme.text_muted)
                            .child(format!(
                                "{}{}{}",
                                slot.leading_punct, dots, slot.trailing_punct
                            ))
                            .into_any_element()
                    }
                })),
        )
        .child(
            div()
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("first-letter-peek-btn")
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_peek {
                                cb(window, cx);
                            }
                        })
                        .child("Peek Word"),
                )
                .child(
                    div()
                        .id("first-letter-continue-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(if stage.is_complete {
                            theme.accent
                        } else {
                            theme.bg_accent_soft
                        })
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if stage.is_complete {
                            solid_button_fg(theme)
                        } else {
                            theme.accent
                        })
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.9))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_next {
                                cb(window, cx);
                            }
                        })
                        .child(if stage.is_complete {
                            "Next Stage →"
                        } else {
                            "Skip to Quiz →"
                        }),
                ),
        )
}

fn render_reference_quiz_stage(
    stage: &ReferenceQuizStageView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_next = callbacks.on_next_stage.clone();

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("STAGE 5 · REFERENCE QUIZ"),
                )
                .when_some(stage.selected_is_correct, |d, ok| {
                    d.child(
                        div()
                            .px(px(10.0))
                            .py(px(3.0))
                            .rounded_full()
                            .bg(if ok { theme.hl_sage } else { theme.hl_rose })
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if ok { theme.success } else { theme.danger })
                            .child(if ok { "Correct ✓" } else { "Not quite" }),
                    )
                }),
        )
        .child(
            div()
                .p(px(18.0))
                .rounded(px(10.0))
                .bg(theme.bg_app)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(stage.prompt_label.clone()),
                )
                .child(
                    div()
                        .text_base()
                        .line_height(px(24.0))
                        .text_color(theme.text_primary)
                        .child(stage.prompt_text.clone()),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(stage.choices.iter().map(|choice| {
                    let choice_idx = choice.index;
                    let on_select = callbacks.on_quiz_select_choice.clone();

                    let (bg, border, fg) = if stage.answered {
                        if choice.is_correct {
                            (theme.hl_sage, theme.success, theme.success)
                        } else if choice.is_selected {
                            (theme.hl_rose, theme.danger, theme.danger)
                        } else {
                            (theme.bg_app, theme.border, theme.text_muted)
                        }
                    } else {
                        (theme.bg_app, theme.border, theme.text_primary)
                    };

                    div()
                        .id(SharedString::from(format!("quiz-choice-{choice_idx}")))
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .rounded(px(10.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .text_sm()
                        .font_weight(if choice.is_selected || (stage.answered && choice.is_correct) {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(fg)
                        .when(!stage.answered, |d| {
                            d.cursor_pointer()
                                .hover(move |s| {
                                    s.bg(theme.bg_accent_soft).border_color(theme.accent)
                                })
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_select {
                                        cb(choice_idx, window, cx);
                                    }
                                })
                        })
                        .child(choice.label.clone())
                })),
        )
        .when(stage.answered, |d| {
            d.child(
                div()
                    .pt(px(8.0))
                    .flex()
                    .justify_end()
                    .child(
                        div()
                            .id("quiz-continue-btn")
                            .px(px(16.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .bg(theme.accent)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(solid_button_fg(theme))
                            .cursor_pointer()
                            .hover(move |s| s.opacity(0.9))
                            .on_click(move |_event, window, cx| {
                                if let Some(cb) = &on_next {
                                    cb(window, cx);
                                }
                            })
                            .child("Rate Recall →"),
                    ),
            )
        })
}

fn render_rating_card(
    rating: &RatingPromptView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let prev_pct = (rating.previous_mastery.clamp(0.0, 1.0) * 100.0).round() as i32;
    let next_pct = (rating.new_mastery.clamp(0.0, 1.0) * 100.0).round() as i32;
    let delta = next_pct - prev_pct;

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .child("SPACED REPETITION RATING"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(rating.item_title.clone()),
                        )
                        .child(render_language_badge(&rating.language_badge, theme)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.text_secondary)
                        .child(format!(
                            "How effortless was your recall? Mastery {next_pct}% ({}{}%) ",
                            if delta >= 0 { "+" } else { "" },
                            delta
                        )),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .children(Sm2Rating::ALL.into_iter().map(|choice| {
                    let on_rate = callbacks.on_rate_item.clone();
                    let hint = rating.interval_hints[choice.index()].clone();
                    let (bg, border, fg) = match choice {
                        Sm2Rating::Again => (theme.hl_rose, theme.danger, theme.danger),
                        Sm2Rating::Hard => (theme.hl_gold, theme.warning, theme.warning),
                        Sm2Rating::Good => (theme.hl_sage, theme.success, theme.success),
                        Sm2Rating::Easy => (theme.hl_sky, theme.accent, theme.accent),
                    };

                    div()
                        .id(SharedString::from(format!("sm2-rate-{}", choice.label())))
                        .flex_1()
                        .min_w(px(120.0))
                        .p(px(14.0))
                        .rounded(px(10.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.88))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_rate {
                                cb(choice, window, cx);
                            }
                        })
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg)
                                .child(choice.label()),
                        )
                        .child(div().text_xs().text_color(theme.text_secondary).child(hint))
                })),
        )
}

fn render_session_complete_card(
    complete: &SessionCompleteView,
    theme: Theme,
    callbacks: &MemorizeSessionCallbacks,
) -> impl IntoElement {
    let on_freeplay = callbacks.on_continue_freeplay.clone();
    let on_dashboard = callbacks.on_return_dashboard.clone();
    let avg_acc = complete.average_accuracy_pct.clamp(0.0, 100.0).round() as u32;
    let delta = complete.mastery_delta_pct.round() as i32;

    let heading = if complete.was_daily_session {
        "Daily Session Complete"
    } else {
        "Practice Session Complete"
    };

    let subtitle = if complete.was_daily_session {
        "Every scheduled item for today has been reviewed. Continue in Freeplay whenever you want extra reps."
    } else {
        "Great work! Your fluency and mastery have been recorded."
    };

    div()
        .w_full()
        .p(px(32.0))
        .rounded(px(16.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(20.0))
        .child(
            div()
                .px(px(12.0))
                .py(px(4.0))
                .rounded_full()
                .bg(theme.hl_sage)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.success)
                .child(format!("{} day streak", complete.streak_days)),
        )
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child(heading),
        )
        .child(
            div()
                .max_w(px(460.0))
                .text_sm()
                .line_height(px(22.0))
                .text_color(theme.text_secondary)
                .child(subtitle),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(render_summary_stat(
                    "Reviewed",
                    format!("{} items", complete.items_reviewed),
                    theme,
                ))
                .child(render_summary_stat(
                    "Avg Accuracy",
                    format!("{avg_acc}%"),
                    theme,
                ))
                .child(render_summary_stat(
                    "Mastery Delta",
                    format!("{}{}%", if delta >= 0 { "+" } else { "" }, delta),
                    theme,
                )),
        )
        .child(
            div()
                .pt(px(8.0))
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    div()
                        .id("session-complete-freeplay-btn")
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(theme.accent)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(solid_button_fg(theme))
                        .cursor_pointer()
                        .hover(move |s| s.opacity(0.9))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_freeplay {
                                cb(window, cx);
                            }
                        })
                        .child("Continue to Freeplay →"),
                )
                .child(
                    div()
                        .id("session-complete-dashboard-btn")
                        .px(px(16.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &on_dashboard {
                                cb(window, cx);
                            }
                        })
                        .child("Back to Dashboard"),
                ),
        )
}

fn render_summary_stat(label: &'static str, value: String, theme: Theme) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(140.0))
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(theme.bg_app)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .child(div().text_xs().text_color(theme.text_muted).child(label))
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child(value),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_mode_labels() {
        let daily = PracticeMode::DailyInterleaved {
            current_index: 3,
            total_items: 8,
        };
        assert_eq!(daily.pill_label(), "Daily Interleaved · 3/8");
        assert_eq!(PracticeMode::Freeplay.pill_label(), "Freeplay");
    }

    #[test]
    fn practice_stages_ordered() {
        assert_eq!(PracticeStage::ALL.len(), 5);
        for (i, stage) in PracticeStage::ALL.iter().enumerate() {
            assert_eq!(stage.index(), i);
        }
        assert_eq!(PracticeStage::FirstLetter.short_label(), "1st Letters");
        assert_eq!(PracticeStage::ReferenceQuiz.short_label(), "Ref Quiz");
    }

    #[test]
    fn sm2_ratings_ordered() {
        assert_eq!(Sm2Rating::ALL.len(), 4);
        assert_eq!(Sm2Rating::Again.label(), "Again");
        assert_eq!(Sm2Rating::Hard.label(), "Hard");
        assert_eq!(Sm2Rating::Good.label(), "Good");
        assert_eq!(Sm2Rating::Easy.label(), "Easy");
    }

    #[test]
    fn sample_first_letter_session_structure() {
        let session = MemorizeSessionView::sample_first_letter();
        assert_eq!(session.language_badge, "LA");
        assert_eq!(session.active_stage, PracticeStage::FirstLetter);
        match session.content {
            SessionContentView::FirstLetter(fl) => {
                assert_eq!(fl.words.len(), 6);
                assert!(fl.words[2].is_current);
                assert!(fl.words[0].is_revealed);
                assert!(!fl.words[3].is_revealed);
            }
            _ => panic!("expected FirstLetter content"),
        }
    }
}
