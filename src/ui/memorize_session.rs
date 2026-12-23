//! The practice screen: a passage above, and below it, always in the same
//! place, whatever there is to do about it.

use crate::theme::{DISPLAY_FONT, Theme};
use crate::ui::animation::{AnimatedValue, Easing};
use crate::ui::flow::is_rtl;
use crate::ui::kit::{
    ButtonLook, Icon, Layout, TRANSPARENT, heading, icon, icon_button, primary_button, quiet_button,
};
use crate::ui::memorize_view::render_language_badge;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement,
    ParentElement, ScrollHandle, SharedString, Styled, Window, canvas, div, point, prelude::*, px,
    relative,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const TEXT_SIZE: f32 = 21.0;
const LINE_HEIGHT: f32 = 33.0;
/// Moving to another item, exercise or the end.
const TURN: Duration = Duration::from_millis(240);
/// The answer to a tap.
const ANSWER: Duration = Duration::from_millis(200);

/// The five steps to knowing a passage by heart.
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
            PracticeStage::Cloze => "Blanks",
            PracticeStage::PhraseOrder => "Phrases",
            PracticeStage::FirstLetter => "Letters",
            PracticeStage::ReferenceQuiz => "Quiz",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Everything that can be done on the practice screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeAction {
    Exit,
    Stage(PracticeStage),
    /// One of the answers offered.
    Choose(usize),
    /// A letter, typed or tapped.
    Letter(char),
    /// Shows one word.
    Peek,
    /// Shows all that is still hidden.
    ShowRest,
    Next,
    /// Goes on with free practice after the end.
    KeepGoing,
}

pub type OnPractice = Rc<dyn Fn(PracticeAction, &mut Window, &mut App)>;

/// How a piece of the passage looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    Hidden,
    /// Hidden, and asked for right now.
    Current,
    /// Filled in by the learner.
    Right,
    /// Typed or placed by the learner: part of the text again.
    Settled,
    /// Not known.
    Missed,
}

/// Pieces that stay together on a line, such as a word and its comma.
pub type Unit = Vec<(String, Look)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionView {
    pub label: String,
    /// Known once answered: whether this is the right one, or the wrong one chosen.
    pub verdict: Option<bool>,
}

/// What the learner works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tray {
    /// Nothing but moving on.
    Next,
    Options {
        options: Vec<OptionView>,
        /// Whole lines rather than single words.
        lines: bool,
        /// Which question of the exercise this is.
        step: usize,
    },
    Letters {
        keys: Vec<Vec<char>>,
        /// Not in every keyboard's alphabet, so the keys are always shown.
        always: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseView {
    pub passage: Vec<Unit>,
    /// Where the passage is from, unless that is the question.
    pub caption: Option<String>,
    pub hint: String,
    /// What was just missed, shown in place of the hint.
    pub missed: Option<String>,
    pub counter: Option<String>,
    pub tray: Tray,
    /// Label of the button that gives the answer.
    pub help: Option<(&'static str, PracticeAction)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultView {
    pub all_right: bool,
    pub title: String,
    /// When it comes back.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionContentView {
    Exercise(ExerciseView, Option<ResultView>),
    Complete {
        was_daily: bool,
        items: usize,
        right_pct: Option<u32>,
        streak_days: u32,
    },
}

/// Keeps the word asked for in sight.
#[derive(Clone, Default)]
pub struct Follow {
    pub scroll: ScrollHandle,
    motion: Rc<RefCell<Option<(usize, AnimatedValue)>>>,
}

impl std::fmt::Debug for Follow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Follow")
    }
}

