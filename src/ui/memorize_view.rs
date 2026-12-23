use crate::ui::kit::ButtonLook;
use crate::theme::Theme;
use crate::ui::ornaments::{render_foliate_divider};
use gpui::{
    App, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px, relative,
};
use std::rc::Rc;

/// Filter pills for the My Deck list on the Memorize dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MemorizeFilter {
    #[default]
    All,
    Verses,
    Prayers,
    En,
    De,
    La,
}

impl MemorizeFilter {
    pub const ALL: [MemorizeFilter; 6] = [
        MemorizeFilter::All,
        MemorizeFilter::Verses,
        MemorizeFilter::Prayers,
        MemorizeFilter::En,
        MemorizeFilter::De,
        MemorizeFilter::La,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MemorizeFilter::All => "All",
            MemorizeFilter::Verses => "Verses",
            MemorizeFilter::Prayers => "Prayers",
            MemorizeFilter::En => "EN",
            MemorizeFilter::De => "DE",
            MemorizeFilter::La => "LA",
        }
    }

    pub fn matches(self, card: &DeckCardView) -> bool {
        match self {
            MemorizeFilter::All => true,
            MemorizeFilter::Verses => card.kind_label.eq_ignore_ascii_case("Verse"),
            MemorizeFilter::Prayers => card.kind_label.eq_ignore_ascii_case("Prayer"),
            MemorizeFilter::En => card.language_badge.eq_ignore_ascii_case("EN"),
            MemorizeFilter::De => card.language_badge.eq_ignore_ascii_case("DE"),
            MemorizeFilter::La => card.language_badge.eq_ignore_ascii_case("LA"),
        }
    }
}

/// View model for a single item in the user's memorization deck.
#[derive(Debug, Clone, PartialEq)]
pub struct DeckCardView {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Distinct short language badge, e.g. `"EN"`, `"DE"`, `"LA"`.
    pub language_badge: String,
    /// Item category label, e.g. `"Verse"` or `"Prayer"`.
    pub kind_label: String,
    /// Current progressive stage label, e.g. `"Read"`, `"Cloze"`, `"Phrases"`, `"1st Letters"`, `"Ref Quiz"`.
    pub stage_label: String,
    /// Normalized mastery progress in `0.0..=1.0`.
    pub mastery: f32,
    pub is_due: bool,
}

/// Decoupled view model for the Memorize tab dashboard.
#[derive(Debug, Clone, PartialEq)]
pub struct MemorizeDashboardView {
    pub phone: bool,
    pub daily_due_count: usize,
    pub daily_completed_count: usize,
    pub streak_days: u32,
    /// Overall deck mastery in `0.0..=1.0`.
    pub overall_mastery: f32,
    pub deck_items: Vec<DeckCardView>,
    pub active_filter: MemorizeFilter,
}

impl Default for MemorizeDashboardView {
    fn default() -> Self {
        Self {
            phone: false,
            daily_due_count: 0,
            daily_completed_count: 0,
            streak_days: 0,
            overall_mastery: 0.0,
            deck_items: Vec::new(),
            active_filter: MemorizeFilter::All,
        }
    }
}

impl MemorizeDashboardView {
    /// Returns deck cards matching the currently selected `active_filter`.
    pub fn filtered_deck_items(&self) -> Vec<&DeckCardView> {
        self.deck_items
            .iter()
            .filter(|card| self.active_filter.matches(card))
            .collect()
    }

    /// True when no items remain due today and at least one item was completed.
    pub fn is_daily_complete(&self) -> bool {
        self.daily_due_count == 0 && self.daily_completed_count > 0
    }

    /// Normalized daily session completion ratio in `0.0..=1.0`.
    pub fn daily_progress(&self) -> f32 {
        let total = self.daily_due_count + self.daily_completed_count;
        if total == 0 {
            0.0
        } else {
            (self.daily_completed_count as f32 / total as f32).clamp(0.0, 1.0)
        }
    }

