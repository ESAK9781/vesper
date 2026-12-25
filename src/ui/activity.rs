//! Time spent with Vesper: counting it, and the page of the settings that
//! shows it.

use crate::memorize::LearningStage;
use crate::models::AppTab;
use crate::state::{Overlay, SettingsTab};
use crate::platform::time::Instant;
use crate::theme::Theme;
use crate::ui::BibleApp;
use crate::ui::kit::{Icon, Layout, heading, icon, section_label, segmented};
use crate::ui::pager::Page;
use crate::ui::settings::settings_page;
use crate::pace::Kind;
use crate::usage::{Area, Bar, Clock, Mark, Span, TICK, Trend, minutes};
use crate::ui::vespers_view::calendar_day;
use crate::vespers::{Part, TimeOfDay, chapter_seconds, today};
use chrono::NaiveDate;
use gpui::{
    AnyElement, ClickEvent, Context, DispatchPhase, Div, IntoElement, MouseDownEvent, MouseMoveEvent,
    ParentElement, ScrollEvent, SharedString, Styled, Subscription, Window, canvas, div, prelude::*, px,
};
use std::time::Duration;

/// How long someone may read without touching anything. Prayer is stiller than
/// reading, and practice asks for an answer more often. A phone darkens by
/// itself long before.
const PRAYER_PATIENCE: Duration = Duration::from_secs(600);
const READING_PATIENCE: Duration = Duration::from_secs(180);
const PRACTICE_PATIENCE: Duration = Duration::from_secs(90);
/// Most that is lost when the app is closed by force.
const SAVE_EVERY: Duration = Duration::from_secs(30);

pub struct Activity {
    clock: Clock,
    saved: Instant,
    unsaved: bool,
    /// The day and the time of day on screen.
    hour: (NaiveDate, TimeOfDay),
    /// The chapter open in Read, and the seconds spent on it.
    chapter: Option<(String, u16, u32)>,
    span: Span,
    /// The bar pointed at.
    picked: Option<usize>,
    _subscriptions: [Subscription; 5],
}

impl Activity {
    pub(super) fn new(window: &mut Window, cx: &mut Context<BibleApp>) -> Self {
        let now = Instant::now();
        let clock = Clock::new(now, in_front(window));
        let input = clock.input.clone();
        let subscriptions = [
            cx.observe_window_activation(window, |app, window, _| app.come_or_go(window)),
            // The last a phone lets a page do before it may be closed.
            cx.observe_window_visibility(window, |app, _, window, _| app.come_or_go(window)),
            cx.intercept_keystrokes(move |_, _, _| input.set(Instant::now())),
            // What was counted since the last save is not lost with the app.
            cx.on_app_quit(|app, _| {
                app.count_time();
                app.save_activity();
                async {}
            }),
            // Nor with its window, which on a Mac closes without quitting.
            cx.on_release(|app, _| {
                app.count_time();
                app.save_activity();
            }),
        ];
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let tick = this.update_in(cx, |app, window, cx| {
                    app.count_time();
                    let now = Instant::now();
                    app.activity.clock.set_in_front(in_front(window), now);
                    if now.saturating_duration_since(app.activity.saved) >= SAVE_EVERY {
                        app.save_activity();
                    }
                    // A page left open greets the next part of the day, and the
                    // page of the time spent keeps up with it.
                    let hour = (calendar_day(), TimeOfDay::now());
                    let watched = app.state.overlay == Some(Overlay::Settings(SettingsTab::Activity));
                    if std::mem::replace(&mut app.activity.hour, hour) != hour || watched {
                        cx.notify();
                    }
                });
                if tick.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            clock,
            saved: now,
            unsaved: false,
            hour: (calendar_day(), TimeOfDay::now()),
            chapter: None,
            span: Span::default(),
            picked: None,
            _subscriptions: subscriptions,
        }
    }

    /// Notices the pointer and fingers wherever they are, without drawing
    /// anything.
    pub(super) fn watch(&self) -> impl IntoElement + use<> {
        let input = self.clock.input.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let (moved, pressed, scrolled) = (input.clone(), input.clone(), input);
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, _| note(&moved, phase));
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| note(&pressed, phase));
                window.on_mouse_event(move |_: &ScrollEvent, phase, _, _| note(&scrolled, phase));
            },
        )
        .absolute()
        .size_0()
    }
}