impl Follow {
    /// An invisible marker inside the current word, which is number `at`.
    fn marker(&self, at: usize) -> impl IntoElement {
        let this = self.clone();
        canvas(
            move |bounds, window, _| {
                let view = this.scroll.bounds();
                let offset = this.scroll.offset();
                let mut motion = this.motion.borrow_mut();
                if motion.as_ref().is_none_or(|(last, _)| *last != at) {
                    let mut to = AnimatedValue::new(offset.y.into(), TURN, Easing::EaseOutCubic);
                    let margin = px(LINE_HEIGHT);
                    if bounds.bottom() + margin > view.bottom() || bounds.top() < view.top() + margin {
                        // A third of the way down, so that what follows shows too.
                        let wanted = offset.y + view.top() + view.size.height / 3.0 - bounds.top();
                        to.set_target(wanted.clamp(-this.scroll.max_offset().y, px(0.0)).into());
                    }
                    *motion = Some((at, to));
                }
                if let Some((_, to)) = motion.as_mut()
                    && to.is_animating()
                {
                    this.scroll.set_offset(point(offset.x, px(to.sample(window))));
                    // The offset counts from the next frame on, the last one included.
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

#[derive(Clone)]
pub struct MemorizeSessionView {
    pub layout: Layout,
    /// Part of the evening office, which has its own header.
    pub embedded: bool,
    /// Where in the session this is, such as "3 of 8".
    pub place: String,
    /// `0.0..=1.0`
    pub progress: f32,
    /// Empty while it would give the answer away.
    pub title: String,
    pub language_badge: String,
    pub stage: PracticeStage,
    /// Stages below this one are done.
    pub reached: PracticeStage,
    pub content: SessionContentView,
    /// Changes whenever something else is shown.
    pub turn: u64,
    /// Counts wrong letters, each of which shakes the word.
    pub slips: usize,
    pub follow: Follow,
}

fn on_click(on: &OnPractice, action: PracticeAction) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |_, window, cx| on(action, window, cx)
}

/// Lets something appear with a small rise.
fn appear(
    element: Div,
    id: impl Into<ElementId>,
    duration: Duration,
    rise: f32,
) -> impl IntoElement {
    element.relative().with_animation(
        id,
        Animation::new(duration).with_easing(|t| Easing::EaseOutCubic.apply(t)),
        move |d, t| d.opacity(t).top(px(rise * (1.0 - t))),
    )
}

pub fn render_memorize_session(
    view: &MemorizeSessionView,
    theme: Theme,
    on: &OnPractice,
) -> impl IntoElement {
    let phone = view.layout.phone;
    let turn = view.turn as usize;
    let column = |d: Div| d.w_full().max_w(px(680.0)).mx_auto().px(px(if phone { 14.0 } else { 24.0 }));
    let slide = |d: Div, id: &'static str| {
        d.relative().with_animation(
            (id, turn),
            Animation::new(TURN).with_easing(|t| Easing::EaseOutCubic.apply(t)),
            |d, t| d.opacity(t).left(px(28.0 * (1.0 - t))),
        )
    };

    let (main, tray) = match &view.content {
        SessionContentView::Exercise(exercise, result) => (
            render_passage_card(view, exercise, theme).into_any_element(),
            Some(render_tray(view, exercise, result.as_ref(), theme, on)),
        ),
        SessionContentView::Complete { was_daily, items, right_pct, streak_days } => (
            render_complete(*was_daily, *items, *right_pct, *streak_days, view.layout, theme, on)
                .into_any_element(),
            None,
        ),
    };

    div()
        .flex_1()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(theme.bg_app)
        .text_color(theme.text_primary)
        .when(!view.embedded, |d| d.child(render_header(view, theme, on)))
        .when(tray.is_some(), |d| {
            d.child(
                column(div())
                    .flex_shrink_0()
                    .pt(px(if phone { 8.0 } else { 20.0 }))
                    .child(render_stages(view, theme, on)),
            )
        })
        .child(
            div()
                .id(("practice-scroll", turn))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&view.follow.scroll)
                .child(slide(column(div()).py(px(if phone { 12.0 } else { 20.0 })).child(main), "practice")),
        )
        .children(tray.map(|tray| {
            div()
                .w_full()
                .flex_shrink_0()
                .bg(theme.bg_header)
                .border_t_1()
                .border_color(theme.border)
                .child(slide(
                    column(div())
                        .pt(px(if phone { 6.0 } else { 14.0 }))
                        .pb(px(if phone { 12.0 } else { 22.0 }))
                        .child(tray),
                    "practice-tray",
                ))
        }))
}

fn render_header(view: &MemorizeSessionView, theme: Theme, on: &OnPractice) -> impl IntoElement {
    let layout = view.layout;
    div()
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_header)
        .child(
            div()
                .w_full()
                .h(px(52.0))
                .px(px(if layout.phone { 8.0 } else { 20.0 }))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    icon_button("practice-exit", Icon::Close, "Stop", false, layout, theme)
                        .on_click(on_click(on, PracticeAction::Exit)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(17.0))
                        .child(view.title.clone()),
                )
                .when(!view.language_badge.is_empty(), |d| {
                    d.child(render_language_badge(&view.language_badge, theme))
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .pr(px(6.0))
                        .text_size(layout.small_text())
                        .text_color(theme.text_secondary)
                        .child(view.place.clone()),
                ),
        )
        .child(
            div().w_full().h(px(3.0)).bg(theme.bg_surface_hover).child(
                div()
                    .h_full()
                    .w(relative(view.progress.clamp(0.0, 1.0)))
                    .rounded_r_full()
                    .bg(theme.rubric),
            ),
        )
}

/// The five steps, each with a line that is filled once it is behind.
fn render_stages(view: &MemorizeSessionView, theme: Theme, on: &OnPractice) -> impl IntoElement {
    let settled = matches!(&view.content, SessionContentView::Exercise(_, Some(_)));
    div().w_full().flex().gap(px(6.0)).children(PracticeStage::ALL.map(|stage| {
        let active = stage == view.stage;
        let done = stage.index() < view.reached.index();
        div()
            .id(("practice-stage", stage.index()))
            .flex_1()
            .h(view.layout.target())
            .flex()
            .flex_col()
            .justify_between()
            .items_center()
            .text_size(view.layout.small_text())
            .text_color(if active { theme.rubric } else { theme.text_secondary })
            .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(!settled && !active, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.text_color(theme.rubric))
                    .on_click(on_click(on, PracticeAction::Stage(stage)))
            })
            .child(div().flex_1().flex().items_center().child(stage.short_label()))
            .child(div().w_full().h(px(3.0)).rounded_full().bg(if active {
                theme.rubric
            } else if done {
                theme.rubric.opacity(0.4)
            } else {
                theme.border
            }))
    }))
}

