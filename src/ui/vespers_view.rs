//! Vespers on screen: tonight's page, the office itself, and its settings.

use crate::memorize::prayers::{builtin_prayers, find_prayer};
use crate::memorize::scheduler::ActiveSession;
use crate::models::{AppTab, LanguageCode, PassageRef, TranslationInfo, Verse};
use crate::parallel::{align, counterpart_chapters};
use crate::state::{ActiveExercise, OfficePlace, Overlay};
use crate::theme::{DISPLAY_FONT, Theme};
use crate::ui::BibleApp;
use crate::ui::flow::{Column, Type, VerseInk, blocks, rtl_wrapped};
use crate::ui::kit::{
    Icon, Layout, Sheet, heading, icon, icon_button, quiet_button, section_label,
    segmented, stepper, switch,
};
use crate::ui::ornaments::render_foliate_divider;
use crate::ui::paintings::on_painting;
use crate::ui::reader::language_name;
use crate::ui::study_panels::format_passage_ref;
use crate::vespers::{DailyVerse, Part, Plan, Preset, Step, office_date, verse_of_the_day};
use chrono::{Local, NaiveDate, Timelike, Utc};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    Window, div, prelude::*, px, relative,
};

/// The verse of the day in the reader's own translation.
#[derive(Debug, Clone)]
pub struct DailyText {
    date: NaiveDate,
    translation: String,
    pub text: String,
    pub reference: PassageRef,
    pub label: String,
    /// Name of the translation the text is from.
    pub source: String,
}

/// In the King James numbering used by the plans, except in name.
const PLAN_NUMBERING: &str = "eng_kjv";

pub(super) fn today() -> NaiveDate {
    office_date(Local::now())
}

fn greeting() -> &'static str {
    match Local::now().hour() {
        4..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    }
}

impl BibleApp {
    /// Arranges today's office and finds its verse. Cheap to call again.
    pub fn prepare_vespers(&mut self, cx: &mut Context<Self>) {
        let (date, due) = (today(), self.state.due_count());
        let fresh = self.state.vespers.today.as_ref().is_none_or(|t| t.date != date);
        if fresh {
            self.state.vespers.prepare(date, due);
            self.state.vespers.save();
        }
        self.load_backdrop(date, cx);
        self.load_daily_verse(cx);
    }

