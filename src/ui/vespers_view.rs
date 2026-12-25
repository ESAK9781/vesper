//! Vespers on screen: tonight's page, the office itself, and its settings.

use crate::memorize::scheduler::ActiveSession;
use crate::models::{AppTab, PassageRef, TranslationInfo, Verse};
use crate::parallel::{align, counterpart_chapters, counterpart_chapters_of, portion};
use crate::platform::time::Instant;
use crate::state::{ActiveExercise, OfficePlace, Overlay, SettingsTab};
use crate::theme::{DISPLAY_FONT, Theme};
use crate::ui::BibleApp;
use crate::ui::flow::{Column, Type, VerseInk, blocks, rtl_wrapped};
use crate::ui::kit::{
    Icon, Layout, drifting_icon, heading, icon, icon_button, quiet_button, section_label,
    segmented, stepper, switch,
};
use crate::ui::ornaments::render_foliate_divider;
use crate::ui::pager::{Answer, Page, Scroll};
use crate::ui::paintings::on_painting;
use crate::ui::reader::{language_name, stop_glide};
use crate::ui::settings::{link_row, settings_page};
use crate::ui::study_panels::format_passage_ref;
use crate::vespers::{
    DailyVerse, Office, Part, Plan, Preset, Step, TimeOfDay, last_verse, prayer_by_key, today, verse_of_the_day,
};
use chrono::{Local, NaiveDate, Utc};
use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, DispatchPhase, Div, FontWeight,
    HitboxBehavior, Hsla, IntoElement, KeyDownEvent, ParentElement, ScrollEvent, ScrollSource,
    SharedString, Stateful, Styled, TextRun, TouchPhase, Window, canvas, div, font, prelude::*, px, relative,
};
use std::ops::Range;
use std::time::Duration;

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

/// The last step taken within Vespers, for its pages to come in from the side
/// they lie on.
#[derive(Debug, Clone, Copy, Default)]
pub struct Turn {
    count: usize,
    back: bool,
    moves: bool,
}

impl Turn {
    fn onward(&mut self) {
        *self = Self { count: self.count + 1, back: false, moves: true };
    }

    pub(super) fn back(&mut self) {
        *self = Self { count: self.count + 1, back: true, moves: true };
    }

    /// The page is just there, as when changing tabs.
    pub(super) fn settle(&mut self) {
        self.moves = false;
    }
}

/// The day of the verse and the painting, which change at midnight wherever the
/// reader is.
pub(super) fn calendar_day() -> NaiveDate {
    Local::now().date_naive()
}

impl BibleApp {
    /// Names of the psalm and the greeting go by it.
    pub(super) fn time_of_day(&self) -> TimeOfDay {
        self.time_shown.unwrap_or_else(TimeOfDay::now)
    }

    /// Arranges today's office and finds its verse. Cheap to call again.
    pub fn prepare_vespers(&mut self, cx: &mut Context<Self>) {
        let date = today();
        let fresh = self.state.vespers.today.as_ref().is_none_or(|t| t.date != date);
        if fresh {
            let reviews = self.state.review_times();
            self.state.vespers.prepare(date, &reviews);
            self.state.vespers.save();
        }
        self.load_backdrop(calendar_day(), cx);
        self.load_daily_verse(cx);
    }

    fn load_daily_verse(&mut self, cx: &mut Context<Self>) {
        let date = calendar_day();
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
        let repo = &self.state.bible_repo;
        step.passages
            .iter()
            .flat_map(|p| {
                let id = &repo.translation_of(&p.book_id).id;
                counterpart_chapters_of(PLAN_NUMBERING, id, p)
                    .into_iter()
                    .map(|c| PassageRef { chapter: c, ..p.clone() })
            })
            .collect()
    }