    /// Sample dashboard data useful for standalone previews and tests.
    pub fn sample() -> Self {
        Self {
            phone: false,
            daily_due_count: 3,
            daily_completed_count: 5,
            streak_days: 12,
            overall_mastery: 0.68,
            active_filter: MemorizeFilter::All,
            deck_items: vec![
                DeckCardView {
                    id: "verse-jhn-3-16-en".into(),
                    title: "John 3:16".into(),
                    subtitle: "For God so loved the world that He gave His one and only Son..."
                        .into(),
                    language_badge: "EN".into(),
                    kind_label: "Verse".into(),
                    stage_label: "1st Letters".into(),
                    mastery: 0.82,
                    is_due: true,
                },
                DeckCardView {
                    id: "prayer-vaterunser-de".into(),
                    title: "Vaterunser".into(),
                    subtitle: "Vater unser im Himmel, geheiligt werde dein Name...".into(),
                    language_badge: "DE".into(),
                    kind_label: "Prayer".into(),
                    stage_label: "Phrases".into(),
                    mastery: 0.56,
                    is_due: true,
                },
                DeckCardView {
                    id: "prayer-pater-noster-la".into(),
                    title: "Pater Noster".into(),
                    subtitle: "Pater noster, qui es in caelis, sanctificetur nomen tuum...".into(),
                    language_badge: "LA".into(),
                    kind_label: "Prayer".into(),
                    stage_label: "Cloze".into(),
                    mastery: 0.41,
                    is_due: false,
                },
            ],
        }
    }
}

/// Callback hooks for wiring `render_memorize_dashboard` into `BibleApp` + `src/memorize/`.
#[derive(Clone, Default)]
pub struct MemorizeDashboardCallbacks {
    pub on_start_daily: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_start_freeplay: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_select_filter: Option<Rc<dyn Fn(MemorizeFilter, &mut Window, &mut App)>>,
    pub on_practice_item: Option<Rc<dyn Fn(String, &mut Window, &mut App)>>,
    pub on_remove_item: Option<Rc<dyn Fn(String, &mut Window, &mut App)>>,
    pub on_open_prayers: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl MemorizeDashboardCallbacks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_start_daily(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_start_daily = Some(Rc::new(f));
        self
    }

    pub fn on_start_freeplay(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_start_freeplay = Some(Rc::new(f));
        self
    }