    fn load_daily_verse(&mut self, cx: &mut Context<Self>) {
        let date = today();
        let settings = &self.state.vespers.settings;
        let translation = settings
            .verse_translation
            .clone()
            .unwrap_or_else(|| self.state.current_translation().clone());
        if self
            .daily
            .as_ref()
            .is_some_and(|d| d.date == date && d.translation == translation.id)
        {
            return;
        }
        let verse = verse_of_the_day(date);
        // Until the reader's translation has been opened, the King James.
        self.daily = Some(DailyText {
            date,
            translation: translation.id.clone(),
            text: verse.text.clone(),
            reference: verse.passage(),
            label: format_passage_ref(&verse.passage(), None),
            source: "King James Version".into(),
        });
        let source = self.state.bible_repo.source();
        let (id, name) = (translation.id, translation.name);
        cx.spawn(async move |this, cx| {
            let chapters = counterpart_chapters(PLAN_NUMBERING, &id, &verse.book, verse.chapter);
            for chapter in &chapters {
                source.ensure_chapter(&id, &verse.book, *chapter).await;
            }
            source.ensure_chapter(PLAN_NUMBERING, &verse.book, verse.chapter).await;
            let wanted = id.clone();
            let found = cx
                .background_executor()
                .spawn(async move { daily_in_translation(&source, &wanted, verse, &chapters) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let (Some(daily), Some((text, reference, label))) = (&mut app.daily, found)
                    && daily.translation == id
                    && daily.date == date
                {
                    (daily.text, daily.reference, daily.label) = (text, reference, label);
                    daily.source = name;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The chapters a step reads, in the numbering of the current translation.
    fn office_passages(&self, step: &Step) -> Vec<PassageRef> {
        let id = &self.state.current_translation().id;
        step.passages
            .iter()
            .flat_map(|p| {
                counterpart_chapters(PLAN_NUMBERING, id, &p.book_id, p.chapter)
                    .into_iter()
                    .map(|c| PassageRef::chapter(p.book_id.clone(), c))
            })
            .collect()
    }

    fn office_pages(&self, step: &Step) -> usize {
        match step.part {
            Part::Psalm | Part::Reading => self.office_passages(step).len().max(1),
            Part::Prayer => step.prayers.len().max(1),
            Part::Verse | Part::Memory => 1,
        }
    }

    fn office_step(&self) -> Option<(OfficePlace, Step)> {
        let place = self.state.office_place?;
        let step = self.state.vespers.today.as_ref()?.steps.get(place.step)?;
        Some((place, step.clone()))
    }

    /// Whether the office is showing a chapter of Scripture.
    pub fn office_is_reading(&self) -> bool {
        self.state.active_tab == AppTab::Vespers
            && self
                .office_step()
                .is_some_and(|(_, s)| matches!(s.part, Part::Psalm | Part::Reading))
    }

    pub fn begin_office(&mut self, cx: &mut Context<Self>) {
        let next = self.state.vespers.today.as_ref().and_then(|t| t.next_step());
        if let Some(step) = next {
            self.state.resume_passage = Some(self.state.current.clone());
            self.open_office_page(OfficePlace { step, page: 0 }, cx);
            // It has just been read on tonight's page.
            if step == 0 && self.office_step().is_some_and(|(_, s)| s.part == Part::Verse) {
                self.advance_office(cx);
            }
        }
    }

    /// Opens the chapter of the verse of the day in the reader's translation.
    fn open_daily_chapter(&mut self, cx: &mut Context<Self>) {
        let Some(daily) = &self.daily else { return };
        let reading = &self.state.current_translation().id;
        let mut passage = daily.reference.clone();
        // Psalms are numbered differently from one tradition to another.
        if daily.translation != *reading && passage.book_id == "PSA" {
            let chapter = counterpart_chapters(&daily.translation, reading, "PSA", passage.chapter)
                .first()
                .copied()
                .unwrap_or(passage.chapter);
            passage = PassageRef::chapter("PSA", chapter);
        }
        self.go_to(passage, cx);
    }

    fn open_office_page(&mut self, place: OfficePlace, cx: &mut Context<Self>) {
        self.state.office_place = Some(place);
        self.state.active_practice = None;
        let Some((_, step)) = self.office_step() else {
            return;
        };
        match step.part {
            Part::Psalm | Part::Reading => {
                if let Some(passage) = self.office_passages(&step).get(place.page).cloned() {
                    self.open_passage(passage, cx);
                }
            }
            Part::Memory => {
                let count = self.state.vespers.settings.memory_items.max(1) as usize;
                let session =
                    ActiveSession::daily(&self.state.memorize_data.deck.items, Utc::now(), count);
                if session.current().is_none() {
                    // Reviewed elsewhere in the meantime.
                    self.advance_office(cx);
                    return;
                }
                self.state.init_practice_from_session(session);
            }
            Part::Verse | Part::Prayer => {}
        }
        cx.notify();
    }

    pub fn advance_office(&mut self, cx: &mut Context<Self>) {
        let Some((place, step)) = self.office_step() else {
            return;
        };
        if place.page + 1 < self.office_pages(&step) {
            let next = OfficePlace { page: place.page + 1, ..place };
            self.open_office_page(next, cx);
            return;
        }
        let finished = self.state.vespers.complete_step(place.step);
        self.state.vespers.save();
        let next = self.state.vespers.today.as_ref().and_then(|t| t.next_step());
        match next {
            Some(step) if !finished => self.open_office_page(OfficePlace { step, page: 0 }, cx),
            _ => self.leave_office(cx),
        }
    }

    /// In the office, the end of memory practice moves on by itself.
    pub fn after_practice(&mut self, cx: &mut Context<Self>) {
        let complete = self
            .state
            .active_practice
            .as_ref()
            .is_some_and(|p| matches!(p.exercise, ActiveExercise::Complete { .. }));
        if complete && self.state.office_place.is_some() {
            self.advance_office(cx);
        }
    }

    /// Returns to tonight's page, and the reader to where it was before.
    pub fn leave_office(&mut self, cx: &mut Context<Self>) {
        self.state.office_place = None;
        self.state.active_practice = None;
        if let Some(passage) = self.state.resume_passage.take() {
            self.open_passage(passage, cx);
        }
        cx.notify();
    }

    fn vespers_type(&self, scale: f32) -> Type {
        let typo = self.state.typography;
        Type {
            font: typo.font.family_name(),
            size: typo.font_size_px * scale,
            line_height: (typo.font_size_px * scale * 1.55).round(),
            color: self.state.theme.text_primary,
        }
    }

    fn set_text(&self, id: &str, text: &str, scale: f32, width: f32, window: &Window) -> AnyElement {
        let verse = Verse { text: text.to_string(), ..Verse::default() };
        Column {
            id: id.to_string().into(),
            width,
            ty: self.vespers_type(scale),
            theme: self.state.theme,
            on_verse: None,
            initial: true,
            indent: false,
        }
        .render(blocks([(&verse, VerseInk::default())]), window)
    }

    fn verse_on_painting(&self, daily: &DailyText, layout: Layout, window: &Window) -> Div {
        let typo = self.state.typography;
        let long = daily.text.chars().count() > 180;
        // Long verses are set smaller, so that they still fit the screen.
        let size = typo.font_size_px
            * match (layout.phone, long) {
                (true, false) => 1.55,
                (true, true) => 1.22,
                (false, false) => 2.0,
                (false, true) => 1.55,
            };
        let size = size.min(if layout.phone { 32.0 } else { 46.0 });
        let room = (layout.width - if layout.phone { 48.0 } else { 96.0 }).min(size * 23.0);
        let ty = Type {
            font: typo.font.family_name(),
            size,
            line_height: (size * 1.42).round(),
            color: on_painting(),
        };
        div()
            .relative()
            .w_full()
            .max_w(px(size * 23.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.0))
            .text_center()
            .text_color(on_painting())
            .child(
                div()
                    .w_full()
                    .font_family(ty.font)
                    .text_size(px(ty.size))
                    .line_height(px(ty.line_height))
                    .children(rtl_wrapped(&daily.text, room, ty, window)),
            )
            .child(div().font_family(DISPLAY_FONT).text_size(px(19.0)).child(daily.label.clone()))
            .when(self.state.vespers.settings.verse_translation.is_some(), |d| {
                d.child(
                    div()
                        .mt(px(-10.0))
                        .text_size(layout.small_text())
                        .text_color(on_painting().opacity(0.85))
                        .child(daily.source.clone()),
                )
            })
    }

    fn painting_credit(&self) -> impl IntoElement + use<> {
        div()
            .relative()
            .text_center()
            .text_size(px(11.0))
            .text_color(on_painting().opacity(0.85))
            .children(self.backdrop.as_ref().map(|b| b.painting.credit))
    }

    // ----------------------------------------------------------- Tonight's page

    pub fn render_vespers(
        &mut self,
        layout: Layout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.state.office_place.is_some() {
            return self.render_office(layout, window, cx);
        }
        self.prepare_vespers(cx);
        let theme = self.state.theme;
        let width = (layout.width - if layout.phone { 40.0 } else { 80.0 }).min(620.0);
        let date = today();
        let vespers = &self.state.vespers;
        let streak = vespers.streak(date);
        let Some(office) = vespers.today.clone() else {
            return div().flex_1().into_any_element();
        };

        let minutes = office.minutes();
        let onward = (!office.steps.is_empty() && !office.finished).then(|| {
            if office.started() {
                "Continue".to_string()
            } else {
                format!("Begin · {minutes} min")
            }
        });
        let pill = |id: &'static str, label: String| {
            div()
                .id(id)
                .h(px(if layout.phone { 44.0 } else { 38.0 }))
                .px(px(18.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .rounded_full()
                .border_1()
                .border_color(on_painting().opacity(0.5))
                .bg(gpui::black().opacity(0.26))
                .font_family(DISPLAY_FONT)
                .text_size(px(17.0))
                .text_color(on_painting())
                .cursor_pointer()
                .hover(|s| s.bg(on_painting().opacity(0.18)))
                .active(|s| s.bg(on_painting().opacity(0.28)))
                .child(label)
        };
        // The painting fills the screen but for the top of tonight's list.
        let around = if layout.phone {
            f32::from(layout.insets.top + layout.insets.bottom) + 52.0 + self.tab_bar_height()
        } else {
            50.0
        };
        let hero = div()
            .relative()
            .w_full()
            .min_h(px((layout.height - around - 62.0).max(420.0)))
            .px(px(if layout.phone { 22.0 } else { 48.0 }))
            .pt(px(if layout.phone { 24.0 } else { 34.0 }))
            .pb(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .gap(px(24.0))
            .children(self.backdrop.as_ref().map(|b| b.render(px(0.0))))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .text_color(on_painting())
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_size(px(if layout.phone { 25.0 } else { 28.0 }))
                            .child(greeting()),
                    )
                    .child(div().text_size(layout.ui_text()).child(date.format("%A, %-d %B").to_string()))
                    .when(streak > 1, |d| {
                        d.child(
                            div()
                                .text_size(layout.small_text())
                                .child(format!("{streak} evenings in a row")),
                        )
                    }),
            )
            .children(self.daily.as_ref().map(|daily| {
                self.verse_on_painting(daily, layout, window).child(
                    div()
                        .mt(px(12.0))
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(10.0))
                        .child(pill("daily-open", "Read the chapter".into()).on_click(
                            cx.listener(|app, _: &ClickEvent, _, cx| app.open_daily_chapter(cx)),
                        ))
                        .children(onward.map(|label| {
                            pill("vespers-begin", label)
                                .child(icon(Icon::ChevronRight, 15.0, on_painting()))
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.begin_office(cx)))
                        })),
                )
            }))
            .child(self.painting_credit());

        let steps = office.steps.iter().enumerate().map(|(i, step)| {
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .py(px(11.0))
                .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                .child(if step.done {
                    div().size(px(20.0)).child(icon(Icon::Check, 20.0, theme.rubric))
                } else {
                    div().size(px(20.0)).p(px(6.0)).child(
                        div().size(px(8.0)).rounded_full().border_1().border_color(theme.accent),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .line_height(px(22.0))
                                .text_color(if step.done { theme.text_muted } else { theme.text_primary })
                                .child(self.step_title(step)),
                        )
                        .child(
                            div()
                                .text_size(layout.small_text())
                                .text_color(theme.text_muted)
                                .child(step.part.label()),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(layout.small_text())
                        .text_color(theme.text_muted)
                        .child(format!("{} min", step.minutes())),
                )
        });
        let steps: Vec<_> = steps.collect();

        let (read, total) = vespers.plan_progress();
        let plan = vespers.settings.has(Part::Reading).then(|| {
            let share = if total == 0 { 0.0 } else { read as f32 / total as f32 };
            div()
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(layout.small_text())
                        .text_color(theme.text_secondary)
                        .child(vespers.settings.plan.label())
                        .child(format!("{read} of {total} chapters")),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(3.0))
                        .rounded_full()
                        .bg(theme.border)
                        .child(div().h_full().rounded_full().w(relative(share)).bg(theme.accent)),
                )
        });

        let note = if office.steps.is_empty() {
            Some(
                quiet_button("vespers-choose", "Choose what to include", layout, theme)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.open_overlay(Overlay::VespersSettings, window, cx);
                    }))
                    .into_any_element(),
            )
        } else if office.finished {
            Some(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_size(px(17.0))
                    .text_color(theme.text_secondary)
                    .child("Kept for today. The next readings will be here tomorrow.")
                    .into_any_element(),
            )
        } else {
            None
        };

        div()
            .id("vespers-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .bg(theme.bg_app)
            .child(hero)
            .child(
                div()
                    .w(px(width))
                    .mx_auto()
                    .pt(px(16.0))
                    .pb(px(56.0))
                    .flex()
                    .flex_col()
                    .gap(px(30.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(heading("Tonight", 23.0, theme))
                            .children(note)
                            .child(div().flex().flex_col().children(steps)),
                    )
                    .children(plan),
            )
            .into_any_element()
    }

    fn step_title(&self, step: &Step) -> String {
        match step.part {
            Part::Verse => self
                .daily
                .as_ref()
                .map_or_else(String::new, |d| d.label.clone()),
            Part::Psalm | Part::Reading => {
                let passages = self.office_passages(step);
                let name = |p: &PassageRef| {
                    let book = self.state.books().iter().find(|b| b.id == p.book_id);
                    format_passage_ref(p, book.map(|b| b.name.as_str()))
                };
                match passages.as_slice() {
                    [] => String::new(),
                    [one] => name(one),
                    [first, .., last] if first.book_id == last.book_id => {
                        format!("{}–{}", name(first), last.chapter)
                    }
                    [first, .., last] => format!("{} to {}", name(first), name(last)),
                }
            }
            Part::Memory => {
                let count = self
                    .state
                    .vespers
                    .settings
                    .memory_items
                    .min(self.state.due_count().max(1) as u32);
                if count == 1 { "1 passage to review".into() } else { format!("{count} passages to review") }
            }
            Part::Prayer => step
                .prayers
                .iter()
                .map(|id| self.prayer(id).map_or(id.as_str(), |p| p.title))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    /// A prayer in the chosen language, or in English where it has none.
    fn prayer(&self, id: &str) -> Option<&'static crate::memorize::prayers::BuiltinPrayer> {
        find_prayer(id, &self.state.vespers.settings.prayer_language)
            .or_else(|| find_prayer(id, &LanguageCode::english()))
    }

    // --------------------------------------------------------------- The office

    fn render_office(&mut self, layout: Layout, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let Some((place, step)) = self.office_step() else {
            return div().flex_1().into_any_element();
        };
        let total = self.state.vespers.today.as_ref().map_or(0, |t| t.steps.len());

        let top = div()
            .w_full()
            .flex_shrink_0()
            .pt(layout.insets.top)
            .bg(theme.bg_header)
            .child(
                div()
                    .h(px(52.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        icon_button("office-leave", Icon::Close, "Leave for now", false, layout, theme)
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.leave_office(cx))),
                    )
                    .child(div().flex_1().flex().gap(px(5.0)).children((0..total).map(|i| {
                        let filled = i <= place.step;
                        div()
                            .flex_1()
                            .h(px(3.0))
                            .rounded_full()
                            .bg(if filled { theme.rubric } else { theme.border })
                    })))
                    // Moves on from anywhere, without reading to the end.
                    .child(
                        div()
                            .id("office-skip")
                            .aria_label("Move on")
                            .h(layout.target())
                            .px(px(8.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(layout.small_text())
                            .text_color(theme.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| s.text_color(theme.rubric))
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.advance_office(cx)))
                            .child(step.part.label())
                            .child(icon(Icon::ChevronRight, 13.0, theme.text_muted)),
                    ),
            );

        let content = match step.part {
            Part::Psalm | Part::Reading => self.render_reader(layout, layout.width, cx),
            Part::Memory => self.render_practice(layout, cx),
            Part::Verse | Part::Prayer => self.render_office_text(&step, place, layout, window, cx),
        };
        let content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(content)
            .when(self.office_is_reading(), |d| {
                d.children(self.render_verse_card(layout, cx))
            });

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .pb(layout.insets.bottom)
            .child(top)
            .child(content)
            .into_any_element()
    }

    /// What comes next, as the last line of what is being read.
    pub(super) fn office_onward(&self, color: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let Some((place, step)) = self.office_step() else {
            return div().into_any_element();
        };
        let next_page = (place.page + 1 < self.office_pages(&step)).then_some(place.page + 1);
        let label = match (next_page, step.part) {
            (Some(page), Part::Prayer) => {
                step.prayers.get(page).and_then(|id| self.prayer(id)).map(|p| p.title.to_string())
            }
            (Some(page), _) => self.office_passages(&step).get(page).map(|p| {
                let book = self.state.books().iter().find(|b| b.id == p.book_id);
                format_passage_ref(p, book.map(|b| b.name.as_str()))
            }),
            // The first part still to do, looking onward and then back.
            (None, _) => self.state.vespers.today.as_ref().and_then(|today| {
                let open = |(i, s): &(usize, &Step)| *i != place.step && !s.done;
                today.steps.iter().enumerate().find(open).map(|(_, s)| s.part.label().to_string())
            }),
        };
        let last = label.is_none();
        div()
            .id("office-onward")
            .mt(px(6.0))
            .h(px(44.0))
            .px(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .rounded_full()
            .font_family(DISPLAY_FONT)
            .text_size(px(18.0))
            .text_color(color)
            .cursor_pointer()
            .hover(move |s| s.bg(color.opacity(0.09)))
            .active(move |s| s.bg(color.opacity(0.16)))
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.advance_office(cx)))
            .child(label.unwrap_or_else(|| "Amen".into()))
            .when(!last, |d| d.child(icon(Icon::ChevronRight, 15.0, color)))
            .into_any_element()
    }

    /// The verse or a prayer, alone on the page.
    fn render_office_text(
        &self,
        step: &Step,
        place: OfficePlace,
        layout: Layout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.state.theme;
        let width = (layout.width - if layout.phone { 44.0 } else { 80.0 }).min(580.0);
        if step.part == Part::Verse {
            return div()
                .id("office-verse")
                .relative()
                .size_full()
                .overflow_y_scroll()
                .children(self.backdrop.as_ref().map(|b| b.render(px(0.0))))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .min_h(relative(1.0))
                        .px(px(24.0))
                        .py(px(20.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_between()
                        .gap(px(24.0))
                        .child(div())
                        .children(self.daily.as_ref().map(|d| {
                            self.verse_on_painting(d, layout, window).child(self.office_onward(on_painting(), cx))
                        }))
                        .child(self.painting_credit()),
                )
                .into_any_element();
        }
        let (title, text, source): (SharedString, SharedString, String) = {
            let Some(prayer) = step.prayers.get(place.page).and_then(|id| self.prayer(id)) else {
                return div().flex_1().into_any_element();
            };
            (prayer.title.into(), prayer.text.into(), prayer.subtitle.to_string())
        };
        div()
            .id("office-text")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w(px(width))
                    .min_h(relative(1.0))
                    .mx_auto()
                    .py(px(34.0))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(24.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.0))
                            .child(heading(title, 27.0, theme).text_center())
                            .child(render_foliate_divider((width - 60.0).min(240.0))),
                    )
                    .child(self.set_text(
                        &format!("office-{}-{}", place.step, place.page),
                        &text,
                        1.2,
                        width,
                        window,
                    ))
                    .child(
                        div()
                            .text_center()
                            .text_size(layout.small_text())
                            .text_color(theme.text_muted)
                            .child(source),
                    )
                    .child(div().flex().justify_center().child(self.office_onward(theme.rubric, cx))),
            )
            .into_any_element()
    }

    // ----------------------------------------------------------------- Settings

    pub fn render_vespers_settings_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        icon_button("vespers-settings", Icon::Settings, "Vespers settings", false, layout, self.state.theme)
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_overlay(Overlay::VespersSettings, window, cx);
            }))
    }

    /// Changes the settings and rearranges what is left of today's office.
    fn change_vespers(
        &mut self,
        change: impl FnOnce(&mut crate::vespers::Vespers),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.state.vespers);
        let due = self.state.due_count();
        self.state.vespers.rearrange(today(), due);
        self.state.vespers.save();
        cx.notify();
    }

    /// Has the translation list choose for the verse of the day.
    pub fn pick_daily(&mut self, cx: &mut Context<Self>) {
        self.picking_daily = true;
        cx.notify();
    }

    /// Sets the translation used for the verse of the day; `None` follows the
    /// one being read.
    pub fn choose_daily_translation(
        &mut self,
        info: Option<TranslationInfo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_vespers(|v| v.settings.verse_translation = info, cx);
        self.load_daily_verse(cx);
        self.open_overlay(Overlay::VespersSettings, window, cx);
    }

    pub fn render_vespers_settings(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let settings = self.state.vespers.settings.clone();
        let group = |label: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap(px(9.0))
                .child(section_label(label, layout, theme))
        };
        let note = |text: SharedString| {
            div()
                .text_size(layout.small_text())
                .text_color(theme.text_muted)
                .child(text)
        };

        let mut presets = Preset::TIMED.map(|p| (p, SharedString::from(p.label()))).to_vec();
        if settings.preset == Preset::Custom {
            presets.push((Preset::Custom, Preset::Custom.label().into()));
        }
        let length = group("Length")
            .child(segmented(
                "vespers-length",
                &presets,
                settings.preset,
                layout,
                theme,
                cx,
                |app, preset, cx| app.change_vespers(|v| v.settings.apply_preset(preset), cx),
            ))
            .child(note(settings.preset.description().into()));

        // Included parts in their order, then the ones left out.
        let mut order = settings.parts.clone();
        order.extend(Part::ALL.into_iter().filter(|p| !settings.has(*p)));
        let count = settings.parts.len();
        let parts = group("What to include").child(div().flex().flex_col().children(
            order.into_iter().enumerate().map(|(i, part)| {
                let on = settings.has(part);
                let arrow = |glyph, label: &'static str, later: bool, usable: bool, cx: &mut Context<Self>| {
                    icon_button((label, i), glyph, label, false, layout, theme)
                        .when(!usable, |d| d.opacity(0.25))
                        .when(usable, |d| {
                            d.on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.change_vespers(|v| v.settings.move_part(part, later), cx);
                            }))
                        })
                };
                div()
                    .flex()
                    .items_center()
                    .min_h(px(if layout.phone { 50.0 } else { 40.0 }))
                    .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                    .child(
                        div()
                            .flex_1()
                            .text_size(layout.ui_text())
                            .text_color(if on { theme.text_primary } else { theme.text_muted })
                            .child(part.label()),
                    )
                    .when(on, |d| {
                        d.child(arrow(Icon::ArrowUp, "Earlier", false, i > 0, cx))
                            .child(arrow(Icon::ArrowDown, "Later", true, i + 1 < count, cx))
                    })
                    .child(
                        div()
                            .id(("part", i))
                            .aria_label(part.label())
                            .p(px(8.0))
                            .cursor_pointer()
                            .child(switch(on, theme))
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.change_vespers(|v| v.settings.toggle_part(part), cx);
                            })),
                    )
            }),
        ));

        let chosen = settings.verse_translation.clone();
        let daily = group("Verse of the day").child(
            div()
                .id("daily-translation")
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(9.0))
                .rounded(px(9.0))
                .bg(theme.bg_app)
                .cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover))
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                    app.open_overlay(Overlay::Translations, window, cx);
                    app.pick_daily(cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(layout.ui_text())
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(chosen.as_ref().map_or_else(
                                    || SharedString::from("The translation I’m reading"),
                                    |t| t.name.clone().into(),
                                )),
                        )
                        .child(note(match &chosen {
                            Some(t) => language_name(t).into(),
                            None => "Or choose a favourite to use every day".into(),
                        })),
                )
                .child(icon(Icon::ChevronRight, 16.0, theme.text_muted)),
        );

        let choice = |id: SharedString, title: SharedString, detail: SharedString, on: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(9.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .when(on, |d| d.bg(theme.rubric_soft))
                .hover(move |s| s.bg(if on { theme.rubric_soft } else { theme.bg_surface_hover }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(layout.ui_text())
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if on { theme.rubric } else { theme.text_primary })
                                .child(title),
                        )
                        .child(note(detail)),
                )
                .when(on, |d| d.child(icon(Icon::Check, 18.0, theme.rubric)))
        };

        let custom = match &settings.plan {
            Plan::Books(ids) => Some(ids.clone()),
            _ => None,
        };
        let mut plans: Vec<Plan> = Plan::BUILT_IN.to_vec();
        plans.push(Plan::Books(custom.clone().unwrap_or_else(|| {
            vec![self.state.current.book_id.clone()]
        })));
        let reading = settings.has(Part::Reading).then(|| {
            group("Reading plan")
                .child(div().flex().flex_col().gap(px(2.0)).children(plans.into_iter().map(|plan| {
                    choice(
                        plan.label().into(),
                        plan.label().into(),
                        plan.description().into(),
                        plan == settings.plan,
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.change_vespers(|v| v.set_plan(plan.clone()), cx);
                    }))
                })))
                .when_some(custom, |d, chosen| d.child(self.render_book_choice(chosen, layout, cx)))
        });

        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(layout.ui_text())
                        .text_color(theme.text_primary)
                        .child(label),
                )
        };
        let amounts = group("Amounts")
            .when(settings.has(Part::Reading), |d| {
                d.child(row("Reading time").child(stepper(
                    "reading-minutes",
                    format!("{} min", settings.reading_minutes).into(),
                    layout,
                    theme,
                    cx,
                    |app, step, cx| {
                        app.change_vespers(
                            |v| {
                                let now = v.settings.reading_minutes as i32;
                                let step = if now + step > 20 { step * 5 } else { step };
                                v.settings.reading_minutes = (now + step).clamp(2, 90) as u32;
                                v.settings.preset = Preset::Custom;
                            },
                            cx,
                        );
                    },
                )))
            })
            .when(settings.has(Part::Memory), |d| {
                d.child(row("Passages to review").child(stepper(
                    "memory-items",
                    settings.memory_items.to_string().into(),
                    layout,
                    theme,
                    cx,
                    |app, step, cx| {
                        app.change_vespers(
                            |v| {
                                let now = v.settings.memory_items as i32;
                                v.settings.memory_items = (now + step).clamp(1, 20) as u32;
                                v.settings.preset = Preset::Custom;
                            },
                            cx,
                        );
                    },
                )))
            })
            .when(settings.has(Part::Prayer), |d| {
                d.child(row("Prayers each day").child(stepper(
                    "prayers-per-day",
                    settings.prayers_per_day.to_string().into(),
                    layout,
                    theme,
                    cx,
                    |app, step, cx| {
                        app.change_vespers(
                            |v| {
                                let most = v.settings.prayers.len().max(1) as i32;
                                let now = v.settings.prayers_per_day as i32;
                                v.settings.prayers_per_day = (now + step).clamp(1, most) as u32;
                                v.settings.preset = Preset::Custom;
                            },
                            cx,
                        );
                    },
                )))
            });

        let prayers = settings.has(Part::Prayer).then(|| {
            let languages = [
                (0usize, "English".into()),
                (1, "Latin".into()),
                (2, "German".into()),
            ];
            let codes = ["eng", "lat", "deu"];
            let selected = codes
                .iter()
                .position(|c| *c == settings.prayer_language.0)
                .unwrap_or(0);
            group("Prayers")
                .child(segmented(
                    "prayer-language",
                    &languages,
                    selected,
                    layout,
                    theme,
                    cx,
                    move |app, i, cx| {
                        app.change_vespers(
                            |v| v.settings.prayer_language = LanguageCode(codes[i].into()),
                            cx,
                        );
                    },
                ))
                .child(div().flex().flex_col().gap(px(2.0)).children(
                    builtin_prayers().iter().filter(|p| p.language == "eng").map(|english| {
                        let id = english.id;
                        let shown = self.prayer(id).unwrap_or(english);
                        let on = settings.prayers.iter().any(|p| p == id);
                        choice(id.into(), shown.title.into(), shown.subtitle.into(), on).on_click(
                            cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.change_vespers(|v| v.settings.toggle_prayer(id), cx);
                            }),
                        )
                    }),
                ))
                .child(note("The prayers you pick take turns.".into()))
        });

        let (read, _) = self.state.vespers.plan_progress();
        let restart = (read > 0).then(|| {
            quiet_button("restart-plan", "Start the plan again", layout, theme).on_click(
                cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.change_vespers(|v| v.plan_position = 0, cx);
                }),
            )
        });

        let body = div()
            .id("vespers-settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(if layout.phone { 18.0 } else { 22.0 }))
            .pt(px(4.0))
            .pb(px(28.0))
            .flex()
            .flex_col()
            .gap(px(26.0))
            .child(length)
            .child(daily)
            .child(parts)
            .children(reading)
            .child(amounts)
            .children(prayers)
            .children(restart);
        Sheet {
            id: "vespers-settings-sheet",
            title: "Vespers".into(),
            width: 520.0,
            tall: true,
            leading: None,
        }
        .render(body, layout, theme, cx)
    }

    fn render_book_choice(&self, chosen: Vec<String>, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme: Theme = self.state.theme;
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .children(crate::bible_api::helloao::CANON.iter().take(66).map(|&(id, abbreviation)| {
                let on = chosen.iter().any(|c| c == id);
                let chosen = chosen.clone();
                div()
                    .id(id)
                    .h(px(if layout.phone { 38.0 } else { 28.0 }))
                    .px(px(10.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .text_size(layout.small_text())
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(theme.rubric).text_color(theme.on_rubric())
                        } else {
                            d.bg(theme.bg_app).text_color(theme.text_secondary)
                        }
                    })
                    .child(abbreviation)
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        let mut books = chosen.clone();
                        if on {
                            books.retain(|b| b != id);
                        } else {
                            books.push(id.to_string());
                        }
                        if !books.is_empty() {
                            app.change_vespers(|v| v.set_plan(Plan::Books(books)), cx);
                        }
                    }))
            }))
    }
}

