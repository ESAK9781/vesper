//! The reminders page of the settings, handing the schedule over to the phone,
//! and opening what a notification leads to.

use crate::memorize::prayers::{BuiltinPrayer, search_prayers};
use crate::models::AppTab;
use crate::platform::reminders::{self as phone, Access, Delivery};
use crate::reminders::{HandOver, Kind, MINUTES_IN_A_DAY, Reminders, Target, Verses, Weekdays, verses_ahead};
use crate::state::{Overlay, SettingsTab};
use crate::theme::Theme;
use crate::ui::BibleApp;
use crate::ui::kit::{Icon, Layout, icon, icon_button, quiet_button, section_label, switch};
use crate::ui::pager::Page;
use crate::ui::settings::{link_row, note, settings_page};
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::prayer_library::language_name;
use crate::vespers::today;
use crate::vespers::{prayer_by_key, prayer_key};
use chrono::{Local, NaiveDate};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, IntoElement, ParentElement, SharedString,
    Stateful, Styled, Window, div, prelude::*, px,
};
use std::time::Duration;

/// Changes are handed over together, once things have settled a little.
const SETTLED: Duration = Duration::from_millis(1200);

/// Which part of the page is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Place {
    #[default]
    List,
    /// One prayer time, by its id.
    PrayerTime(u32),
    /// The prayers to choose from for it.
    Prayers(u32),
}

/// One time that can be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Daily(Kind, usize),
    Prayer(u32),
}

pub struct RemindersPage {
    pub chosen: Reminders,
    /// Set by itself, except for pictures and tests.
    pub delivery: Delivery,
    /// What Android allows, once it has said so.
    pub access: Option<Access>,
    place: Place,
    label_input: Entity<TextInput>,
    /// The verses to hand over, with the day and the translation they are for.
    verses: Option<((NaiveDate, String), Verses)>,
    /// What verses are being looked up for.
    seeking: Option<(NaiveDate, String)>,
    /// A hand-over is about to happen.
    waiting: bool,
    /// What the phone was given last.
    given: String,
}

impl RemindersPage {
    pub fn new(cx: &mut Context<BibleApp>) -> Self {
        let label_input = cx.new(|cx| TextInput::new("A name, if you like", false, cx));
        cx.subscribe(&label_input, |app, input, event, cx| {
            if let (InputEvent::Changed, Place::PrayerTime(id)) = (event, app.reminders.place) {
                let label = input.read(cx).text().to_string();
                app.change_reminders(
                    |r| {
                        if let Some(prayer) = r.prayer_mut(id) {
                            prayer.label = label;
                        }
                    },
                    cx,
                );
            }
        })
        .detach();
        // Anything that changes on screen may change what a reminder says.
        cx.observe_self(|app, cx| app.hand_over_soon(cx)).detach();
        Self {
            chosen: Reminders::load(),
            delivery: phone::delivery(),
            access: None,
            place: Place::List,
            label_input,
            verses: None,
            seeking: None,
            waiting: false,
            given: String::new(),
        }
    }

    /// Whether there is anything to say about reminders on this device.
    pub(super) fn offered(&self) -> bool {
        self.delivery != Delivery::None
    }

    /// For the list of settings on a phone.
    pub(super) fn summary(&self) -> String {
        match (self.delivery, self.chosen.count()) {
            (Delivery::App, 0) => "None yet".into(),
            (Delivery::App, count) => format!("{count} on"),
            _ => "In the Android app".into(),
        }
    }

    /// Goes one step back within the page. Returns whether there was one.
    pub(super) fn back(&mut self) -> bool {
        self.place = match self.place {
            Place::List => return false,
            Place::PrayerTime(_) => Place::List,
            Place::Prayers(id) => Place::PrayerTime(id),
        };
        true
    }

    /// As the phone itself shows the time.
    fn clock(&self, minutes: u16) -> String {
        let (hour, minute) = (minutes / 60, minutes % 60);
        if self.access.as_ref().is_none_or(|a| a.clock24) {
            return format!("{hour:02}:{minute:02}");
        }
        let half = if hour < 12 { "am" } else { "pm" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    }

    fn time(&self, slot: Slot) -> Option<u16> {
        match slot {
            Slot::Daily(kind, at) => self.chosen.daily(kind).times.get(at).copied(),
            Slot::Prayer(id) => self.chosen.prayer(id).map(|p| p.time),
        }
    }
}

impl BibleApp {
    pub(super) fn enter_reminders(&mut self, cx: &mut Context<Self>) {
        self.reminders.place = Place::List;
        self.ask_for_access(false, cx);
    }