    pub fn on_select_filter(
        mut self,
        f: impl Fn(MemorizeFilter, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_filter = Some(Rc::new(f));
        self
    }

    pub fn on_practice_item(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_practice_item = Some(Rc::new(f));
        self
    }

    pub fn on_remove_item(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove_item = Some(Rc::new(f));
        self
    }

    pub fn on_open_prayers(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open_prayers = Some(Rc::new(f));
        self
    }
}

/// Renders the Memorize tab dashboard and My Deck list.
pub fn render_memorize_dashboard(
    view: &MemorizeDashboardView,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let filtered_items = view.filtered_deck_items();

    div()
        .relative()
        .flex_1()
        .size_full()
        .bg(theme.bg_app)
        .text_color(theme.text_primary)
        .child(
            div()
                .id("memorize-dashboard-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(860.0))
                        .mx_auto()
                        .py(px(if view.phone { 18.0 } else { 32.0 }))
                        .px(px(if view.phone { 16.0 } else { 28.0 }))
                        .flex()
                        .flex_col()
                        .gap(px(20.0))
                        .child(render_top_cards(view, theme, callbacks))
                        .child(
                            div()
                                .w_full()
                                .py(px(2.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(render_foliate_divider(300.0)),
                        )
                        .child(render_deck_section(view, &filtered_items, theme, callbacks)),
                ),
        )
}

fn render_top_cards(
    view: &MemorizeDashboardView,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .map(|d| if view.phone { d.flex_col() } else { d.flex_row() })
        .gap(px(16.0))
        .child(render_daily_hero_card(view, theme, callbacks))
        .child(render_freeplay_card(view.phone, theme, callbacks))
}

fn render_daily_hero_card(
    view: &MemorizeDashboardView,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let due = view.daily_due_count;
    let completed = view.daily_completed_count;
    let total_today = due + completed;
    let mastery_pct = (view.overall_mastery.clamp(0.0, 1.0) * 100.0).round() as u32;
    let bar_ratio = if total_today > 0 {
        view.daily_progress()
    } else {
        view.overall_mastery.clamp(0.0, 1.0)
    };
    let is_complete = view.is_daily_complete();
    let has_due = due > 0;

    let headline = if has_due {
        if due == 1 {
            "1 item ready for today".to_string()
        } else {
            format!("{due} items ready for today")
        }
    } else if is_complete {
        "Done for today".to_string()
    } else {
        "Learn it by heart".to_string()
    };

    let subtitle = if has_due {
        "Verses and prayers come back just before you would forget them."
    } else if is_complete {
        "Every review is finished. You can still practise anything you like."
    } else {
        "Tap a verse while reading and choose Memorize, or choose prayers in Settings."
    };

    let cta_label = if has_due {
        "Start"
    } else {
        "Keep practising"
    };

    let cta_cb = if has_due {
        callbacks.on_start_daily.clone()
    } else {
        callbacks
            .on_start_freeplay
            .clone()
            .or_else(|| callbacks.on_start_daily.clone())
    };

    div()
        .relative()
        .overflow_hidden()
        .flex_1()
        .min_w(px(if view.phone { 0.0 } else { 360.0 }))
        .p(px(if view.phone { 20.0 } else { 24.0 }))
        .rounded(px(10.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.rubric)
                                .child("Today"),
                        )
                        .when(view.streak_days > 0, |d| {
                            d.child(
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded_full()
                                .bg(theme.rubric_soft)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.rubric)
                                .child(if view.streak_days == 1 {
                                    "1 day streak".to_string()
                                } else {
                                    format!("{} day streak", view.streak_days)
                                }),
                            )
                        }),
                )
                .child(
                    div()
                        .font_family(crate::theme::DISPLAY_FONT)
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(headline),
                )
                .child(
                    div()
                        .text_sm()
                        .line_height(px(20.0))
                        .text_color(theme.text_secondary)
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .child(format!("Overall mastery {mastery_pct}%")),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(if total_today > 0 {
                                    format!("{completed} of {total_today} reviewed today")
                                } else {
                                    format!("{} in deck", view.deck_items.len())
                                }),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(7.0))
                        .rounded_full()
                        .bg(theme.bg_surface_hover)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(bar_ratio))
                                .rounded_full()
                                .bg(if is_complete {
                                    theme.success
                                } else {
                                    theme.rubric
                                }),
                        ),
                ),
        )
        // Nothing to practise until something is in the deck.
        .when(!view.deck_items.is_empty(), |d| {
            d.child(
                div().flex().child(
                    div()
                        .id("memorize-start-daily-btn")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .text_size(px(15.0))
                        .primary_look(theme)
                        .on_click(move |_event, window, cx| {
                            if let Some(cb) = &cta_cb {
                                cb(window, cx);
                            }
                        })
                        .child(cta_label),
                ),
            )
        })
}