    /// The verses on screen that belong to the reading, by position, if it is
    /// only a part of the chapter.
    pub(super) fn office_portion(&self) -> Option<Range<usize>> {
        if self.state.active_tab != AppTab::Vespers {
            return None;
        }
        let (_, step) = self.office_step()?;
        let chapter = self.state.current_chapter()?;
        let id = &self.state.shown_translation().id;
        let holds = |p: &&PassageRef| {
            p.verse.is_some()
                && p.book_id == chapter.book_id
                && counterpart_chapters_of(PLAN_NUMBERING, id, p).contains(&chapter.number)
        };
        let passage = step.passages.iter().find(holds)?;
        let last = last_verse(&passage.book_id, passage.chapter)?;
        portion(PLAN_NUMBERING, passage, last, id, chapter)
    }

    /// Marks a part of the office done, wherever it was read. Returns whether
    /// that was the last one.
    fn finish_step(&mut self, index: usize) -> bool {
        self.count_time();
        let Some(office) = &self.state.vespers.today else {
            return false;
        };
        let date = office.date;
        let chapters = office.steps.get(index).filter(|s| !s.done).map_or(0, |s| s.chapters_finished());
        let finished = self.state.vespers.complete_step(index);
        self.state.vespers.save();
        self.state.usage.add_chapters(date, chapters);
        if finished {
            self.state.usage.finish_office(date);
            self.state.usage.save(today());
        }
        finished
    }