fn render_passage_card(
    view: &MemorizeSessionView,
    exercise: &ExerciseView,
    theme: Theme,
) -> impl IntoElement {
    div()
        .w_full()
        .p(px(if view.layout.phone { 18.0 } else { 26.0 }))
        .rounded(px(14.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(render_passage(view, &exercise.passage, theme))
        .when_some(exercise.caption.clone(), |d, caption| {
            d.child(
                div()
                    .text_size(view.layout.small_text())
                    .text_color(theme.text_muted)
                    .child(caption),
            )
        })
}

fn render_passage(view: &MemorizeSessionView, units: &[Unit], theme: Theme) -> AnyElement {
    let rtl = units.iter().flatten().any(|(text, _)| is_rtl(text));
    let base = div()
        .w_full()
        .font_family(DISPLAY_FONT)
        .text_size(px(TEXT_SIZE))
        .line_height(px(LINE_HEIGHT));
    if !rtl && units.iter().flatten().all(|(_, look)| *look == Look::Plain) {
        let words: Vec<String> =
            units.iter().map(|u| u.iter().map(|(text, _)| text.as_str()).collect()).collect();
        return base.child(words.join(" ")).into_any_element();
    }
    let turn = view.turn as usize;
    let mut number = 0;
    base.flex()
        .flex_wrap()
        .when(rtl, |d| d.flex_row_reverse())
        .gap_x(px(5.5))
        .children(units.iter().map(|unit| {
            div().flex().max_w_full().when(rtl, |d| d.flex_row_reverse()).children(unit.iter().map(
                |(text, look)| {
                    number += 1;
                    render_piece(view, text, *look, turn, number, theme)
                },
            ))
        }))
        .into_any_element()
}

fn render_piece(
    view: &MemorizeSessionView,
    text: &str,
    look: Look,
    turn: usize,
    number: usize,
    theme: Theme,
) -> AnyElement {
    let text = text.to_string();
    // Hidden words keep their place, so that nothing moves when they appear.
    let line = |color| {
        div().absolute().left_0().right_0().bottom(px(5.0)).h(px(2.0)).rounded_full().bg(color)
    };
    let id = SharedString::from(format!("piece-{turn}-{number}"));
    match look {
        Look::Plain => div().min_w_0().child(text).into_any_element(),
        Look::Hidden => div()
            .relative()
            .text_color(TRANSPARENT)
            .child(text)
            .child(line(theme.text_muted.opacity(0.45)))
            .into_any_element(),
        Look::Current => {
            let slips = view.slips;
            let word = div()
                .relative()
                .rounded(px(5.0))
                .bg(if slips > 0 { theme.hl_rose } else { theme.rubric_soft })
                .text_color(TRANSPARENT)
                .child(text)
                .child(line(theme.rubric))
                .child(view.follow.marker(number));
            if slips == 0 {
                return word.into_any_element();
            }
            word.with_animation(
                ("slip", slips),
                Animation::new(Duration::from_millis(260)),
                |d, t| d.left(px((t * std::f32::consts::TAU * 2.0).sin() * 4.0 * (1.0 - t))),
            )
            .into_any_element()
        }
        Look::Settled => appear(div().child(text), id, ANSWER, 5.0).into_any_element(),
        Look::Right => {
            appear(div().text_color(theme.success).child(text), id, ANSWER, 5.0).into_any_element()
        }
        Look::Missed => appear(
            div()
                .rounded(px(5.0))
                .bg(theme.hl_rose)
                .text_color(theme.danger)
                .child(text),
            id,
            ANSWER,
            5.0,
        )
        .into_any_element(),
    }
}

fn render_tray(
    view: &MemorizeSessionView,
    exercise: &ExerciseView,
    result: Option<&ResultView>,
    theme: Theme,
    on: &OnPractice,
) -> AnyElement {
    let (layout, phone, turn) = (view.layout, view.layout.phone, view.turn as usize);
    let missed = exercise.missed.is_some();
    let hint = div()
        .w_full()
        .min_h(px(if phone { 44.0 } else { 34.0 }))
        .flex()
        .items_center()
        .gap(px(10.0))
        .text_size(layout.ui_text())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(if missed { theme.danger } else { theme.text_secondary })
                .child(exercise.missed.clone().unwrap_or_else(|| exercise.hint.clone())),
        )
        .when_some(exercise.counter.clone(), |d, counter| {
            d.child(div().flex_shrink_0().text_color(theme.text_muted).child(counter))
        })
        .when_some(exercise.help, |d, (label, action)| {
            d.child(
                div()
                    .id("practice-help")
                    .h(layout.target())
                    .px(px(8.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .rounded(px(8.0))
                    .text_color(theme.text_primary)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(theme.rubric))
                    .on_click(on_click(on, action))
                    .child(label),
            )
        });
    let next = |label: &'static str| {
        primary_button("practice-next", label, layout, theme).on_click(on_click(on, PracticeAction::Next))
    };

    let options = |options: &[OptionView], lines: bool, step: usize| {
        appear(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .children(options.iter().enumerate().map(|(i, option)| {
                    render_option(option, i, options.len(), lines, layout, theme, on)
                })),
            SharedString::from(format!("options-{turn}-{step}")),
            ANSWER,
            6.0,
        )
    };

    let column = div().w_full().flex().flex_col().gap(px(8.0));
    let Some(result) = result else {
        return match &exercise.tray {
            Tray::Next => column
                .flex_row()
                .items_center()
                .child(hint)
                .child(next("Next")),
            Tray::Options { options: list, lines, step } => {
                column.child(hint).child(options(list, *lines, *step))
            }
            Tray::Letters { keys, always } => column
                .child(hint)
                .when(phone || *always, |d| d.child(render_keys(keys, phone, theme, on))),
        }
        .into_any_element();
    };

    let summary = div()
        .w_full()
        .min_h(px(if phone { 60.0 } else { 48.0 }))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .size(px(32.0))
                .flex_shrink_0()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if result.all_right { theme.hl_sage } else { theme.hl_rose })
                .child(if result.all_right {
                    icon(Icon::Check, 18.0, theme.success).into_any_element()
                } else {
                    icon(Icon::Refresh, 17.0, theme.danger).into_any_element()
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(18.0))
                        .child(result.title.clone()),
                )
                .child(
                    div()
                        .text_size(layout.small_text())
                        .text_color(theme.text_secondary)
                        .child(result.detail.clone()),
                ),
        )
        .when(!result.all_right, |d| d.child(next("Next")));
    column
        // The right answer of a quiz is among the answers offered.
        .map(|d| match &exercise.tray {
            Tray::Options { options: list, lines, step } => d.child(options(list, *lines, *step)),
            _ => d,
        })
        .child(appear(summary, ("practice-result", turn), ANSWER, 8.0))
        .into_any_element()
}