fn render_freeplay_card(
    phone: bool,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let on_freeplay = callbacks.on_start_freeplay.clone();

    div()
        .map(|d| if phone { d.w_full() } else { d.w(px(276.0)) })
        .p(px(22.0))
        .rounded(px(12.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("Any time"),
                )
                .child(
                    div()
                        .text_xl()
                        .font_family(crate::theme::DISPLAY_FONT)
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Free practice"),
                )
                .child(
                    div()
                        .text_sm()
                        .line_height(px(20.0))
                        .text_color(theme.text_secondary)
                        .child("Go through your deck in any order, without changing the schedule."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .pt(px(2.0))
                        .child(render_language_badge("EN", theme))
                        .child(render_language_badge("DE", theme))
                        .child(render_language_badge("LA", theme)),
                ),
        )
        .child(
            div()
                .id("memorize-start-freeplay-btn")
                .px(px(14.0))
                .py(px(9.0))
                .flex()
                .justify_center()
                .rounded(px(8.0))
                .text_size(px(15.0))
                .quiet_look(theme)
                .on_click(move |_event, window, cx| {
                    if let Some(cb) = &on_freeplay {
                        cb(window, cx);
                    }
                })
                .child("Practise freely"),
        )
}

fn render_deck_section(
    view: &MemorizeDashboardView,
    filtered_items: &[&DeckCardView],
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let on_open_prayers = callbacks.on_open_prayers.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xl()
                                .font_family(crate::theme::DISPLAY_FONT)
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("My Deck"),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "{} of {}",
                                    filtered_items.len(),
                                    view.deck_items.len()
                                )),
                        ),
                )
                // An empty deck has its own button for this.
                .when(!view.deck_items.is_empty(), |d| {
                    d.child(
                        div()
                            .id("memorize-prayers")
                            .h(px(if view.phone { 44.0 } else { 34.0 }))
                            .px(px(14.0))
                            .flex()
                            .items_center()
                            .rounded(px(8.0))
                            .text_size(px(15.0))
                            .quiet_look(theme)
                            .on_click(move |_event, window, cx| {
                                if let Some(cb) = &on_open_prayers {
                                    cb(window, cx);
                                }
                            })
                            .child("Choose prayers"),
                    )
                }),
        )
        .child(render_filter_bar(view.active_filter, theme, callbacks))
        .child(if filtered_items.is_empty() {
            render_empty_deck_state(view, theme, callbacks).into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(
                    filtered_items
                        .iter()
                        .map(|card| render_deck_card(card, theme, callbacks)),
                )
                .into_any_element()
        })
}

fn render_filter_bar(
    active: MemorizeFilter,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap(px(8.0))
        .children(MemorizeFilter::ALL.into_iter().map(|filter| {
            let is_active = filter == active;
            let on_select = callbacks.on_select_filter.clone();
            let elem_id = SharedString::from(format!("memorize-filter-{}", filter.label()));

            div()
                .id(elem_id)
                .px(px(12.0))
                .py(px(5.0))
                .rounded_full()
                .border_1()
                .text_xs()
                .cursor_pointer()
                .when(is_active, |d| {
                    d.bg(theme.rubric_soft)
                        .border_color(theme.rubric)
                        .text_color(theme.rubric)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!is_active, |d| {
                    d.bg(theme.bg_surface)
                        .border_color(theme.border)
                        .text_color(theme.text_secondary)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                })
                .on_click(move |_event, window, cx| {
                    if let Some(cb) = &on_select {
                        cb(filter, window, cx);
                    }
                })
                .child(filter.label())
        }))
}

fn render_deck_card(
    card: &DeckCardView,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let mastery = card.mastery.clamp(0.0, 1.0);
    let mastery_pct = (mastery * 100.0).round() as u32;
    let practice_id = card.id.clone();
    let remove_id = card.id.clone();
    let on_practice = callbacks.on_practice_item.clone();
    let on_remove = callbacks.on_remove_item.clone();

    div()
        .w_full()
        .p(px(16.0))
        .rounded(px(10.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(card.title.clone()),
                        )
                        .child(render_language_badge(&card.language_badge, theme))
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_sidebar)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(card.kind_label.clone()),
                        )
                        .when(card.is_due, |d| {
                            d.child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(theme.hl_gold)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.warning)
                                    .child("Due"),
                            )
                        }),
                )
                .child(
                    div()
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded_full()
                        .bg(theme.rubric_soft)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.rubric)
                        .child(card.stage_label.clone()),
                ),
        )
        .when(!card.subtitle.is_empty(), |d| {
            d.child(
                div()
                    .text_sm()
                    .line_height(px(20.0))
                    .text_color(theme.text_secondary)
                    .child(card.subtitle.clone()),
            )
        })
        .child(
            div()
                .pt(px(4.0))
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .w(px(140.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(theme.bg_surface_hover)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(mastery))
                                        .rounded_full()
                                        .bg(if mastery >= 0.85 {
                                            theme.success
                                        } else {
                                            theme.rubric
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{mastery_pct}% mastery")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("deck-practice-{}", card.id)))
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .text_size(px(15.0))
                                .quiet_look(theme)
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_practice {
                                        cb(practice_id.clone(), window, cx);
                                    }
                                })
                                .child("Practice"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("deck-remove-{}", card.id)))
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .text_size(px(15.0))
                                .quiet_look(theme)
                                .on_click(move |_event, window, cx| {
                                    if let Some(cb) = &on_remove {
                                        cb(remove_id.clone(), window, cx);
                                    }
                                })
                                .child("Remove"),
                        ),
                ),
        )
}

