use crate::models::{LanguageCode, TranslationInfo};
use crate::theme::Theme;
use gpui::{
    App, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div,
    hsla, prelude::*, px,
};
use std::rc::Rc;

/// Language filter pills in the Dynamic Translation / Material Picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguageFilter {
    #[default]
    All,
    English,
    German,
    Latin,
    More,
}

impl LanguageFilter {
    pub const ALL: [LanguageFilter; 5] = [
        LanguageFilter::All,
        LanguageFilter::English,
        LanguageFilter::German,
        LanguageFilter::Latin,
        LanguageFilter::More,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LanguageFilter::All => "All",
            LanguageFilter::English => "English",
            LanguageFilter::German => "Deutsch",
            LanguageFilter::Latin => "Latina",
            LanguageFilter::More => "More",
        }
    }

    /// Returns `true` if `lang` matches this filter bucket.
    pub fn matches_language(self, lang: &LanguageCode) -> bool {
        let normalized = lang.0.to_lowercase();
        let is_en = matches!(normalized.as_str(), "eng" | "en");
        let is_de = matches!(normalized.as_str(), "deu" | "de");
        let is_la = matches!(normalized.as_str(), "lat" | "la");

        match self {
            LanguageFilter::All => true,
            LanguageFilter::English => is_en,
            LanguageFilter::German => is_de,
            LanguageFilter::Latin => is_la,
            LanguageFilter::More => !is_en && !is_de && !is_la,
        }
    }
}

/// Availability status of a translation or biblical material item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TranslationStatus {
    Bundled,
    Cached,
    Download,
}

impl TranslationStatus {
    pub fn label(self) -> &'static str {
        match self {
            TranslationStatus::Bundled => "Bundled",
            TranslationStatus::Cached => "Cached",
            TranslationStatus::Download => "Download",
        }
    }
}

/// View-model for a single translation or biblical material row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationItemView {
    pub id: String,
    /// Short code badge (e.g., `"BSB"`, `"L12"`, `"CLV"`).
    pub code: String,
    /// Full human-readable name.
    pub name: String,
    /// ISO 639-3 language code (renders `EN` / `DE` / `LA` badge).
    pub language: LanguageCode,
    /// Bundled, Cached, or Download.
    pub status: TranslationStatus,
    /// Whether this translation is currently active in the reader.
    pub is_selected: bool,
    /// Whether this item is actively downloading.
    pub is_downloading: bool,
    /// Optional material category (e.g., `"Bible"`, `"Deuterocanon"`, `"Commentary"`).
    pub category_label: Option<String>,
}

impl TranslationItemView {
    /// Builds a `TranslationItemView` from shared `TranslationInfo` metadata.
    pub fn from_info(
        info: &TranslationInfo,
        status: TranslationStatus,
        is_selected: bool,
    ) -> Self {
        Self {
            id: info.id.clone(),
            code: info.code.clone(),
            name: info.name.clone(),
            language: LanguageCode(info.language.clone()),
            status,
            is_selected,
            is_downloading: false,
            category_label: None,
        }
    }
}

/// Standalone view-model for the dynamic translation & biblical material picker modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryModalView {
    pub is_open: bool,
    pub active_filter: LanguageFilter,
    pub search_query: String,
    pub translations: Vec<TranslationItemView>,
    pub is_refreshing: bool,
    pub status_message: Option<String>,
}

impl LibraryModalView {
    /// Returns translations matching both the active language filter and search query.
    pub fn filtered_translations(&self) -> Vec<&TranslationItemView> {
        let query = self.search_query.trim().to_lowercase();

        self.translations
            .iter()
            .filter(|item| self.active_filter.matches_language(&item.language))
            .filter(|item| {
                if query.is_empty() {
                    return true;
                }
                item.code.to_lowercase().contains(&query)
                    || item.name.to_lowercase().contains(&query)
                    || item.language.0.to_lowercase().contains(&query)
                    || item.language.badge().to_lowercase().contains(&query)
                    || item.language.display_name().to_lowercase().contains(&query)
                    || item
                        .category_label
                        .as_deref()
                        .is_some_and(|c| c.to_lowercase().contains(&query))
            })
            .collect()
    }
}