/// Whether the reader has Vesper before them. A browser may say that a page
/// being read is without focus, and phones do, so there it only has to be on
/// screen.
fn in_front(window: &Window) -> bool {
    if cfg!(target_family = "wasm") { window.is_visible() } else { window.is_window_active() }
}

fn note(input: &std::cell::Cell<Instant>, phase: DispatchPhase) {
    if phase == DispatchPhase::Capture {
        input.set(Instant::now());
    }
}

impl BibleApp {
    /// The window came to the front or left it.
    fn come_or_go(&mut self, window: &Window) {
        self.count_time();
        self.activity.clock.set_in_front(in_front(window), Instant::now());
        self.save_activity();
    }

    /// Books the time since the last call to where the reader is. Called every
    /// few seconds and before going anywhere else.
    pub(super) fn count_time(&mut self) {
        let (area, patience) = match self.state.active_tab {
            AppTab::Vespers => (Area::Vespers, PRAYER_PATIENCE),
            AppTab::Read | AppTab::Search | AppTab::Places => (Area::Read, READING_PATIENCE),
            AppTab::Memorize => (Area::Memorize, PRACTICE_PATIENCE),
        };
        let seconds = self.activity.clock.take(Instant::now(), patience);
        self.book_time(area, seconds);
    }

    pub(super) fn book_time(&mut self, area: Area, seconds: u32) {
        if seconds == 0 {
            return;
        }
        self.state.usage.add_time(today(), area, seconds);
        self.activity.unsaved = true;
        // Time in the settings or a commentary says nothing about the text.
        if self.state.overlay.is_some() || self.state.commentary_open {
            return;
        }
        let verse_page = area == Area::Vespers
            && !self.state.within_vespers()
            && self.tonight.pager.page() == Page::Verse;
        let step = match self.state.office_place {
            Some(place) if area == Area::Vespers => Some(place.step),
            None if verse_page => Some(0),
            _ => None,
        };
        let steps = self.state.vespers.today.as_mut().map(|t| &mut t.steps);
        if let Some(step) = step.and_then(|at| steps?.get_mut(at))
            && !step.done
            && (!verse_page || step.part == Part::Verse)
        {
            step.spent += seconds;
        }
        if area == Area::Read || self.state.daily_chapter {
            self.count_chapter(seconds);
        }
    }

    /// A chapter has been read once half the time it takes was spent on it.
    fn count_chapter(&mut self, seconds: u32) {
        let Some((book, number)) = self.state.current_chapter().map(|c| (c.book_id.clone(), c.number)) else {
            return;
        };
        let before = match &self.activity.chapter {
            Some((b, n, spent)) if *b == book && *n == number => *spent,
            _ => 0,
        };
        let enough = self.state.vespers.pace.seconds(Kind::Reading, chapter_seconds(&book, number)) / 2;
        if before < enough && before + seconds >= enough {
            self.state.usage.add_chapters(today(), 1);
        }
        self.activity.chapter = Some((book, number, before + seconds));
    }

    pub(super) fn save_activity(&mut self) {
        self.activity.saved = Instant::now();
        if std::mem::take(&mut self.activity.unsaved) {
            self.state.usage.save(today());
            // The time spent on a part of the office is kept with it.
            self.state.vespers.save();
        }
    }

    /// Shows another length of time on the activity page.
    pub fn show_activity(&mut self, span: Span, cx: &mut Context<Self>) {
        self.activity.span = span;
        self.activity.picked = None;
        cx.notify();
    }

    fn pick_bar(&mut self, bar: Option<usize>, cx: &mut Context<Self>) {
        if self.activity.picked != bar {
            self.activity.picked = bar;
            cx.notify();
        }
    }