fn render_empty_deck_state(
    view: &MemorizeDashboardView,
    theme: Theme,
    callbacks: &MemorizeDashboardCallbacks,
) -> impl IntoElement {
    let on_open_prayers = callbacks.on_open_prayers.clone();
    let (title, message) = if view.deck_items.is_empty() {
        (
            "Nothing to learn yet",
            "While reading, tap a verse and choose Memorize. Prayers are in Settings, where you can read each one and choose its languages.",
        )
    } else {
        ("Nothing of this kind", "Choose another filter above, or add a verse or prayer.")
    };

    div()
        .w_full()
        .p(px(28.0))
        .rounded(px(10.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(title),
        )
        .child(
            div()
                .max_w(px(460.0))
                .text_sm()
                .text_center()
                .text_color(theme.text_secondary)
                .child(message),
        )
        .child(
            div()
                .id("memorize-empty-prayers")
                .mt(px(4.0))
                .h(px(if view.phone { 44.0 } else { 36.0 }))
                .px(px(16.0))
                .flex()
                .items_center()
                .rounded(px(8.0))
                .text_size(px(15.0))
                .primary_look(theme)
                .on_click(move |_event, window, cx| {
                    if let Some(cb) = &on_open_prayers {
                        cb(window, cx);
                    }
                })
                .child("Choose prayers"),
        )
}

/// Shared distinct language badge (`EN` / `DE` / `LA`) styled with cohesive theme tokens.
pub fn render_language_badge(badge: &str, theme: Theme) -> impl IntoElement {
    let upper = badge.to_uppercase();
    let (bg, fg) = match upper.as_str() {
        "EN" => (theme.hl_sky, theme.text_primary),
        "DE" => (theme.hl_gold, theme.text_primary),
        "LA" => (theme.hl_lavender, theme.text_primary),
        _ => (theme.rubric_soft, theme.rubric),
    };

    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(upper)
}

/// Accessible foreground text color for solid accent/success buttons across all 3 themes.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_kind_and_language() {
        let mut view = MemorizeDashboardView::sample();
        assert_eq!(view.filtered_deck_items().len(), 3);

        view.active_filter = MemorizeFilter::Verses;
        assert_eq!(view.filtered_deck_items().len(), 1);
        assert_eq!(view.filtered_deck_items()[0].id, "verse-jhn-3-16-en");

        view.active_filter = MemorizeFilter::Prayers;
        assert_eq!(view.filtered_deck_items().len(), 2);

        view.active_filter = MemorizeFilter::De;
        assert_eq!(view.filtered_deck_items().len(), 1);
        assert_eq!(view.filtered_deck_items()[0].language_badge, "DE");

        view.active_filter = MemorizeFilter::La;
        assert_eq!(view.filtered_deck_items().len(), 1);
        assert_eq!(view.filtered_deck_items()[0].language_badge, "LA");
    }

    #[test]
    fn daily_progress_and_completion_helpers() {
        let mut view = MemorizeDashboardView::sample();
        assert!(!view.is_daily_complete());
        assert!((view.daily_progress() - (5.0 / 8.0)).abs() < 1e-4);

        view.daily_due_count = 0;
        assert!(view.is_daily_complete());
        assert!((view.daily_progress() - 1.0).abs() < 1e-4);
    }
}