    /// Everything was erased, so the phone forgets its reminders as well.
    pub(super) fn start_reminders_over(&mut self, cx: &mut Context<Self>) {
        self.reminders.chosen = Reminders::load();
        self.reminders.place = Place::List;
        self.reminders.verses = None;
        self.reminders.given.clear();
        self.hand_over(cx);
    }

    /// The app came to the front or left it.
    pub fn attend(&mut self, in_front: bool, cx: &mut Context<Self>) {
        self.hand_over(cx);
        if in_front {
            // The reader may be back from the phone's settings.
            self.ask_for_access(false, cx);
        }
    }

    fn change_reminders(&mut self, change: impl FnOnce(&mut Reminders), cx: &mut Context<Self>) {
        change(&mut self.reminders.chosen);
        self.reminders.chosen.save();
        cx.notify();
    }

    /// Learns what Android allows. `asking` lets it put the question to the
    /// reader, which happens only when a reminder is turned on.
    fn ask_for_access(&mut self, asking: bool, cx: &mut Context<Self>) {
        if self.reminders.delivery != Delivery::App {
            return;
        }
        cx.spawn(async move |this, cx| {
            let access = phone::access(asking).await;
            let _ = this.update(cx, |app, cx| {
                if access.is_some() && access != app.reminders.access {
                    app.reminders.access = access;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn switch_reminder(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if kind == Kind::Verse && self.reminders.verses.is_none() {
            // Good enough until the reader's own translation has been looked up.
            self.reminders.verses = Some(((today(), String::new()), verses_ahead(today(), None)));
        }
        self.change_reminders(|r| r.daily_mut(kind).on ^= true, cx);
        if self.reminders.chosen.daily(kind).on {
            self.ask_for_access(true, cx);
        }
    }

    fn switch_prayer_time(&mut self, id: u32, cx: &mut Context<Self>) {
        let change = |r: &mut Reminders| {
            if let Some(prayer) = r.prayer_mut(id) {
                prayer.on ^= true;
            }
        };
        self.change_reminders(change, cx);
        if self.reminders.chosen.prayer(id).is_some_and(|p| p.on) {
            self.ask_for_access(true, cx);
        }
    }

    pub fn add_prayer_time(&mut self, cx: &mut Context<Self>) {
        let mut id = 0;
        self.change_reminders(|r| id = r.add_prayer(), cx);
        self.open_prayer_time(id, cx);
        self.ask_for_access(true, cx);
    }

    fn open_prayer_time(&mut self, id: u32, cx: &mut Context<Self>) {
        self.reminders.place = Place::PrayerTime(id);
        let label = self.reminders.chosen.prayer(id).map(|p| p.label.clone()).unwrap_or_default();
        self.reminders.label_input.update(cx, |input, cx| input.set_text(&label, cx));
        cx.notify();
    }

    fn set_reminder_time(&mut self, slot: Slot, minutes: u16, cx: &mut Context<Self>) {
        if minutes >= MINUTES_IN_A_DAY {
            return;
        }
        let change = |r: &mut Reminders| match slot {
            Slot::Daily(kind, at) => {
                let times = &mut r.daily_mut(kind).times;
                if let Some(time) = times.get_mut(at) {
                    *time = minutes;
                    times.sort_unstable();
                    times.dedup();
                }
            }
            Slot::Prayer(id) => {
                if let Some(prayer) = r.prayer_mut(id) {
                    prayer.time = minutes;
                }
            }
        };
        self.change_reminders(change, cx);
    }

    fn pick_reminder_time(&mut self, slot: Slot, cx: &mut Context<Self>) {
        let Some(now) = self.reminders.time(slot) else { return };
        cx.spawn(async move |this, cx| {
            if let Some(minutes) = phone::pick_time(now).await {
                let _ = this.update(cx, |app, cx| app.set_reminder_time(slot, minutes, cx));
            }
        })
        .detach();
    }

    // ------------------------------------------------------------ Handing over

    fn hand_over_soon(&mut self, cx: &mut Context<Self>) {
        if self.reminders.delivery != Delivery::App || self.reminders.waiting {
            return;
        }
        self.reminders.waiting = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = this.update(cx, |app, cx| {
                app.reminders.waiting = false;
                app.hand_over(cx);
            });
        })
        .detach();
    }

    /// Gives the phone the schedule and what it depends on, if that is new.
    fn hand_over(&mut self, cx: &mut Context<Self>) {
        if self.reminders.delivery != Delivery::App {
            return;
        }
        if self.reminders.chosen.daily(Kind::Verse).on {
            self.find_verses(cx);
        }
        let verses = self.reminders.verses.as_ref().map(|(_, verses)| verses.clone());
        let given = HandOver::new(&self.reminders.chosen, &self.state, verses, Local::now());
        match serde_json::to_string(&given) {
            Ok(given) if given != self.reminders.given => {
                phone::hand_over(&given);
                self.reminders.given = given;
            }
            Ok(_) => {}
            Err(err) => log::error!("could not write the reminders: {err}"),
        }
    }

    /// Looks up the verses of the coming days in the translation that shows
    /// them in Vespers, once a day.
    fn find_verses(&mut self, cx: &mut Context<Self>) {
        let wanted = (today(), self.state.favourite().id.clone());
        let page = &mut self.reminders;
        let found = page.verses.as_ref().is_some_and(|(have, _)| *have == wanted);
        if found || page.seeking.as_ref() == Some(&wanted) {
            return;
        }
        page.seeking = Some(wanted.clone());
        let source = self.state.bible_repo.source();
        cx.spawn(async move |this, cx| {
            let (date, id) = &wanted;
            source.ensure_complete(id).await;
            let (from, wanted_id) = (*date, id.clone());
            let verses = cx
                .background_executor()
                .spawn(async move {
                    let _ = source.load_complete(&wanted_id);
                    verses_ahead(from, Some((&source, &wanted_id)))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.reminders.seeking.as_ref() == Some(&wanted) {
                    app.reminders.seeking = None;
                    app.reminders.verses = Some((wanted, verses));
                    app.hand_over(cx);
                }
            });
        })
        .detach();
    }

    // ------------------------------------------------------------- Coming back

    /// Opens what a notification is about.
    pub fn open_reminder(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = Target::parse(target) else { return };
        match target {
            // Within Vespers already, its place is kept.
            Target::Vespers if self.state.office_place.is_some() => {
                self.close_overlay(window, cx);
                self.count_time();
                self.state.active_tab = AppTab::Vespers;
            }
            Target::Vespers | Target::Verse => {
                self.select_tab(AppTab::Vespers, window, cx);
                self.show_tonight(Page::Verse, cx);
            }
            Target::Memorize => self.select_tab(AppTab::Memorize, window, cx),
            Target::Reading => self.select_tab(AppTab::Read, window, cx),
            Target::Prayer(key) => {
                self.open_overlay(Overlay::Settings(SettingsTab::Prayers), window, cx);
                if let Some(prayer) = key.as_deref().and_then(prayer_by_key) {
                    if !self.show_prayer(prayer.id, prayer.language, cx) {
                        self.find_prayers("", None, prayer.language, cx);
                        self.show_prayer(prayer.id, prayer.language, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    // --------------------------------------------------------------- The page

    pub(super) fn reminders_page(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        if self.reminders.delivery != Delivery::App {
            return settings_page("settings-reminders", layout)
                .child(note(
                    "Reminders come with the Android app. A web page cannot send them while it is closed.",
                    layout,
                    theme,
                ))
                .into_any_element();
        }
        self.reminders.label_input.update(cx, |input, _| input.theme = theme);
        match self.reminders.place {
            Place::PrayerTime(id) => return self.prayer_time_page(id, layout, cx),
            Place::Prayers(id) => return self.prayer_choice(id, layout, cx),
            Place::List => {}
        }
        let kinds: Vec<_> = Kind::ALL.iter().map(|kind| self.reminder(*kind, layout, cx)).collect();
        settings_page("settings-reminders", layout)
            .gap(px(20.0))
            .children(self.access_notice(layout, cx))
            .child(div().flex().flex_col().children(kinds))
            .child(self.prayer_times(layout, cx))
            .child(note(
                "Your phone keeps the reminders itself. To save its battery, one may come a few minutes late.",
                layout,
                theme,
            ))
            .into_any_element()
    }

    /// Says so if Android holds the reminders back, and where to change that.
    fn access_notice(&self, layout: Layout, cx: &mut Context<Self>) -> Option<Div> {
        let theme = self.state.theme;
        let refused = self.reminders.access.as_ref().is_some_and(|a| !a.allowed);
        (refused && self.reminders.chosen.count() > 0).then(|| {
            div()
                .p(px(16.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(theme.rubric.opacity(0.5))
                .bg(theme.rubric_soft)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(layout.ui_text())
                        .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                        .text_color(theme.text_primary)
                        .child(
                            "Android does not let Vesper send notifications. Allow them in the phone’s settings \
                             for the reminders below to arrive.",
                        ),
                )
                .child(div().flex().child(
                    quiet_button("phone-settings", "Open the phone’s settings", layout, theme)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, _| phone::open_phone_settings())),
                ))
        })
    }

    fn reminder(&self, kind: Kind, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let page = &self.reminders;
        let daily = page.chosen.daily(kind);
        let blocked = daily.on && page.access.as_ref().is_some_and(|a| a.allowed && a.blocked.iter().any(|b| b == kind.id()));
        let several = daily.times.len() > 1;
        let times = daily.times.iter().enumerate().map(|(i, time)| {
            div()
                .flex()
                .items_center()
                .child(self.time_button(Slot::Daily(kind, i), *time, layout, cx))
                .when(several, |d| {
                    d.child(
                        icon_button((kind.label(), i), Icon::Close, "Remove this time", false, layout, theme)
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.change_reminders(|r| r.remove_time(kind, i), cx);
                            })),
                    )
                })
        });
        let times: Vec<_> = times.collect();
        let more = page.chosen.takes_another(kind).then(|| {
            icon_button((kind.label(), 9usize), Icon::Plus, "Add a second time", false, layout, theme).on_click(
                cx.listener(move |app, _: &ClickEvent, _, cx| {
                    app.change_reminders(|r| r.add_time(kind), cx);
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .when(kind != Kind::ALL[0], |d| d.border_t_1().border_color(theme.border))
            .child(
                switch_row(kind.id(), kind.label(), kind.description(), daily.on, layout, theme)
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.switch_reminder(kind, cx))),
            )
            .when(daily.on, |d| {
                d.child(
                    div()
                        .pb(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when(blocked, |d| {
                            d.child(
                                note("Turned off in the phone’s settings. Tap to change that.", layout, theme)
                                    .text_color(theme.rubric)
                                    .id((kind.label(), 8usize))
                                    .py(px(12.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|_, _: &ClickEvent, _, _| phone::open_phone_settings())),
                            )
                        })
                        .child(div().flex().flex_wrap().items_center().gap(px(8.0)).children(times).children(more))
                        .child(self.weekdays(kind.id(), daily.days, layout, cx, move |r, day| {
                            r.daily_mut(kind).days.toggle(day);
                        })),
                )
            })
    }

    fn time_button(&self, slot: Slot, time: u16, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = match slot {
            Slot::Daily(kind, i) => SharedString::from(format!("time-{}-{i}", kind.id())),
            Slot::Prayer(id) => SharedString::from(format!("time-prayer-{id}")),
        };
        quiet_button(id, self.reminders.clock(time), layout, self.state.theme)
            .aria_label("Change the time")
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.pick_reminder_time(slot, cx)))
    }

    fn weekdays(
        &self,
        id: &'static str,
        days: Weekdays,
        layout: Layout,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Reminders, usize) + Copy + 'static,
    ) -> Div {
        let theme = self.state.theme;
        div().flex().gap(px(2.0)).ml(px(-4.0)).max_w(px(340.0)).children(Weekdays::NAMES.iter().enumerate().map(
            |(day, (initial, name))| {
                let on = days.has(day);
                div()
                    .id((id, day))
                    .aria_label(*name)
                    .flex_1()
                    .h(layout.target())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.change_reminders(|r| toggle(r, day), cx);
                    }))
                    .child(
                        div()
                            .size(px(if layout.phone { 36.0 } else { 28.0 }))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(layout.small_text())
                            .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .map(|d| {
                                if on {
                                    d.bg(theme.rubric_soft)
                                        .border_1()
                                        .border_color(theme.rubric.opacity(0.55))
                                        .text_color(theme.rubric)
                                } else {
                                    d.text_color(theme.text_muted)
                                }
                            })
                            .child(*initial),
                    )
            },
        ))
    }

    fn prayer_times(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let rows: Vec<_> = self
            .reminders
            .chosen
            .prayers
            .iter()
            .map(|prayer| {
                let (id, on) = (prayer.id, prayer.on);
                let detail = format!("{} · {}", self.reminders.clock(prayer.time), prayer.days.describe());
                div()
                    .flex()
                    .items_center()
                    .child(
                        link_row(("prayer-time", id as usize), prayer.title(), detail, layout, theme)
                            .flex_1()
                            .min_w_0()
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.open_prayer_time(id, cx))),
                    )
                    .child(
                        div()
                            .id(("prayer-switch", id as usize))
                            .aria_label("On or off")
                            .pl(px(12.0))
                            .h(px(44.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .child(switch(on, theme))
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.switch_prayer_time(id, cx))),
                    )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_label("Prayer times", layout, theme))
            .when(rows.is_empty(), |d| {
                d.child(note("Any prayer at any hour, such as the Angelus at noon.", layout, theme))
            })
            .children(rows)
            .child(
                div().pt(px(4.0)).flex().child(
                    quiet_button("add-prayer-time", "Add a prayer time", layout, theme)
                        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.add_prayer_time(cx))),
                ),
            )
    }

    fn prayer_time_page(&self, id: u32, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let Some(prayer) = self.reminders.chosen.prayer(id) else {
            return div().into_any_element();
        };
        let group =
            |label: &'static str| div().flex().flex_col().gap(px(8.0)).child(section_label(label, layout, theme));
        settings_page("prayer-time", layout)
            .when(!layout.phone, |d| d.child(self.back_row("Reminders", layout, cx).px(px(0.0)).ml(px(-8.0))))
            .child(
                group("When")
                    .child(div().flex().child(self.time_button(Slot::Prayer(id), prayer.time, layout, cx)))
                    .child(self.weekdays("prayer-days", prayer.days, layout, cx, move |r, day| {
                        if let Some(prayer) = r.prayer_mut(id) {
                            prayer.days.toggle(day);
                        }
                    })),
            )
            .child(
                group("Prayer").child(
                    link_row(
                        "choose-prayer",
                        prayer.prayer_title().unwrap_or("None chosen"),
                        "Opens when you tap the reminder",
                        layout,
                        theme,
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.reminders.place = Place::Prayers(id);
                        app.prayer_input.update(cx, |input, cx| input.set_text("", cx));
                        cx.notify();
                    })),
                ),
            )
            .child(
                group("Name").child(
                    div()
                        .w_full()
                        .h(px(if layout.phone { 46.0 } else { 38.0 }))
                        .px(px(12.0))
                        .rounded(px(10.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
                        .line_height(px(22.0))
                        .child(self.reminders.label_input.clone()),
                ),
            )
            .child(div().flex().child(
                quiet_button("remove-prayer-time", "Remove", layout, theme).text_color(theme.danger).on_click(
                    cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.reminders.place = Place::List;
                        app.change_reminders(|r| r.prayers.retain(|p| p.id != id), cx);
                        app.focus_page(window, cx);
                    }),
                ),
            ))
            .into_any_element()
    }