/// The daily verse as the given translation has it: text, place and label.
fn daily_in_translation(
    source: &crate::bible_api::BibleSource,
    id: &str,
    verse: &DailyVerse,
    chapters: &[u16],
) -> Option<(String, PassageRef, String)> {
    let main = source
        .load_chapter(PLAN_NUMBERING, &verse.book, verse.chapter)
        .ok()?;
    let others: Vec<_> = chapters
        .iter()
        .filter_map(|c| source.load_chapter(id, &verse.book, *c).ok())
        .collect();
    let rows = align(PLAN_NUMBERING, &main, id, &others);
    let found: Vec<(u16, &Verse)> = main
        .verses
        .iter()
        .zip(&rows)
        .filter(|(v, _)| (verse.start..=verse.end).contains(&v.number))
        .flat_map(|(_, row)| row)
        .map(|(c, v)| (others[*c].number, &others[*c].verses[*v]))
        .collect();
    let (first, last) = (found.first()?, found.last()?);
    let text = found.iter().map(|(_, v)| v.text.as_str()).collect::<Vec<_>>().join(" ");
    let end = if last.0 == first.0 { last.1.number } else { first.1.number };
    let place = PassageRef::verse_range(verse.book.clone(), first.0, first.1.number, end);
    let label = format_passage_ref(&place, Some(&others.first()?.book_name));
    Some((text, place, label))
}