    pub(super) fn activity_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let date = today();
        let span = self.activity.span;
        let trend = self.state.usage.trend(span, date);
        let spans = Span::ALL.map(|s| (s, SharedString::from(s.label())));
        let group = |label: &'static str| {
            div().flex().flex_col().gap(px(10.0)).child(section_label(label, layout, theme))
        };
        let small = |text: String| {
            div()
                .text_size(layout.small_text())
                .line_height(px(if layout.phone { 19.0 } else { 17.0 }))
                .text_color(theme.text_muted)
                .child(text)
        };
        let row = |name: &'static str, value: String| {
            div()
                .py(px(if layout.phone { 9.0 } else { 7.0 }))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .justify_between()
                .text_size(layout.ui_text())
                .child(div().text_color(theme.text_secondary).child(name))
                .child(div().text_color(theme.text_primary).child(value))
        };

        let headline = match trend.average {
            0 => "No time yet".to_string(),
            average => format!("{} a day", length(average)),
        };
        let time = group("Time")
            .child(segmented("activity-span", &spans, span, layout, theme, cx, |app, span, cx| {
                app.show_activity(span, cx);
            }))
            .child(
                div()
                    .pt(px(4.0))
                    .child(heading(headline, 24.0, theme))
                    .child(small(comparison(&trend, span))),
            )
            .child(self.chart(&trend, layout, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(row("Vespers", length(trend.total.vespers)))
                    .child(row("Read", length(trend.total.read)))
                    .child(row("Memorize", length(trend.total.memorize))),
            );

        let deck = &self.state.memorize_data.deck.items;
        let known = deck.iter().filter(|i| i.review.current_stage == LearningStage::FromMemory).count();
        let finished = group("Finished in this time").child(
            div()
                .flex()
                .flex_col()
                .child(row("Offices", trend.total.offices.to_string()))
                .child(row("Chapters read", trend.total.chapters.to_string()))
                .child(row("Passages reviewed", trend.total.passages.to_string()))
                .when(!deck.is_empty(), |d| {
                    d.child(row("Passages memorized so far", format!("{known} of {}", deck.len())))
                }),
        );

        settings_page("settings-activity", layout)
            .child(self.streak_group(date, layout))
            .child(time)
            .child(finished)
            .child(small(
                "Time counts while Vesper is open in front of you. All of this stays on this device; \
                 nobody else can see it."
                    .into(),
            ))
            .into_any_element()
    }

    fn streak_group(&self, date: NaiveDate, layout: Layout) -> Div {
        let theme = self.state.theme;
        let streak = self.state.usage.streak(date);
        let marks = self.state.usage.marks(date, if layout.phone { 7 } else { 14 });
        let title = match streak.current {
            0 => "A new start".to_string(),
            1 => "1 day".into(),
            days => format!("{days} days in a row"),
        };
        let forgiven = marks.iter().rev().take(7).find(|(_, mark)| *mark == Mark::Forgiven);
        let mut detail = match (streak.kept_today, streak.current) {
            (true, _) => "Today is kept.".to_string(),
            (false, 0) => "An office, a memorize session or five minutes of reading keep a day.".into(),
            (false, _) => "Today is still open.".into(),
        };
        match forgiven {
            Some((day, _)) => detail.push_str(&format!(" {} was missed and is forgiven.", day.format("%A"))),
            None if streak.current > 0 => detail.push_str(" One missed day in seven is forgiven."),
            None => {}
        }
        if streak.longest > streak.current.max(1) {
            detail.push_str(&format!(" Your longest was {} days.", streak.longest));
        }
        let size = 26.0;
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_label("Days", layout, theme))
            .child(heading(title, 24.0, theme))
            .child(div().flex().justify_between().children(marks.into_iter().map(|(day, mark)| {
                let ring = div().size(px(size)).rounded_full().flex().items_center().justify_center();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(5.0))
                    .child(match mark {
                        Mark::Kept => ring.bg(theme.rubric).child(icon(Icon::Check, 15.0, theme.on_rubric())),
                        Mark::Forgiven => ring
                            .border_1()
                            .border_color(theme.rubric)
                            .child(div().size(px(6.0)).rounded_full().bg(theme.rubric)),
                        Mark::Open => ring.border_1().border_color(theme.text_muted),
                        Mark::Missed => ring.child(div().w(px(9.0)).h(px(1.5)).bg(theme.text_muted)),
                    })
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(if day == date { theme.text_primary } else { theme.text_muted })
                            .child(day.format("%a").to_string()),
                    )
            })))
            .child(
                div()
                    .text_size(layout.small_text())
                    .line_height(px(if layout.phone { 19.0 } else { 17.0 }))
                    .text_color(theme.text_muted)
                    .child(detail),
            )
    }

    /// Minutes a day as bars. Pointing at one, or tapping it, says what it is.
    fn chart(&self, trend: &Trend, layout: Layout, cx: &mut Context<Self>) -> Div {
        const HEIGHT: f32 = 128.0;
        const SCALE_WIDTH: f32 = 30.0;
        let theme: Theme = self.state.theme;
        let span = self.activity.span;
        let count = trend.bars.len();
        let top = scale(trend.bars.iter().map(|b| b.seconds).max().unwrap_or(0));
        let picked = self.activity.picked.filter(|i| *i < count);
        let line = |share: f32| {
            let minutes = (top as f32 * share) as u32;
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(HEIGHT * (1.0 - share)))
                .h(px(1.0))
                .bg(theme.border)
                .when(share > 0.0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(-SCALE_WIDTH))
                            .top(px(-7.0))
                            .w(px(SCALE_WIDTH - 5.0))
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(theme.text_muted)
                            .child(minutes.to_string()),
                    )
                })
        };
        let bars = trend.bars.iter().enumerate().map(|(i, bar)| {
            let share = bar.seconds as f32 / (top * 60) as f32;
            // A little use still shows.
            let height = if bar.seconds == 0 { 0.0 } else { (HEIGHT * share).max(3.0) };
            let ink = theme.rubric.opacity(if picked.is_none_or(|p| p == i) { 1.0 } else { 0.45 });
            div()
                .id(("activity-bar", i))
                .aria_label(describe(bar, span))
                .flex_1()
                .min_w_0()
                .h_full()
                .px(px(if span == Span::Month { 1.0 } else { 3.0 }))
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .on_hover(cx.listener(move |app, over: &bool, _, cx| {
                    if *over {
                        app.pick_bar(Some(i), cx);
                    } else if app.activity.picked == Some(i) {
                        app.pick_bar(None, cx);
                    }
                }))
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.pick_bar(Some(i), cx)))
                .child(div().w_full().max_w(px(26.0)).h(px(height)).rounded_t(px(4.0)).bg(ink))
        });
        let labels = trend.bars.iter().enumerate().map(|(i, bar)| {
            let text = match span {
                Span::Week => Some(bar.from.format("%a").to_string()),
                Span::Month => ((count - 1 - i) % 7 == 0).then(|| bar.from.format("%-d %b").to_string()),
                Span::Year => Some(bar.from.format("%b").to_string().chars().take(1).collect()),
            };
            div().flex_1().min_w_0().flex().justify_center().children(text.map(|text| {
                div().flex_shrink_0().whitespace_nowrap().child(text)
            }))
        });
        let shown = picked.and_then(|i| trend.bars.get(i)).or(trend.bars.last());
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(layout.small_text())
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .children(shown.map(|bar| describe(bar, span))),
            )
            .child(
                div()
                    .relative()
                    .mt(px(4.0))
                    .mr(px(SCALE_WIDTH))
                    .h(px(HEIGHT))
                    .children([1.0, 0.5, 0.0].map(line))
                    .child(div().relative().size_full().flex().children(bars)),
            )
            .child(
                div()
                    .mr(px(SCALE_WIDTH))
                    .flex()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(theme.text_muted)
                    .children(labels),
            )
    }
}