    /// The prayers said in Vespers and then the library, or what a search finds.
    fn prayer_choice(&self, id: u32, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        /// More than this is for the search to narrow down.
        const MOST: usize = 40;
        let theme = self.state.theme;
        let chosen = self.reminders.chosen.prayer(id).and_then(|p| p.prayer.clone());
        let query = self.prayer_input.read(cx).text().trim().to_string();
        // Its language too, where it is not the one of the library.
        let title = |prayer: &BuiltinPrayer| -> SharedString {
            if prayer.language == self.prayers.language {
                prayer.title.into()
            } else {
                format!("{} · {}", prayer.title, language_name(prayer.language)).into()
            }
        };
        let mut options: Vec<(Option<String>, SharedString)> = Vec::new();
        if query.is_empty() {
            options.push((None, "None".into()));
            let said = &self.state.vespers.settings.prayers;
            for key in chosen.iter().chain(said) {
                if let Some(prayer) = prayer_by_key(key)
                    && options.iter().all(|(k, _)| k.as_ref() != Some(key))
                {
                    options.push((Some(key.clone()), title(prayer)));
                }
            }
        }
        for prayer in search_prayers(&query, self.prayers.language, None) {
            let key = Some(prayer_key(prayer.id, prayer.language));
            if options.iter().all(|(k, _)| *k != key) {
                options.push((key, title(prayer)));
            }
        }
        let more = options.len() > MOST;
        options.truncate(MOST);
        let nothing = options.is_empty();
        let rows: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(i, (key, title))| {
                let active = key == chosen;
                div()
                    .id(("prayer-option", i))
                    .h(px(if layout.phone { 50.0 } else { 38.0 }))
                    .flex_shrink_0()
                    .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(layout.ui_text())
                    .text_color(if active { theme.rubric } else { theme.text_primary })
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .when(active, |d| d.child(icon(Icon::Check, 18.0, theme.rubric)))
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.reminders.place = Place::PrayerTime(id);
                        app.focus_page(window, cx);
                        let key = key.clone();
                        app.change_reminders(
                            |r| {
                                if let Some(prayer) = r.prayer_mut(id) {
                                    prayer.prayer = key;
                                }
                            },
                            cx,
                        );
                    }))
            })
            .collect();
        settings_page("prayer-choice", layout)
            .gap(px(10.0))
            .when(!layout.phone, |d| d.child(self.back_row("Prayer time", layout, cx).px(px(0.0)).ml(px(-8.0))))
            .child(self.input_box(&self.prayer_input, layout, Icon::Search))
            .child(div().flex().flex_col().children(rows))
            .when(more, |d| d.child(note("Search to find more prayers.", layout, theme)))
            .when(nothing, |d| d.child(note("No prayer found.", layout, theme)))
            .into_any_element()
    }
}