fn render_option(
    option: &OptionView,
    index: usize,
    count: usize,
    lines: bool,
    layout: Layout,
    theme: Theme,
    on: &OnPractice,
) -> impl IntoElement {
    let phone = layout.phone;
    let answered = option.verdict.is_some();
    // Two to a row for words on a phone, and for lines on a desktop.
    let width = match (phone, lines) {
        (true, true) => px(300.0),
        (true, false) => px(140.0),
        (false, true) => px(250.0),
        (false, false) => px(130.0),
    };
    div()
        .id(("practice-option", index))
        .flex_1()
        .flex_basis(width)
        .min_w(width)
        .min_h(px(if phone { 48.0 } else { 44.0 }))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(if lines { 16.0 } else { 18.0 }))
        .line_height(px(21.0))
        .map(|d| match option.verdict {
            None => d.quiet_look(theme).on_click(on_click(on, PracticeAction::Choose(index))),
            Some(right) => d
                .font_family(DISPLAY_FONT)
                .font_weight(FontWeight::MEDIUM)
                .border_1()
                .bg(if right { theme.hl_sage } else { theme.hl_rose })
                .border_color(if right { theme.success } else { theme.danger })
                .text_color(if right { theme.success } else { theme.danger }),
        })
        .when(!phone && !answered && count > 1, |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child((index + 1).to_string()),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(!lines, |d| d.text_center())
                .when(lines && is_rtl(&option.label), |d| d.text_right())
                .child(option.label.clone()),
        )
        .when(option.verdict == Some(true), |d| d.child(icon(Icon::Check, 16.0, theme.success)))
        .when(option.verdict == Some(false), |d| d.child(icon(Icon::Close, 15.0, theme.danger)))
}