    fn office_pages(&self, step: &Step) -> usize {
        match step.part {
            Part::Psalm | Part::Reading => self.office_passages(step).len().max(1),
            Part::OpeningPrayer | Part::Prayer => step.prayers.len().max(1),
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

    /// Goes to the next part of tonight's office.
    pub fn begin_office(&mut self, cx: &mut Context<Self>) {
        self.count_time();
        let vespers = &self.state.vespers;
        let next = |today: &Office| Some((today.next_step()?, today.page));
        let Some((mut step, mut page)) = vespers.today.as_ref().and_then(next) else {
            return;
        };
        // The verse has just been read on tonight's page.
        if step == 0 && vespers.today.as_ref().is_some_and(|t| t.steps[0].part == Part::Verse) {
            self.finish_step(0);
            match self.state.vespers.today.as_ref().and_then(next) {
                Some(place) => (step, page) = place,
                None => {
                    cx.notify();
                    return;
                }
            }
        }
        self.start_detour(cx);
        self.state.daily_chapter = false;
        self.office_fill.snap(step as f32);
        self.open_office_page(OfficePlace { step, page }, cx);
    }

    /// Opens the chapter of the verse of the day in the reader's translation.
    pub fn open_daily_chapter(&mut self, cx: &mut Context<Self>) {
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
        self.start_detour(cx);
        self.state.daily_chapter = true;
        self.seek_verse = true;
        self.turn.onward();
        self.open_passage(passage, cx);
    }

    fn open_office_page(&mut self, mut place: OfficePlace, cx: &mut Context<Self>) {
        self.state.office_place = Some(place);
        self.state.active_practice = None;
        let Some((_, step)) = self.office_step() else {
            return;
        };
        // A part taken up again may have grown shorter with the settings.
        let pages = self.office_pages(&step);
        place.page = place.page.min(pages - 1);
        self.state.office_place = Some(place);
        if let Some(today) = &mut self.state.vespers.today {
            today.page = place.page;
        }
        self.state.vespers.save();
        self.turn.onward();
        self.office_fill.set_target(place.step as f32 + (place.page + 1) as f32 / pages as f32);
        if !matches!(step.part, Part::Psalm | Part::Reading) {
            self.state.select_verse(None, false);
            self.put_commentary(false);
        }
        match step.part {
            Part::Psalm | Part::Reading => {
                if let Some(passage) = self.office_passages(&step).get(place.page) {
                    self.open_passage(PassageRef::chapter(passage.book_id.clone(), passage.chapter), cx);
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
            Part::Verse | Part::OpeningPrayer | Part::Prayer => {}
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
        let finished = self.finish_step(place.step);
        let next = self.state.vespers.today.as_ref().and_then(|t| t.next_step());
        match next {
            Some(step) if !finished => self.open_office_page(OfficePlace { step, page: 0 }, cx),
            _ => self.back_to_tonight(cx),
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
        // An empty line parts stanzas or paragraphs; other breaks are lines of verse.
        let ty = self.vespers_type(scale);
        let parts = text.split("\n\n").enumerate().map(|(i, part)| {
            let mut verse = Verse { text: part.to_string(), ..Verse::default() };
            if part.contains('\n') {
                verse.lines.push((0, 1));
                verse.lines.extend(part.match_indices('\n').map(|(at, _)| (at + 1, 1)));
            }
            Column {
                id: format!("{id}-{i}").into(),
                width,
                ty,
                theme: self.state.theme,
                on_verse: None,
                initial: i == 0,
                indent: false,
            }
            .render(blocks([(&verse, VerseInk::default())]), window)
        });
        div().flex().flex_col().gap(px(ty.line_height * 0.5)).children(parts).into_any_element()
    }

    /// `room` is the height there is for the text itself.
    fn verse_on_painting(&self, daily: &DailyText, room: f32, share: impl IntoElement, layout: Layout, window: &Window) -> Div {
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
        let mut size = size.min(if layout.phone { 32.0 } else { 46.0 });
        let (ty, width, lines) = loop {
            let ty = Type {
                font: typo.font.family_name(),
                size,
                line_height: (size * 1.42).round(),
                color: on_painting(),
            };
            // Longer lines, where there is little height for many of them.
            let width = (layout.width - if layout.phone { 48.0 } else { 96.0 })
                .min(size * if room < 200.0 { 36.0 } else { 23.0 });
            let lines = rtl_wrapped(&daily.text, width, ty, window);
            let height = count_lines(&lines, width, ty, window) as f32 * ty.line_height;
            if height <= room || size < 13.0 {
                break (ty, width, lines);
            }
            size *= 0.94;
        };
        div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.0))
            .text_center()
            .text_color(on_painting())
            .child(
                div()
                    .w_full()
                    .max_w(px(width))
                    .font_family(ty.font)
                    .text_size(px(ty.size))
                    .line_height(px(ty.line_height))
                    .children(lines),
            )
            .child(
                div()
                    // The place stays in the middle, and the button takes no height.
                    .my(px(-8.0))
                    .pl(px(44.0))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .child(div().min_w_0().font_family(DISPLAY_FONT).text_size(px(19.0)).child(daily.label.clone()))
                    .child(share),
            )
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = if self.state.office_place.is_some() {
            self.render_office(layout, window, cx)
        } else if self.state.daily_chapter {
            let chapter = self.render_chapter(layout, layout.width, cx);
            let bar = self.render_daily_bar(layout, cx);
            self.below_bar(bar, chapter, layout)
        } else {
            self.render_tonight(layout, window, cx)
        };
        div().flex_1().min_h_0().w_full().flex().bg(self.state.theme.bg_app).child(page).into_any_element()
    }

    /// Lets a page come in from the side it lies on.
    fn arriving(&self, page: AnyElement) -> AnyElement {
        let Turn { count, back, moves } = self.turn;
        let page = div().relative().size_full().flex().child(page);
        if !moves {
            return page.into_any_element();
        }
        let from = if back { -28.0 } else { 28.0 };
        page.with_animation(
            ("vespers-turn", count),
            Animation::new(Duration::from_millis(240)).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
            move |page, t| page.left(px(from * (1.0 - t))).opacity(t),
        )
        .into_any_element()
    }

    /// What the button into the office says; `None` once nothing is left.
    fn onward_label(&self) -> Option<String> {
        let office = self.state.vespers.today.as_ref()?;
        office.next_step()?;
        Some(if office.started() {
            "Continue".into()
        } else {
            format!("Begin · {} min", office.minutes())
        })
    }

    fn is_kept(&self) -> bool {
        self.state.vespers.today.as_ref().is_some_and(|t| t.finished)
    }

    /// The verse of the day, and the schedule below it.
    fn render_tonight(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.prepare_vespers(cx);
        let at = self.tonight.glide.sample(window);
        let entity = cx.entity();
        // Sees every scroll before the schedule does.
        let watch = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && hitbox.should_handle_scroll(window) {
                        entity.update(cx, |app, cx| app.scroll_tonight(event, window, cx));
                    }
                });
            },
        );
        let sheet = |top: f32| div().absolute().left_0().w_full().h_full().top(relative(top)).flex();
        let pages = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(watch.absolute().size_full())
            .when(at < 1.0, |d| d.child(sheet(-at).child(self.render_verse_page(at == 0.0, layout, window, cx))))
            .when(at > 0.0, |d| d.child(sheet(1.0 - at).child(self.render_schedule(layout, cx))));
        self.arriving(pages.into_any_element())
    }