fn switch_row(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .aria_label(title)
        .min_h(px(if layout.phone { 66.0 } else { 54.0 }))
        .py(px(8.0))
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
                        .line_height(px(21.0))
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .child(note(detail, layout, theme)),
        )
        .child(switch(on, theme))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_notification_opens_its_place_and_back_leaves_it(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, window, cx| {
            for (target, tab) in [
                ("verse", AppTab::Vespers),
                ("memorize", AppTab::Memorize),
                ("reading", AppTab::Read),
                ("vespers", AppTab::Vespers),
            ] {
                app.open_settings(window, cx);
                app.open_reminder(target, window, cx);
                assert_eq!((app.state.active_tab, app.state.overlay), (tab, None), "{target}");
            }
            app.open_reminder("nonsense", window, cx);
            assert_eq!(app.state.overlay, None);
            app.open_reminder("prayer:lords-prayer::lat", window, cx);
            assert_eq!(app.state.overlay, Some(Overlay::Settings(SettingsTab::Prayers)));
            let mut steps = 0;
            while app.go_back(window, cx) {
                steps += 1;
                assert!(steps < 6);
            }
            assert_eq!((app.state.overlay, app.state.active_tab), (None, AppTab::Read));
        });
    }

    #[gpui::test]
    fn a_tap_during_vespers_does_not_end_it(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, window, cx| {
            app.select_tab(AppTab::Vespers, window, cx);
            app.begin_office(cx);
            let place = app.state.office_place;
            assert!(place.is_some());
            app.open_reminder("vespers", window, cx);
            assert_eq!(app.state.office_place, place);
        });
    }

    #[gpui::test]
    fn choices_are_saved_and_starting_over_forgets_them(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, window, cx| {
            app.reminders.delivery = Delivery::App;
            assert!(app.reminders.offered());
            app.switch_reminder(Kind::Verse, cx);
            app.add_prayer_time(cx);
            app.set_reminder_time(Slot::Daily(Kind::Verse, 0), 6 * 60, cx);
            let saved = Reminders::load();
            assert_eq!((saved.count(), saved.daily(Kind::Verse).times.as_slice()), (2, [360].as_slice()));
            app.hand_over(cx);
            assert!(app.reminders.given.contains("\"minutes\":360"));
            assert!(app.reminders.back() && !app.reminders.back());
            app.erase_everything(window, cx);
            assert_eq!(app.reminders.chosen, Reminders::default());
            assert!(app.reminders.given.contains("\"alarms\":[]"));
        });
    }

    #[gpui::test]
    fn times_read_as_on_the_phone(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, _, _| {
            assert_eq!(app.reminders.clock(21 * 60 + 5), "21:05");
            app.reminders.access = Some(Access { allowed: true, ..Access::default() });
            let shown = [0, 9 * 60, 12 * 60, 21 * 60 + 5].map(|t| app.reminders.clock(t));
            assert_eq!(shown, ["12:00 am", "9:00 am", "12:00 pm", "9:05 pm"]);
        });
    }
}