/// Letter keys for screens without a keyboard, or with another alphabet.
fn render_keys(keys: &[Vec<char>], phone: bool, theme: Theme, on: &OnPractice) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .children(keys.iter().map(|row| {
            div().w_full().flex().justify_center().gap(px(4.0)).children(row.iter().map(|&letter| {
                div()
                    .id(("letter", letter as usize))
                    .flex_1()
                    .max_w(px(if phone { 36.0 } else { 44.0 }))
                    .h(px(46.0))
                    .rounded(px(7.0))
                    .bg(theme.bg_surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(19.0))
                    .text_color(theme.text_primary)
                    .cursor_pointer()
                    .active(move |s| s.bg(theme.rubric_soft))
                    .on_click(on_click(on, PracticeAction::Letter(letter)))
                    .child(letter.to_string())
            }))
        }))
}

fn render_complete(
    was_daily: bool,
    items: usize,
    right_pct: Option<u32>,
    streak_days: u32,
    layout: Layout,
    theme: Theme,
    on: &OnPractice,
) -> impl IntoElement {
    let passages = if items == 1 { "1 passage".to_string() } else { format!("{items} passages") };
    let summary = match right_pct {
        Some(pct) => format!("{passages}, {pct}% right"),
        None => passages,
    };
    div()
        .w_full()
        .pt(px(if layout.phone { 96.0 } else { 130.0 }))
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .gap(px(12.0))
        .child(
            div()
                .size(px(56.0))
                .mb(px(8.0))
                .rounded_full()
                .bg(theme.rubric_soft)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Check, 28.0, theme.rubric)),
        )
        .child(heading(if was_daily { "Done for today" } else { "Practice finished" }, 30.0, theme))
        .child(div().text_size(px(16.0)).text_color(theme.text_secondary).child(summary))
        .when(was_daily && streak_days > 1, |d| {
            d.child(
                div()
                    .text_size(layout.ui_text())
                    .text_color(theme.text_muted)
                    .child(format!("{streak_days} days in a row")),
            )
        })
        .child(
            div()
                .pt(px(18.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    quiet_button("practice-more", "Keep practising", layout, theme)
                        .h(px(if layout.phone { 50.0 } else { 40.0 }))
                        .on_click(on_click(on, PracticeAction::KeepGoing)),
                )
                .child(
                    primary_button("practice-done", "Done", layout, theme)
                        .on_click(on_click(on, PracticeAction::Exit)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_stages_ordered() {
        for (i, stage) in PracticeStage::ALL.iter().enumerate() {
            assert_eq!(stage.index(), i);
        }
    }
}