/// "45 min" or "2 h 5 min".
fn length(seconds: u32) -> String {
    match minutes(seconds) {
        m @ 0..60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

/// The minutes at the top of the chart: a round number with a round half.
fn scale(most_seconds: u32) -> u32 {
    let most = most_seconds.div_ceil(60);
    [10, 20, 30, 40, 60, 90, 120, 180, 240, 360, 480]
        .into_iter()
        .find(|top| *top >= most)
        .unwrap_or(1440)
}

fn describe(bar: &Bar, span: Span) -> String {
    match span {
        Span::Year => format!("{}: {} a day", bar.from.format("%B %Y"), length(bar.seconds)),
        _ => format!("{}: {}", bar.from.format("%A, %-d %B"), length(bar.seconds)),
    }
}

fn comparison(trend: &Trend, span: Span) -> String {
    let before = match span {
        Span::Week => "the 7 days before",
        Span::Month => "the 30 days before",
        Span::Year => "the year before",
    };
    match trend.change {
        None if trend.average == 0 => "Your time will show here from today on.".into(),
        None => "On average".into(),
        Some(change) if change.abs() < 30 => format!("About the same as in {before}"),
        Some(change) => {
            let way = if change > 0 { "more" } else { "less" };
            format!("{} {way} than in {before}", length(change.unsigned_abs() as u32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_scales_are_round() {
        assert_eq!([0, 20, 90, 3600, 7500].map(length), ["0 min", "1 min", "2 min", "1 h", "2 h 5 min"]);
        assert_eq!([0, 601, 3600, 90_000].map(scale), [10, 20, 60, 1440]);
    }
}