/// Optional UI callbacks wired by `BibleApp` (or tests).
#[derive(Default, Clone)]
pub struct LibraryModalCallbacks {
    pub on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_select_filter: Option<Rc<dyn Fn(LanguageFilter, &mut Window, &mut App)>>,
    pub on_clear_search: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_select_translation: Option<Rc<dyn Fn(String, &mut Window, &mut App)>>,
    pub on_refresh_catalog: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

/// Renders the modal overlay for browsing & selecting translations and biblical materials.
pub fn render_library_modal(
    view: &LibraryModalView,
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    if !view.is_open {
        return div().id("library-modal-closed");
    }

    let on_backdrop_close = callbacks.on_close.clone();

    let mut backdrop = div()
        .id("library-modal-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(0.0, 0.0, 0.0, 0.42))
        .p(px(24.0));

    if let Some(cb) = on_backdrop_close {
        backdrop = backdrop.on_click(move |_event, window, cx| cb(window, cx));
    }

    backdrop.child(render_modal_card(view, theme, callbacks))
}

fn render_modal_card(
    view: &LibraryModalView,
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    let filtered: Vec<TranslationItemView> = view
        .filtered_translations()
        .into_iter()
        .cloned()
        .collect();
    let total_count = filtered.len();

    div()
        .id("library-modal-card")
        .w(px(620.0))
        .max_h(px(560.0))
        .flex()
        .flex_col()
        .rounded(px(12.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        // Prevent clicks inside the modal from bubbling to the backdrop close handler.
        .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
            cx.stop_propagation();
        })
        .child(render_modal_header(view, theme, callbacks))
        .child(render_search_and_filters(view, total_count, theme, callbacks))
        .when_some(view.status_message.clone(), |d, msg| {
            d.child(
                div()
                    .px(px(18.0))
                    .py(px(8.0))
                    .bg(theme.bg_sidebar)
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(msg),
            )
        })
        .child(render_translation_list(&filtered, theme, callbacks))
}

fn render_modal_header(
    view: &LibraryModalView,
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    let on_refresh = callbacks.on_refresh_catalog.clone();
    let on_close = callbacks.on_close.clone();

    div()
        .w_full()
        .px(px(18.0))
        .py(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child("Translations & Biblical Library"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("Switch editions or download additional Scripture materials"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child({
                    let mut btn = div()
                        .id("library-refresh-catalog-btn")
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if view.is_refreshing {
                            theme.accent
                        } else {
                            theme.text_primary
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .child(if view.is_refreshing {
                            "Refreshing…"
                        } else {
                            "Refresh Catalog"
                        });
                    if let Some(cb) = on_refresh {
                        btn = btn.on_click(move |_event, window, cx| cb(window, cx));
                    }
                    btn
                })
                .child({
                    let mut btn = div()
                        .id("library-close-btn")
                        .px(px(9.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_surface_hover))
                        .child("×");
                    if let Some(cb) = on_close {
                        btn = btn.on_click(move |_event, window, cx| cb(window, cx));
                    }
                    btn
                }),
        )
}

fn render_search_and_filters(
    view: &LibraryModalView,
    result_count: usize,
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    let has_query = !view.search_query.trim().is_empty();
    let on_clear_search = callbacks.on_clear_search.clone();
    let active_filter = view.active_filter;

    div()
        .w_full()
        .px(px(18.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .bg(theme.bg_surface)
        .border_b_1()
        .border_color(theme.border)
        .child(
            // Search query display & clear control
            div()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(theme.bg_sidebar)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .text_color(if has_query {
                            theme.text_primary
                        } else {
                            theme.text_muted
                        })
                        .child(if has_query {
                            view.search_query.clone()
                        } else {
                            "Filter by translation name, code (BSB, L12, CLV), or language…".into()
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{result_count} shown")),
                        )
                        .when(has_query, |d| {
                            let mut clear_btn = div()
                                .id("library-clear-search-btn")
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.bg_surface)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.bg_surface_hover))
                                .child("Clear");
                            if let Some(cb) = on_clear_search {
                                clear_btn =
                                    clear_btn.on_click(move |_event, window, cx| cb(window, cx));
                            }
                            d.child(clear_btn)
                        }),
                ),
        )
        .child(
            // Language filter pills
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .children(LanguageFilter::ALL.into_iter().map(|filter| {
                    let is_active = filter == active_filter;
                    let elem_id = SharedString::from(format!(
                        "library-filter-{}",
                        filter.label().to_lowercase()
                    ));
                    let on_select = callbacks.on_select_filter.clone();

                    let mut pill = div()
                        .id(elem_id)
                        .px(px(11.0))
                        .py(px(5.0))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(if is_active {
                            theme.accent
                        } else {
                            theme.border
                        })
                        .bg(if is_active {
                            theme.bg_accent_soft
                        } else {
                            theme.bg_sidebar
                        })
                        .text_xs()
                        .font_weight(if is_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if is_active {
                            theme.accent
                        } else {
                            theme.text_secondary
                        })
                        .cursor_pointer()
                        .when(!is_active, |d| {
                            d.hover(move |s| s.bg(theme.bg_surface_hover))
                        })
                        .child(filter.label());

                    if let Some(cb) = on_select {
                        pill = pill.on_click(move |_event, window, cx| cb(filter, window, cx));
                    }
                    pill
                })),
        )
}

fn render_translation_list(
    items: &[TranslationItemView],
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    let content = if items.is_empty() {
        div()
            .w_full()
            .py(px(36.0))
            .px(px(20.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child("No matching translations"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("Try another language filter or refresh the catalog."),
            )
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(
                items
                    .iter()
                    .map(|item| render_translation_row(item, theme, callbacks)),
            )
            .into_any_element()
    };

    div()
        .id("library-translation-list")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .p(px(14.0))
        .child(content)
}

fn render_translation_row(
    item: &TranslationItemView,
    theme: Theme,
    callbacks: &LibraryModalCallbacks,
) -> impl IntoElement {
    let item_id = item.id.clone();
    let elem_id = SharedString::from(format!("library-item-{}", item.id));
    let on_select = callbacks.on_select_translation.clone();

    let (status_label, status_color, status_border) = if item.is_downloading {
        ("Downloading…", theme.warning, theme.warning)
    } else {
        match item.status {
            TranslationStatus::Bundled => (item.status.label(), theme.success, theme.success),
            TranslationStatus::Cached => (item.status.label(), theme.accent, theme.accent),
            TranslationStatus::Download => (item.status.label(), theme.text_secondary, theme.border),
        }
    };

    let subtitle = match &item.category_label {
        Some(cat) => format!("{} · {}", item.language.display_name(), cat),
        None => item.language.display_name(),
    };

    let mut row = div()
        .id(elem_id)
        .w_full()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(if item.is_selected {
            theme.accent
        } else {
            theme.border
        })
        .bg(if item.is_selected {
            theme.bg_accent_soft
        } else {
            theme.bg_app
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .cursor_pointer()
        .when(!item.is_selected, |d| {
            d.hover(move |s| s.bg(theme.bg_surface_hover))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .min_w_0()
                .child(
                    // Short code badge (BSB, L12, CLV)
                    div()
                        .w(px(52.0))
                        .flex_shrink_0()
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(theme.bg_accent_soft)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child(item.code.clone()),
                )
                .child(
                    // Full name + language subtitle
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(if item.is_selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(theme.text_primary)
                                .child(item.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(subtitle),
                        ),
                ),
        )
        .child(
            // Language badge (EN / DE / LA) + status badge + active check
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.bg_sidebar)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child(item.language.badge()),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(status_border)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(status_color)
                        .child(status_label),
                )
                .when(item.is_selected, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.accent)
                            .child("✓"),
                    )
                }),
        );

    if let Some(cb) = on_select {
        row = row.on_click(move |_event, window, cx| {
            cb(item_id.clone(), window, cx);
        });
    }

    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_modal() -> LibraryModalView {
        LibraryModalView {
            is_open: true,
            active_filter: LanguageFilter::All,
            search_query: String::new(),
            translations: vec![
                TranslationItemView {
                    id: "BSB".into(),
                    code: "BSB".into(),
                    name: "Berean Standard Bible".into(),
                    language: LanguageCode::english(),
                    status: TranslationStatus::Bundled,
                    is_selected: true,
                    is_downloading: false,
                    category_label: Some("Bible".into()),
                },
                TranslationItemView {
                    id: "deu_l12".into(),
                    code: "L12".into(),
                    name: "Lutherbibel 1912".into(),
                    language: LanguageCode::german(),
                    status: TranslationStatus::Cached,
                    is_selected: false,
                    is_downloading: false,
                    category_label: Some("Bible".into()),
                },
                TranslationItemView {
                    id: "lat_clv".into(),
                    code: "CLV".into(),
                    name: "Clementine Vulgate".into(),
                    language: LanguageCode::latin(),
                    status: TranslationStatus::Download,
                    is_selected: false,
                    is_downloading: false,
                    category_label: Some("Bible".into()),
                },
                TranslationItemView {
                    id: "grc_sbl".into(),
                    code: "SBLGNT".into(),
                    name: "SBL Greek New Testament".into(),
                    language: LanguageCode("grc".into()),
                    status: TranslationStatus::Download,
                    is_selected: false,
                    is_downloading: false,
                    category_label: Some("Original Text".into()),
                },
            ],
            is_refreshing: false,
            status_message: None,
        }
    }

    #[test]
    fn language_filter_buckets_work() {
        let mut modal = sample_modal();
        assert_eq!(modal.filtered_translations().len(), 4);

        modal.active_filter = LanguageFilter::English;
        assert_eq!(modal.filtered_translations().len(), 1);
        assert_eq!(modal.filtered_translations()[0].code, "BSB");

        modal.active_filter = LanguageFilter::German;
        assert_eq!(modal.filtered_translations().len(), 1);
        assert_eq!(modal.filtered_translations()[0].code, "L12");

        modal.active_filter = LanguageFilter::Latin;
        assert_eq!(modal.filtered_translations().len(), 1);
        assert_eq!(modal.filtered_translations()[0].code, "CLV");

        modal.active_filter = LanguageFilter::More;
        assert_eq!(modal.filtered_translations().len(), 1);
        assert_eq!(modal.filtered_translations()[0].code, "SBLGNT");
    }

    #[test]
    fn search_query_filters_by_code_name_and_language() {
        let mut modal = sample_modal();

        modal.search_query = "l12".into();
        let res = modal.filtered_translations();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "deu_l12");

        modal.search_query = "vulgate".into();
        let res = modal.filtered_translations();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "lat_clv");

        modal.search_query = "deutsch".into();
        let res = modal.filtered_translations();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "deu_l12");
    }

    #[test]
    fn from_translation_info_populates_item_view() {
        let info = TranslationInfo {
            id: "BSB".into(),
            code: "BSB".into(),
            name: "Berean Standard Bible".into(),
            language: "eng".into(),
            language_name: "English".into(),
        };
        let item = TranslationItemView::from_info(&info, TranslationStatus::Bundled, true);
        assert_eq!(item.code, "BSB");
        assert_eq!(item.language.badge(), "EN");
        assert_eq!(item.status.label(), "Bundled");
        assert!(item.is_selected);
    }
}