    fn scroll_tonight(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        let scroll = Scroll {
            dx: delta.x.into(),
            dy: delta.y.into(),
            phase: event.touch_phase,
            notch: !event.delta.precise(),
        };
        let at_top = self.tonight.at_top();
        let answer = self.tonight.pager.on_scroll(scroll, at_top, Instant::now());
        if answer == Answer::Pass {
            return;
        }
        cx.stop_propagation();
        if answer == Answer::Turn {
            self.follow_pager(cx);
        }
        let lifted = event.source == ScrollSource::Touch && event.touch_phase == TouchPhase::Ended;
        if lifted && self.tonight.pager.is_spent() {
            window.defer(cx, stop_glide);
        }
    }

    pub fn show_tonight(&mut self, page: Page, cx: &mut Context<Self>) {
        self.tonight.pager.turn_to(page, Instant::now());
        self.follow_pager(cx);
    }

    fn follow_pager(&mut self, cx: &mut Context<Self>) {
        self.tonight.follow(cx.reduce_motion());
        cx.notify();
    }

    /// Down, up and space move as scrolling does.
    pub(super) fn tonight_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let screen = f32::from(self.tonight.schedule.bounds().size.height) * 0.85;
        let step = match (event.keystroke.key.as_str(), event.keystroke.modifiers.shift) {
            ("down", _) => 60.0,
            ("up", _) => -60.0,
            ("space", false) | ("pagedown", _) => screen.max(60.0),
            ("space", true) | ("pageup", _) => -screen.max(60.0),
            _ => return,
        };
        match self.tonight.pager.page() {
            Page::Verse if step > 0.0 => self.show_tonight(Page::Schedule, cx),
            Page::Verse => {}
            // A key held down stops at the top.
            Page::Schedule if step < 0.0 && self.tonight.at_top() => {
                if !event.is_held {
                    self.show_tonight(Page::Verse, cx);
                }
            }
            Page::Schedule => {
                self.tonight.scroll_schedule_to(self.tonight.schedule.offset().y - px(step));
                cx.notify();
            }
        }
    }

    /// `still` while the page is not gliding.
    fn render_verse_page(
        &self,
        still: bool,
        layout: Layout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = calendar_day();
        let streak = self.state.streak().line();
        let phone = layout.phone;
        // Both pills stand in one row on a small phone too.
        let (pill_text, pill_pad, pill_gap) = match layout.width {
            ..350.0 => (px(14.0), px(9.0), px(6.0)),
            ..390.0 => (px(15.0), px(13.0), px(10.0)),
            _ => (px(17.0), px(18.0), px(10.0)),
        };
        let pill = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .h(px(if phone { 44.0 } else { 38.0 }))
                .px(pill_pad)
                .flex()
                .items_center()
                .gap(px(5.0))
                .rounded_full()
                .border_1()
                .border_color(on_painting().opacity(0.5))
                .bg(gpui::black().opacity(0.26))
                .font_family(DISPLAY_FONT)
                .text_size(pill_text)
                .text_color(on_painting())
                .cursor_pointer()
                .hover(|s| s.bg(on_painting().opacity(0.18)))
                .active(|s| s.bg(on_painting().opacity(0.28)))
                .child(label)
        };
        let bars = if phone {
            f32::from(layout.insets.top + layout.insets.bottom) + layout.bar() + 2.0 + self.tab_bar_height(layout)
        } else {
            50.0
        };
        let height = layout.height - bars;
        // In a low window the text needs the room more.
        let low = height < 480.0;
        // A very low one does without the greeting.
        let greets = height >= 400.0;
        let kept = self.is_kept();
        let taken = match (low, greets) {
            (true, false) => 190.0,
            (true, true) => 260.0,
            _ if kept => 370.0,
            _ => 330.0,
        };
        let all_done = kept.then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .font_family(DISPLAY_FONT)
                .text_size(pill_text)
                .child(icon(Icon::Check, 17.0, on_painting()))
                .child(match streak.as_ref().filter(|_| !low) {
                    Some(streak) => format!("All done · {streak}"),
                    None => "All done for today".into(),
                })
        });
        // Beside the pill in a low window, else below it.
        let (beside, below) = if low { (all_done, None) } else { (None, all_done) };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .px(px(if phone { 22.0 } else { 48.0 }))
            .pt(px(if low { 14.0 } else if phone { 24.0 } else { 34.0 }))
            .pb(px(6.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .children(self.backdrop.as_ref().map(|b| b.render(px(0.0))))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .text_color(on_painting())
                    .when(greets, |d| {
                        d.child(
                            div()
                                .font_family(DISPLAY_FONT)
                                .text_size(px(if phone { 25.0 } else { 28.0 }))
                                .child(self.time_of_day().greeting()),
                        )
                        .child(div().text_size(layout.ui_text()).child(date.format("%A, %-d %B").to_string()))
                    })
                    // Once the office is finished it stands with that.
                    .children(streak.filter(|_| !low && !kept).map(|streak| {
                        div().text_size(layout.small_text()).child(streak)
                    })),
            )
            .children(self.daily.as_ref().map(|daily| {
                self.verse_on_painting(daily, height - taken, self.share_daily_button(cx), layout, window)
                    .child(
                        div()
                            .mt(px(if low { 0.0 } else { 12.0 }))
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .gap(pill_gap)
                            .child(pill("daily-open", "Read the chapter".into()).on_click(
                                cx.listener(|app, _: &ClickEvent, _, cx| app.open_daily_chapter(cx)),
                            ))
                            .children(self.onward_label().map(|label| {
                                pill("verse-begin", label)
                                    .child(icon(Icon::ChevronRight, 15.0, on_painting()))
                                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.begin_office(cx)))
                            }))
                            .items_center()
                            .children(beside),
                    )
                    .children(below)
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .when(!low, |d| d.child(self.painting_credit()))
                    .child(
                        div()
                            .id("to-schedule")
                            .debug_selector(|| "to-schedule".into())
                            .aria_label("Show the schedule")
                            .size(px(44.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(on_painting().opacity(0.14)))
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                app.show_tonight(Page::Schedule, cx);
                            }))
                            .child(if still {
                                drifting_icon(Icon::ChevronDown, 26.0, on_painting()).into_any_element()
                            } else {
                                icon(Icon::ChevronDown, 26.0, on_painting()).into_any_element()
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_schedule(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let width = (layout.width - if layout.phone { 40.0 } else { 80.0 }).min(620.0);
        let vespers = &self.state.vespers;
        let steps = vespers.today.as_ref().map_or(&[][..], |t| &t.steps);

        let rows = steps.iter().enumerate().map(|(i, step)| {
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
                                .child(step.part.label(self.time_of_day())),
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

        let begin = self.onward_label().map(|label| {
            quiet_button("schedule-begin", label, layout, theme)
                .gap(px(5.0))
                .child(icon(Icon::ChevronRight, 14.0, theme.text_muted))
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.begin_office(cx)))
        });
        let choose = steps.is_empty().then(|| {
            quiet_button("vespers-choose", "Choose what to include", layout, theme).on_click(cx.listener(
                |app, _: &ClickEvent, window, cx| {
                    app.open_overlay(Overlay::Settings(SettingsTab::Vespers), window, cx);
                },
            ))
        });
        let kept = self.is_kept().then(|| {
            div()
                .font_family(DISPLAY_FONT)
                .text_size(px(17.0))
                .text_color(theme.text_secondary)
                .child(match self.state.streak().line() {
                    Some(streak) => format!("All done for today, {streak}. The next readings will be here tomorrow."),
                    None => "All done for today. The next readings will be here tomorrow.".into(),
                })
        });

        div()
            .id("vespers-schedule")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.tonight.schedule)
            .bg(theme.bg_app)
            .child(
                div()
                    .w(px(width))
                    .mx_auto()
                    .pt(px(6.0))
                    .pb(px(48.0))
                    .flex()
                    .flex_col()
                    .gap(px(30.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                icon_button("to-verse", Icon::ChevronUp, "Back to the verse", false, layout, theme)
                                    .mx_auto()
                                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                        app.show_tonight(Page::Verse, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(heading(
                                        self.time_of_day().heading(),
                                        if layout.width < 360.0 { 21.0 } else { 25.0 },
                                        theme,
                                    ))
                                    .children(begin),
                            )
                            .children(kept)
                            .children(choose)
                            .child(div().flex().flex_col().children(rows)),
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
                // Whole chapters that follow each other are named together.
                let follows = |a: &PassageRef, b: &PassageRef| {
                    let whole = a.verse.is_none() && b.verse.is_none();
                    whole && a.book_id == b.book_id && a.chapter + 1 == b.chapter
                };
                let names = passages.chunk_by(follows).map(|run| match run {
                    [first, .., last] => format!("{}–{}", name(first), last.chapter),
                    _ => run.iter().map(name).collect(),
                });
                names.collect::<Vec<_>>().join(", ")
            }
            Part::Memory => {
                let count = step.reviews();
                let passages = if count == 1 { "passage" } else { "passages" };
                format!("{count} {passages} {}", if step.done { "reviewed" } else { "to review" })
            }
            Part::OpeningPrayer | Part::Prayer => step
                .prayers
                .iter()
                .map(|id| prayer_by_key(id).map_or(id.as_str(), |p| p.title))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    // --------------------------------------------------------------- The office

    /// A page filling the screen below its own bar, which stays put while the
    /// page changes.
    fn below_bar(&self, bar: Div, page: AnyElement, layout: Layout) -> AnyElement {
        let theme = self.state.theme;
        div()
            .size_full()
            .flex()
            .flex_col()
            .pb(layout.insets.bottom)
            .child(div().w_full().flex_shrink_0().pt(layout.insets.top).bg(theme.bg_header).child(bar))
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(self.arriving(page)))
            .into_any_element()
    }

    /// A few words in the bar that lead somewhere.
    fn bar_link(&self, id: &'static str, label: String, layout: Layout) -> Stateful<Div> {
        let theme = self.state.theme;
        div()
            .id(id)
            .h(layout.target())
            .px(px(8.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(layout.small_text())
            .text_color(theme.text_secondary)
            .cursor_pointer()
            .hover(move |s| s.text_color(theme.rubric))
            .child(label)
            .child(icon(Icon::ChevronRight, 13.0, theme.text_muted))
    }

    /// Leads from the chapter of the day back to the verse, or on.
    fn render_daily_bar(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        slim_bar(layout)
            .justify_between()
            .child(
                div()
                    .id("daily-back")
                    .aria_label("Back to Vespers")
                    .h(layout.target())
                    .pl(px(6.0))
                    .pr(px(12.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .font_family(DISPLAY_FONT)
                    .text_size(px(if layout.phone { 19.0 } else { 17.0 }))
                    .text_color(theme.text_primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.bg_surface_hover))
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.back_to_tonight(cx)))
                    .child(icon(Icon::ChevronLeft, 18.0, theme.text_secondary))
                    .child("Vespers"),
            )
            .children(self.onward_label().map(|label| {
                self.bar_link("daily-begin", label, layout)
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.begin_office(cx)))
            }))
    }

    fn render_office(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let Some((place, step)) = self.office_step() else {
            return div().flex_1().into_any_element();
        };
        let total = self.state.vespers.today.as_ref().map_or(0, |t| t.steps.len());
        let fill = self.office_fill.sample(window);
        let pages = self.office_pages(&step);
        let label = if pages > 1 {
            format!("{} · {} of {pages}", step.part.label(self.time_of_day()), place.page + 1)
        } else {
            step.part.label(self.time_of_day()).to_string()
        };

        let bar = slim_bar(layout)
            .child(
                icon_button("office-leave", Icon::Close, "Leave for now", false, layout, theme)
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.back_to_tonight(cx))),
            )
            .child(div().flex_1().flex().gap(px(5.0)).children((0..total).map(|i| {
                let share = (fill - i as f32).clamp(0.0, 1.0);
                div()
                    .flex_1()
                    .h(px(3.0))
                    .rounded_full()
                    .bg(theme.border)
                    .child(div().h_full().rounded_full().w(relative(share)).bg(theme.rubric))
            })))
            // Moves on from anywhere, without reading to the end.
            .child(
                self.bar_link("office-skip", label, layout)
                    .aria_label("Move on")
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.advance_office(cx))),
            );
        let page = match step.part {
            Part::Psalm | Part::Reading => self.render_chapter(layout, layout.width, cx),
            Part::Memory => self.render_practice(layout, cx),
            Part::Verse | Part::OpeningPrayer | Part::Prayer => {
                self.render_office_text(&step, place, layout, window, cx)
            }
        };
        self.below_bar(bar, page, layout)
    }

    /// What comes next, as the last line of what is being read.
    pub(super) fn office_onward(&self, color: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let Some((place, step)) = self.office_step() else {
            return div().into_any_element();
        };
        let next_page = (place.page + 1 < self.office_pages(&step)).then_some(place.page + 1);
        let label = match (next_page, step.part) {
            (Some(page), Part::OpeningPrayer | Part::Prayer) => {
                step.prayers.get(page).and_then(|id| prayer_by_key(id)).map(|p| p.title.to_string())
            }
            (Some(page), _) => self.office_passages(&step).get(page).map(|p| {
                let book = self.state.books().iter().find(|b| b.id == p.book_id);
                format_passage_ref(p, book.map(|b| b.name.as_str()))
            }),
            // The first part still to do, looking onward and then back.
            (None, _) => self.state.vespers.today.as_ref().and_then(|today| {
                let open = |(i, s): &(usize, &Step)| *i != place.step && !s.done;
                today.steps.iter().enumerate().find(open).map(|(_, s)| s.part.label(self.time_of_day()).to_string())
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
                            self.verse_on_painting(d, layout.height - 320.0, self.share_daily_button(cx), layout, window).child(self.office_onward(on_painting(), cx))
                        }))
                        .child(self.painting_credit()),
                )
                .into_any_element();
        }
        let Some(prayer) = step.prayers.get(place.page).and_then(|id| prayer_by_key(id)) else {
            return div().flex_1().into_any_element();
        };
        let (title, text): (SharedString, SharedString) = (prayer.title.into(), prayer.text.into());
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
                            .pl(layout.target())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .text_size(layout.small_text())
                            .text_color(theme.text_muted)
                            .child(div().min_w_0().child(prayer.subtitle))
                            .child(self.share_prayer_button(prayer, layout, cx)),
                    )
                    .child(div().flex().justify_center().child(self.office_onward(theme.rubric, cx))),
            )
            .into_any_element()
    }

    // ----------------------------------------------------------------- Settings

    /// Changes the settings and rearranges what is left of today's office.
    pub(super) fn change_vespers(
        &mut self,
        change: impl FnOnce(&mut crate::vespers::Vespers),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.state.vespers);
        let reviews = self.state.review_times();
        self.state.vespers.rearrange(today(), &reviews);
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
        self.set_favourite(info, cx);
        self.load_daily_verse(cx);
        self.open_overlay(Overlay::Settings(SettingsTab::Vespers), window, cx);
    }

    pub(super) fn vespers_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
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
                            .child(part.label(self.time_of_day())),
                    )
                    .when(on, |d| {
                        d.child(arrow(Icon::ArrowUp, "Earlier", false, i > 0, cx))
                            .child(arrow(Icon::ArrowDown, "Later", true, i + 1 < count, cx))
                    })
                    .child(
                        div()
                            .id(("part", i))
                            .aria_label(part.label(self.time_of_day()))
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
            link_row(
                "daily-translation",
                chosen.as_ref().map_or_else(|| "The translation I’m reading".into(), |t| t.name.clone()),
                chosen
                    .as_ref()
                    .map_or_else(
                        || "Or choose a favourite, for search as well".into(),
                        |t| format!("Your favourite · {}", language_name(t)),
                    ),
                layout,
                theme,
            )
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_overlay(Overlay::Translations, window, cx);
                app.pick_daily(cx);
            })),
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
            // A timed office gives the reading whatever the rest leaves.
            .when(settings.has(Part::Reading) && settings.preset == Preset::Custom, |d| {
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
            .when(settings.has(Part::Prayer) || settings.has(Part::OpeningPrayer), |d| {
                d.child(row("Prayers each time").child(stepper(
                    "prayers-per-day",
                    settings.prayers_per_day.to_string().into(),
                    layout,
                    theme,
                    cx,
                    |app, step, cx| {
                        app.change_vespers(
                            |v| {
                                let most = v.settings.prayer_ids().len().max(1) as i32;
                                let now = v.settings.prayers_per_day as i32;
                                v.settings.prayers_per_day = (now + step).clamp(1, most) as u32;
                                v.settings.preset = Preset::Custom;
                            },
                            cx,
                        );
                    },
                )))
            });

        let (read, _) = self.state.vespers.plan_progress();
        let restart = (read > 0 || self.state.vespers.plan_verse > 0).then(|| {
            quiet_button("restart-plan", "Start the plan again", layout, theme).on_click(
                cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.change_vespers(|v| v.restart_plan(), cx);
                }),
            )
        });

        let prayers = group("Prayers").child(self.prayer_rotation(layout, cx));

        settings_page("settings-vespers", layout)
            .gap(px(26.0))
            .child(length)
            .child(daily)
            .child(parts)
            .children(reading)
            .child(amounts)
            .child(prayers)
            .children(restart)
            .into_any_element()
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

/// The bar over whatever Vespers has opened.
fn slim_bar(layout: Layout) -> Div {
    div().h(px(layout.bar())).w_full().px(px(8.0)).flex().items_center().gap(px(10.0))
}

/// How many lines `text` takes once it is wrapped to `width`.
fn count_lines(text: &[String], width: f32, ty: Type, window: &Window) -> usize {
    text.iter()
        .map(|line| {
            let run = TextRun {
                len: line.len(),
                font: font(ty.font),
                color: ty.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_text(line.clone().into(), px(ty.size), &[run], Some(px(width)), None)
                .map_or(1, |set| set.iter().map(|line| line.wrap_boundaries().len() + 1).sum())
        })
        .sum()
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
