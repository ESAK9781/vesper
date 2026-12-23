//! The settings: one sheet with a page for each part of Vesper. A desktop
//! window lists the pages at the left; a phone shows the list first.

use crate::bible_api::catalog::{self, CatalogEntry, Language};
use crate::commentary::{CommentaryManager, config::default_theological_info};
use crate::memorize::builtin_prayers;
use crate::memorize::prayers::prayer_ids;
use crate::models::{AppTab, TranslationInfo};
use crate::platform::{self, fs};
use crate::state::{AppState, Overlay, SettingsTab};
use crate::theme::Theme;
use crate::ui::BibleApp;
use crate::ui::kit::{
    Icon, Layout, Sheet, heading, icon, icon_button, primary_button, quiet_button, section_label,
    segmented, switch,
};
use crate::ui::reader::language_name;
use crate::ui::search::SearchState;
use crate::vespers::Part;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, IntoElement, ParentElement, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, uniform_list,
};
use std::rc::Rc;

/// Language, words to look for, and how many translations there were.
type CatalogQuery = (Option<String>, String, usize);

/// Where the reader is within the settings.
#[derive(Debug, Clone)]
pub struct SettingsPlace {
    /// On a phone, the list of pages is showing rather than one of them.
    sections: bool,
    /// Translations: showing those that can be added rather than one's own.
    adding: bool,
    /// The reader wanted to read two together but has only one.
    needs_second: bool,
    choosing_language: bool,
    /// ISO code of the language to list translations in; `None` for all.
    language: Option<String>,
    /// What was last looked for among the available translations, and found.
    found: Option<(CatalogQuery, Rc<[CatalogEntry]>)>,
    /// The prayer that is open, and the language it is shown in.
    prayer: Option<&'static str>,
    prayer_language: &'static str,
    /// Something is about to be removed for good, if the reader agrees.
    confirming: bool,
}

impl Default for SettingsPlace {
    fn default() -> Self {
        Self {
            sections: false,
            adding: false,
            needs_second: false,
            choosing_language: false,
            language: Some("eng".into()),
            found: None,
            prayer: None,
            prayer_language: "eng",
            confirming: false,
        }
    }
}

/// The scrolling body of one page.
pub(super) fn settings_page(id: impl Into<SharedString>, layout: Layout) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .px(px(side(layout)))
        .pt(px(4.0))
        .pb(px(28.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
}

/// Space at the sides of a page.
fn side(layout: Layout) -> f32 {
    if layout.phone { 20.0 } else { 26.0 }
}

pub(super) fn note(text: impl Into<SharedString>, layout: Layout, theme: Theme) -> Div {
    div()
        .text_size(layout.small_text())
        .line_height(px(if layout.phone { 19.0 } else { 17.0 }))
        .text_color(theme.text_muted)
        .child(text.into())
}

/// Two lines of text, as in every list of the settings.
fn two_lines(title: SharedString, detail: SharedString, layout: Layout, theme: Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_size(px(if layout.phone { 16.0 } else { 14.0 }))
                .line_height(px(21.0))
                .text_color(theme.text_primary)
                .child(title),
        )
        .child(note(detail, layout, theme).truncate())
}

fn list_row(id: impl Into<gpui::ElementId>, layout: Layout) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(px(if layout.phone { 62.0 } else { 52.0 }))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(10.0))
}

/// A row leading to another page.
pub(super) fn link_row(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    list_row(id, layout)
        .px(px(12.0))
        .rounded(px(9.0))
        .bg(theme.bg_app)
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .active(move |s| s.bg(theme.bg_surface_hover))
        .child(two_lines(title.into(), detail.into(), layout, theme))
        .child(icon(Icon::ChevronRight, 16.0, theme.text_muted))
}

fn count_of(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// English name of a language prayers come in.
fn prayer_language_name(code: &str) -> &'static str {
    match code {
        "deu" => "German",
        "lat" => "Latin",
        _ => "English",
    }
}

/// What a page is about at the moment, for the list on a phone.
fn section_detail(tab: SettingsTab, state: &AppState) -> String {
    let codes = |ids: Vec<String>| ids.join(", ");
    match tab {
        SettingsTab::Reading => "Layout, typeface, size and paper".into(),
        SettingsTab::Translations => codes(state.library.iter().map(|t| t.code.clone()).collect()),
        SettingsTab::Commentaries => {
            let added = state.commentary_manager.lock().map_or(0, |m| {
                m.enabled_sources().into_iter().filter(|s| CommentaryManager::is_available(s)).count()
            });
            if added == 0 { "None added yet".into() } else { format!("{added} added") }
        }
        SettingsTab::Prayers => format!("{} in Vespers", state.vespers.settings.prayer_ids().len()),
        SettingsTab::Vespers => {
            let settings = &state.vespers.settings;
            format!("{} · {}", settings.preset.label(), settings.plan.label())
        }
        // Known to the page itself; see `render_sections`.
        SettingsTab::Reminders => String::new(),
        SettingsTab::Data => "Version, and starting over".into(),
    }
}

impl BibleApp {
    /// Opens the settings from the header: at the Vespers page in Vespers,
    /// otherwise at the beginning.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vespers = self.state.active_tab == AppTab::Vespers;
        let tab = if vespers { SettingsTab::Vespers } else { SettingsTab::Reading };
        self.open_overlay(Overlay::Settings(tab), window, cx);
        self.settings.sections = !vespers;
    }

    /// Readies the page `tab`, whichever way it is reached.
    pub(super) fn enter_settings(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        // The language of the translations stays as it was last chosen.
        let language = self.settings.language.take();
        self.settings = SettingsPlace { language, ..SettingsPlace::default() };
        if tab == SettingsTab::Translations {
            for input in [&self.translation_input, &self.language_input] {
                input.update(cx, |input, cx| input.set_text("", cx));
            }
            self.load_catalog(cx);
        }
        self.enter_reminders(cx);
    }

    /// Goes one step back within the settings. Returns whether there was one.
    pub fn settings_back(&mut self, phone: bool, cx: &mut Context<Self>) -> bool {
        let place = &mut self.settings;
        if place.confirming {
            place.confirming = false;
        } else if place.choosing_language {
            place.choosing_language = false;
        } else if place.prayer.is_some() {
            place.prayer = None;
        } else if self.reminders.back() {
        } else if phone && !self.settings.sections {
            self.settings.sections = true;
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn render_settings(
        &mut self,
        tab: SettingsTab,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.state.theme;
        let sections = layout.phone && self.settings.sections;
        let page = if sections {
            self.render_sections(layout, cx)
        } else {
            match tab {
                SettingsTab::Reading => self.reading_page(layout, cx),
                SettingsTab::Translations => self.translations_page(layout, cx),
                SettingsTab::Commentaries => self.commentaries_page(layout, cx),
                SettingsTab::Prayers => self.prayers_page(layout, cx),
                SettingsTab::Vespers => self.vespers_page(layout, cx),
                SettingsTab::Reminders => self.reminders_page(layout, cx),
                SettingsTab::Data => self.data_page(layout, cx),
            }
        };
        let back = (layout.phone && !sections).then(|| {
            icon_button("settings-back", Icon::ChevronLeft, "Back", false, layout, theme)
                .ml(px(-10.0))
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.settings_back(true, cx);
                }))
                .into_any_element()
        });
        Sheet {
            id: "settings",
            title: if layout.phone && !sections { tab.label() } else { "Settings" }.into(),
            width: (layout.width - 48.0).min(820.0),
            tall: true,
            leading: back,
        }
        .render(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .when(!layout.phone, |d| d.child(self.render_settings_tabs(tab, layout, cx)))
                .child(page),
            layout,
            theme,
            cx,
        )
    }

    /// The pages there are on this device.
    fn settings_tabs(&self) -> impl Iterator<Item = SettingsTab> + use<> {
        let reminders = self.reminders.offered();
        SettingsTab::ALL.into_iter().filter(move |tab| *tab != SettingsTab::Reminders || reminders)
    }

    fn render_settings_tabs(&self, open: SettingsTab, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        div()
            .w(px(176.0))
            .h_full()
            .flex_shrink_0()
            .pl(px(12.0))
            .pr(px(10.0))
            .pt(px(4.0))
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(self.settings_tabs().map(|tab| {
                let active = tab == open;
                div()
                    .id(tab.label())
                    .h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .text_size(layout.ui_text())
                    .cursor_pointer()
                    .map(|d| {
                        if active {
                            d.bg(theme.rubric_soft)
                                .text_color(theme.rubric)
                                .font_weight(FontWeight::SEMIBOLD)
                        } else {
                            d.text_color(theme.text_secondary).hover(move |s| s.bg(theme.bg_surface_hover))
                        }
                    })
                    .child(tab.label())
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_overlay(Overlay::Settings(tab), window, cx);
                        // Whatever field had the keyboard is gone.
                        app.focus_page(window, cx);
                    }))
            }))
    }

    /// The list of pages, on a phone.
    fn render_sections(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        settings_page("settings-sections", layout)
            .gap(px(8.0))
            .children(self.settings_tabs().map(|tab| {
                let detail = match tab {
                    SettingsTab::Reminders => self.reminders.summary(),
                    _ => section_detail(tab, &self.state),
                };
                link_row(tab.label(), tab.label(), detail, layout, theme)
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_overlay(Overlay::Settings(tab), window, cx);
                    }))
            }))
            .into_any_element()
    }

    // ----------------------------------------------------------------- Reading

    fn reading_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        settings_page("settings-reading", layout)
            .child(self.type_and_paper(layout, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(section_label("Two translations together", layout, theme))
                    .child(self.parallel_mode_choice(layout, cx)),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------ Translations

    /// Opens the list of translations to add. `second` says why, when the
    /// reader asked for two together and there is only one.
    pub(super) fn offer_translations(&mut self, second: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(Overlay::Settings(SettingsTab::Translations), window, cx);
        self.settings.adding = true;
        self.settings.needs_second = second;
    }

    /// Lists the translations to add in one language, or in all with `None`.
    pub fn show_available(&mut self, language: Option<&str>, query: &str, cx: &mut Context<Self>) {
        self.settings.adding = true;
        self.settings.language = language.map(String::from);
        self.translation_input.update(cx, |input, cx| input.set_text(query, cx));
        cx.notify();
    }

    pub fn choose_language(&mut self, cx: &mut Context<Self>) {
        self.settings.choosing_language = true;
        self.language_input.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    pub fn add_translation(&mut self, info: TranslationInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.state.add_to_library(info.clone());
        self.save_prefs();
        if self.settings.needs_second {
            self.close_overlay(window, cx);
            self.toggle_side(&info.id, cx);
        }
        cx.notify();
    }

    /// Sets the translation for the verse of the day and for search; `None`
    /// follows the one being read.
    pub fn set_favourite(&mut self, info: Option<TranslationInfo>, cx: &mut Context<Self>) {
        self.change_vespers(|v| v.settings.verse_translation = info, cx);
        self.use_loans(cx);
    }

    pub fn remove_translation(&mut self, id: &str, cx: &mut Context<Self>) {
        let next = self.state.remove_from_library(id);
        self.state.vespers.save();
        self.save_prefs();
        match next {
            Some(next) => self.open_translation(next.id, true, cx),
            None => self.load_passage(cx),
        }
    }

    fn translations_page(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        if self.settings.choosing_language {
            return self.languages_page(layout, cx);
        }
        let adding = self.settings.adding;
        let views = [(false, "Yours".into()), (true, "Available".into())];
        let tabs = segmented("library-view", &views, adding, layout, theme, cx, |app, adding, cx| {
            app.settings.adding = adding;
            cx.notify();
        });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().flex_shrink_0().px(px(side(layout))).pt(px(4.0)).child(tabs))
            .child(if adding { self.available(layout, cx) } else { self.library(layout, cx) })
            .into_any_element()
    }

    /// The reader's own translations.
    fn library(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let state = &self.state;
        let removable = state.library.len() > 1;
        let favourite = state.vespers.settings.verse_translation.as_ref().map(|t| t.id.as_str());
        let rows = state.library.iter().enumerate().map(|(i, info)| {
            let (id, starred, own) = (info.id.clone(), favourite == Some(info.id.as_str()), info.clone());
            let mut detail = format!("{} · {}", language_name(info), info.code);
            if info.id == state.current_translation().id {
                detail.push_str(" · Reading now");
            } else if state.is_parallel() && state.parallels.iter().any(|p| p.id == info.id) {
                detail.push_str(" · Alongside");
            }
            list_row(("library", i), layout)
                .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                .child(two_lines(info.name.clone().into(), detail.into(), layout, theme))
                .when(removable, |d| {
                    d.child(
                        icon_button(
                            ("favourite", i),
                            if starred { Icon::StarFilled } else { Icon::Star },
                            if starred { "Your favourite" } else { "Make this your favourite" },
                            starred,
                            layout,
                            theme,
                        )
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.set_favourite((!starred).then(|| own.clone()), cx);
                        })),
                    )
                    .child(
                        icon_button(("remove-translation", i), Icon::Close, "Remove", false, layout, theme)
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.remove_translation(&id, cx);
                            })),
                    )
                })
        });
        let rows: Vec<_> = rows.collect();
        settings_page("library", layout)
            .gap(px(14.0))
            .child(div().flex().flex_col().children(rows))
            .child(note(
                if removable {
                    "Your favourite, marked with a star, is used for the verse of the day and for search. \
                     Without one, that is the translation you are reading."
                } else {
                    "These are the ones to choose from for reading, side by side and in Vespers."
                },
                layout,
                theme,
            ))
            .child(self.missing_books_switch(layout, cx))
            .child(div().flex().child(
                quiet_button("add-translations", "Add translations", layout, theme).on_click(cx.listener(
                    |app, _: &ClickEvent, _, cx| {
                        app.settings.adding = true;
                        cx.notify();
                    },
                )),
            ))
            .into_any_element()
    }

    fn missing_books_switch(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let on = self.state.fill_missing_books;
        let favourite = self.state.favourite();
        let detail = match self.state.loans.get(&favourite.id).filter(|_| on) {
            None => "Books your translation leaves out, such as Tobit or Maccabees, come from the best known one in \
                     its language that has them, for reading and searching. When off, they aren’t listed."
                .to_string(),
            Some(loans) if loans.is_empty() => {
                format!("No other translation in its language has more books than the {}.", favourite.name)
            }
            Some(loans) => {
                let from: Vec<_> = loans.iter().map(|l| l.from.name.as_str()).collect();
                let count = loans.iter().map(|l| l.books.len()).sum();
                format!(
                    "The {} takes {} from the {}.",
                    favourite.name,
                    count_of(count, "book", "books"),
                    from.join(" and the ")
                )
            }
        };
        div()
            .id("missing-books")
            .flex()
            .items_center()
            .gap(px(14.0))
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(layout.ui_text())
                            .text_color(theme.text_primary)
                            .child("Fill in missing books"),
                    )
                    .child(note(detail, layout, theme)),
            )
            .child(switch(on, theme))
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.set_fill_missing_books(!on, cx)))
    }

    /// Looks only once, since the list is drawn again with every movement.
    fn find_translations(&mut self, query: &str) -> Rc<[CatalogEntry]> {
        let (place, all) = (&mut self.settings, &self.state.catalog);
        let wanted = (place.language.clone(), query.to_string(), all.len());
        if let Some((query, found)) = &place.found
            && *query == wanted
        {
            return found.clone();
        }
        let found: Rc<[CatalogEntry]> =
            catalog::find(all, wanted.0.as_deref(), query).into_iter().cloned().collect();
        place.found = Some((wanted, found.clone()));
        found
    }

    /// Everything that can be added, in one language or all.
    fn available(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let language = self.settings.language.clone();
        let query = self.translation_input.read(cx).text().trim().to_string();
        let found = self.find_translations(&query);
        let language_label = match &language {
            None => "All languages".to_string(),
            Some(code) => {
                let entry = self.state.catalog.iter().find(|e| e.info.language == *code);
                entry.map_or_else(|| code.clone(), |e| e.language.clone())
            }
        };

        let status = if self.state.library_refreshing {
            "Getting the full list…".to_string()
        } else if let Some(problem) = &self.state.library_status {
            problem.clone()
        } else {
            format!("{}, best known first", count_of(found.len(), "translation", "translations"))
        };
        let top = div()
            .flex_shrink_0()
            .px(px(side(layout)))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(self.settings.needs_second, |d| {
                d.child(
                    div()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(9.0))
                        .bg(theme.rubric_soft)
                        .text_size(layout.ui_text())
                        .text_color(theme.text_primary)
                        .child("To read two translations together, add a second one. It opens alongside."),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(self.input_box(&self.translation_input, layout)))
                    .child(
                        quiet_button("translation-language", language_label.clone(), layout, theme)
                            .h(px(if layout.phone { 46.0 } else { 38.0 }))
                            .max_w(px(if layout.phone { 150.0 } else { 220.0 }))
                            .gap(px(6.0))
                            .child(icon(Icon::ChevronDown, 14.0, theme.text_muted))
                            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                                app.focus_page(window, cx);
                                app.choose_language(cx);
                            })),
                    ),
            )
            .child(note(status, layout, theme));

        let list = div().flex_1().min_h_0().flex().flex_col();
        let list = if found.is_empty() {
            list.px(px(side(layout)))
                .pt(px(10.0))
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(layout.ui_text())
                        .text_color(theme.text_secondary)
                        .child(format!("Nothing matches “{query}” in {language_label}.")),
                )
                .when(language.is_some(), |d| {
                    d.child(quiet_button("every-language", "Look in all languages", layout, theme).on_click(
                        cx.listener(|app, _: &ClickEvent, _, cx| {
                            app.settings.language = None;
                            cx.notify();
                        }),
                    ))
                })
        } else {
            let everywhere = language.is_none();
            list.child(
                uniform_list(
                    "available-translations",
                    found.len(),
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| {
                                let entry = &found[i];
                                let added = app.state.in_library(&entry.info.id);
                                let mut detail = Vec::new();
                                if everywhere {
                                    detail.push(entry.language.clone());
                                }
                                detail.push(entry.info.code.clone());
                                detail.extend(entry.extent.note().map(String::from));
                                if added {
                                    detail.push("Added".into());
                                }
                                available_row(i, &entry.info, detail.join(" · "), added, layout, theme, cx)
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(top)
            .child(list)
            .into_any_element()
    }

    fn languages_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let query = self.language_input.read(cx).text().trim().to_string();
        let found = catalog::languages(&self.state.catalog, &query);
        let chosen = self.settings.language.clone();
        // The first row stands for all of them.
        let offset = usize::from(query.is_empty());
        let total = self.state.catalog.len();
        let rows = uniform_list(
            "languages",
            found.len() + offset,
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let language = i.checked_sub(offset).map(|i| &found[i]);
                        let active = chosen.as_deref() == language.map(|l| l.code.as_str());
                        language_row(i, language, total, active, layout, theme, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(4.0))
            .when(!layout.phone, |d| d.child(self.back_row("Translations", layout, cx)))
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(side(layout)))
                    .child(self.input_box(&self.language_input, layout)),
            )
            .child(rows)
            .into_any_element()
    }

    /// On a desktop, the way back within a page. A phone has it in the title.
    pub(super) fn back_row(&self, to: &'static str, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        div().flex_shrink_0().px(px(side(layout) - 8.0)).flex().child(
            div()
                .id("settings-page-back")
                .h(px(30.0))
                .pl(px(4.0))
                .pr(px(10.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(layout.ui_text())
                .text_color(theme.text_secondary)
                .cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover))
                .child(icon(Icon::ChevronLeft, 15.0, theme.text_secondary))
                .child(to)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.settings_back(false, cx);
                })),
        )
    }

    // ------------------------------------------------------------ Commentaries

    /// Adds a commentary to those offered beside the text, or removes it.
    pub fn set_commentary(&mut self, id: &str, added: bool, cx: &mut Context<Self>) {
        let state = &mut self.state;
        let first = {
            let Ok(mut manager) = state.commentary_manager.lock() else {
                return;
            };
            if let Err(err) = manager.set_enabled(id, added) {
                log::warn!("could not save the commentaries: {err:#}");
            }
            let first = manager
                .enabled_sources()
                .into_iter()
                .find(|s| CommentaryManager::is_available(s))
                .map(|s| s.id.clone());
            first
        };
        let reading = state.active_commentary_source_id.as_deref() == Some(id);
        if added {
            state.active_commentary_source_id = Some(id.to_string());
        } else if reading {
            state.active_commentary_source_id = first;
        }
        if added || reading {
            state.loaded_commentary = None;
            state.commentary_error = None;
            if state.commentary_open {
                self.refresh_commentary_if_needed(cx);
            }
        }
        cx.notify();
    }

    fn commentaries_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let sources: Vec<_> = self
            .state
            .commentary_manager
            .lock()
            .map(|m| m.sources().all().iter().filter(|s| CommentaryManager::is_available(s)).cloned().collect())
            .unwrap_or_default();
        settings_page("settings-commentaries", layout)
            .gap(px(12.0))
            .child(note(
                "Every commentator writes from a tradition. The ones you add can be opened beside the text.",
                layout,
                theme,
            ))
            .child(div().flex().flex_col().children(sources.into_iter().enumerate().map(|(i, source)| {
                let known = default_theological_info(&source.id);
                let or = |text: String, known: &str| if text.is_empty() { known.to_string() } else { text };
                let (id, added) = (source.id.clone(), source.enabled);
                let button = quiet_button(
                    ("commentary", i),
                    if added { "Remove" } else { "Add" },
                    layout,
                    theme,
                )
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.set_commentary(&id, !added, cx)));
                div()
                    .py(px(13.0))
                    .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(heading(source.name, if layout.phone { 18.0 } else { 16.0 }, theme))
                                    .child(
                                        note(or(source.tradition, known.0), layout, theme)
                                            .text_color(if added { theme.rubric } else { theme.text_muted }),
                                    ),
                            )
                            .child(button),
                    )
                    .child(
                        div()
                            .text_size(layout.ui_text())
                            .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                            .text_color(theme.text_secondary)
                            .child(or(source.theological_summary, known.1)),
                    )
            })))
            .children(CommentaryManager::missing_note().map(|text| note(text, layout, theme)))
            .into_any_element()
    }

    // ----------------------------------------------------------------- Prayers

    /// Opens a prayer to read it and choose what it is used for.
    pub fn open_prayer(&mut self, id: &'static str, language: &'static str, cx: &mut Context<Self>) {
        self.settings.prayer = Some(id);
        self.settings.prayer_language = language;
        self.settings.confirming = false;
        cx.notify();
    }

    /// Adds a prayer to the deck or removes it, asking first if that would
    /// lose what the reader has learned.
    fn toggle_memorized(&mut self, id: &str, language: &str, cx: &mut Context<Self>) {
        match self.state.memorized_prayer(id, language) {
            None => self.state.memorize_prayer(id, language),
            Some(item) if item.review.last_reviewed_at.is_some() && !self.settings.confirming => {
                self.settings.confirming = true;
            }
            Some(item) => {
                let key = item.key.storage_id();
                self.state.remove_memorize_item_by_storage_id(&key);
                self.settings.confirming = false;
            }
        }
        cx.notify();
    }

    fn prayers_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        if let Some(id) = self.settings.prayer {
            return self.prayer_page(id, layout, cx);
        }
        let theme = self.state.theme;
        let rows = prayer_ids().into_iter().filter_map(|id| {
            let versions = || builtin_prayers().iter().filter(move |p| p.id == id);
            let shown = versions().next()?;
            let names = |used: &dyn Fn(&str) -> bool| {
                let names: Vec<_> =
                    versions().filter(|p| used(p.language)).map(|p| prayer_language_name(p.language)).collect();
                names.join(", ")
            };
            let said = names(&|l| self.state.vespers.settings.has_prayer(id, l));
            let learned = names(&|l| self.state.memorized_prayer(id, l).is_some());
            let detail = match (said.is_empty(), learned.is_empty()) {
                (true, true) => "Not in use".to_string(),
                (false, true) => format!("Vespers: {said}"),
                (true, false) => format!("Memorize: {learned}"),
                (false, false) => format!("Vespers: {said} · Memorize: {learned}"),
            };
            Some(
                link_row(id, shown.title, detail, layout, theme)
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.open_prayer(id, shown.language, cx);
                    })),
            )
        });
        let rows: Vec<_> = rows.collect();
        settings_page("settings-prayers", layout)
            .gap(px(14.0))
            .child(note(
                "Open a prayer to read it, say it in Vespers or learn it by heart, in any of its languages.",
                layout,
                theme,
            ))
            .child(div().flex().flex_col().gap(px(6.0)).children(rows))
            .into_any_element()
    }

    fn prayer_page(&self, id: &'static str, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let versions: Vec<_> = builtin_prayers().iter().filter(|p| p.id == id).collect();
        let Some(prayer) = versions
            .iter()
            .find(|p| p.language == self.settings.prayer_language)
            .or(versions.first())
        else {
            return div().into_any_element();
        };
        let language = prayer.language;
        let languages: Vec<_> = versions
            .iter()
            .map(|p| (p.language, SharedString::from(prayer_language_name(p.language))))
            .collect();

        let use_row = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .min_h(px(if layout.phone { 50.0 } else { 40.0 }))
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .text_size(layout.ui_text())
                        .text_color(theme.text_primary)
                        .child(format!("{label} in {}", prayer_language_name(language))),
                )
                .child(switch(on, theme))
        };
        let settings = &self.state.vespers.settings;
        let said = settings.has_prayer(id, language);
        let silent = said && !settings.has(Part::Prayer) && !settings.has(Part::OpeningPrayer);
        let learned = self.state.memorized_prayer(id, language).is_some();
        let uses = div()
            .flex()
            .flex_col()
            .child(use_row("say-in-vespers", "Say in Vespers", said).on_click(cx.listener(
                move |app, _: &ClickEvent, _, cx| {
                    app.change_vespers(|v| v.settings.toggle_prayer(id, language), cx);
                },
            )))
            .when(silent, |d| {
                d.child(note("Prayers are turned off in the Vespers settings.", layout, theme).pb(px(8.0)))
            })
            .child(
                use_row("memorize-prayer", "Memorize", learned)
                    .border_t_1()
                    .border_color(theme.border)
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.toggle_memorized(id, language, cx);
                    })),
            )
            .when(learned && self.settings.confirming, |d| {
                d.child(
                    self.confirmation(
                        "Stop memorizing this prayer?",
                        "What you have learned of it so far is forgotten.",
                        "Stop",
                        layout,
                        cx,
                        move |app, _, cx| app.toggle_memorized(id, language, cx),
                    ),
                )
            });

        let typography = self.state.typography;
        let size = typography.font_size_px;
        settings_page(format!("prayer-{id}-{language}"), layout)
            .gap(px(16.0))
            .when(!layout.phone, |d| {
                d.child(self.back_row("All prayers", layout, cx).px(px(0.0)).ml(px(-8.0)))
            })
            .when(languages.len() > 1, |d| {
                d.child(segmented(
                    "prayer-language",
                    &languages,
                    language,
                    layout,
                    theme,
                    cx,
                    move |app, language, cx| app.open_prayer(id, language, cx),
                ))
            })
            .child(uses)
            .child(
                div()
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .max_w(px(size * 30.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(heading(prayer.title, 25.0, theme).text_color(theme.rubric))
                    .child(note(prayer.subtitle, layout, theme))
                    .child(
                        div()
                            .pt(px(8.0))
                            .flex()
                            .flex_col()
                            .gap(px(size * 0.6))
                            .font_family(typography.font.family_name())
                            .text_size(px(size))
                            .line_height(px(typography.line_height_px()))
                            .text_color(theme.text_primary)
                            .children(prayer.text.split('\n').filter(|l| !l.is_empty())),
                    ),
            )
            .into_any_element()
    }

    /// Asks before something is lost, in the place where it was asked for.
    fn confirmation(
        &self,
        question: &'static str,
        detail: &'static str,
        agree: &'static str,
        layout: Layout,
        cx: &mut Context<Self>,
        on_agree: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let theme = self.state.theme;
        div()
            .p(px(16.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.rubric.opacity(0.5))
            .bg(theme.rubric_soft)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(heading(question, 18.0, theme))
            .child(
                div()
                    .text_size(layout.ui_text())
                    .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                    .text_color(theme.text_secondary)
                    .child(detail),
            )
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        primary_button("confirm", agree, layout, theme)
                            .h(px(if layout.phone { 44.0 } else { 34.0 }))
                            .text_size(layout.ui_text() + px(1.0))
                            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                on_agree(app, window, cx);
                            })),
                    )
                    .child(quiet_button("cancel", "Cancel", layout, theme).on_click(cx.listener(
                        |app, _: &ClickEvent, _, cx| {
                            app.settings.confirming = false;
                            cx.notify();
                        },
                    ))),
            )
    }

    // -------------------------------------------------------------------- Data

    fn data_page(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let text = |text: SharedString| {
            div()
                .text_size(layout.ui_text())
                .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let group = |label: &'static str| {
            div().flex().flex_col().gap(px(8.0)).child(section_label(label, layout, theme))
        };
        let (version, updates) = version_note(cx);
        settings_page("settings-data", layout)
            .child(
                group("This app")
                    .child(heading(version, 20.0, theme))
                    .child(text(updates.into()))
                    .children(self.render_update_notice(layout, cx).map(|b| div().flex().child(b))),
            )
            .child(
                group("What you have made here")
                    .child(text(
                        "Your notes, highlights, bookmarks, memory deck and settings are kept only on this device, \
                         together with the texts it has downloaded."
                            .into(),
                    ))
                    .child(if self.settings.confirming {
                        self.confirmation(
                            "Erase everything?",
                            "Your notes, highlights, bookmarks, memory deck, progress in Vespers, settings and \
                             downloaded texts are removed from this device. This cannot be undone.",
                            "Erase everything",
                            layout,
                            cx,
                            |app, window, cx| app.erase_everything(window, cx),
                        )
                    } else {
                        div().flex().child(
                            quiet_button("erase", "Erase everything and start over", layout, theme)
                                .text_color(theme.danger)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.ask_to_erase(cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    pub fn ask_to_erase(&mut self, cx: &mut Context<Self>) {
        self.settings.confirming = true;
        cx.notify();
    }

    /// Removes all that Vesper has stored and begins again as on the first day.
    pub fn erase_everything(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Texts still being downloaded must not be saved afterwards.
        self.state.bible_repo.source().retire();
        if let Ok(manager) = self.state.commentary_manager.lock() {
            manager.cache().retire();
        }
        let erased = fs::erase_dir(&platform::own_dir());
        #[cfg(target_family = "wasm")]
        cx.spawn(async |_, _| crate::web::start_over().await).detach();

        // Whatever could not be removed is still there, so it is read again.
        self.state = AppState::new();
        self.start_reminders_over(cx);
        self.settings = SettingsPlace::default();
        let turn = self.search.turn + 1;
        self.search = SearchState::default();
        self.search.turn = turn;
        for input in [&self.search_input, &self.translation_input, &self.language_input, &self.note_input] {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
        self.restart(cx);
        self.focus_page(window, cx);
        if let Err(err) = erased {
            log::error!("could not erase everything: {err}");
            self.toast("Some files could not be removed. Close other copies of Vesper and try again.", cx);
        }
    }
}

fn available_row(
    index: usize,
    info: &TranslationInfo,
    detail: String,
    added: bool,
    layout: Layout,
    theme: Theme,
    cx: &mut Context<BibleApp>,
) -> Stateful<Div> {
    let chosen = info.clone();
    list_row(("available", index), layout)
        .pl(px(side(layout)))
        .pr(px(side(layout) - 6.0))
        .child(two_lines(info.name.clone().into(), detail.into(), layout, theme))
        .child(
            div()
                .size(layout.target())
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(if added {
                    icon(Icon::Check, 18.0, theme.rubric)
                } else {
                    icon(Icon::Plus, 18.0, theme.text_secondary)
                }),
        )
        .when(!added, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover))
                .active(move |s| s.bg(theme.bg_surface_hover))
                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                    app.add_translation(chosen.clone(), window, cx);
                }))
        })
}

/// `None` stands for all languages, with `total` translations.
fn language_row(
    index: usize,
    language: Option<&Language>,
    total: usize,
    active: bool,
    layout: Layout,
    theme: Theme,
    cx: &mut Context<BibleApp>,
) -> Stateful<Div> {
    let (name, own, count) = match language {
        Some(l) => (l.name.clone(), (l.own_name != l.name).then(|| l.own_name.clone()), l.translations),
        None => ("All languages".into(), None, total),
    };
    let count = count_of(count, "translation", "translations");
    let detail = own.map_or(count.clone(), |own| format!("{own} · {count}"));
    let code = language.map(|l| l.code.clone());
    list_row(("language", index), layout)
        .px(px(side(layout)))
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .active(move |s| s.bg(theme.bg_surface_hover))
        .child(two_lines(name.into(), detail.into(), layout, theme))
        .when(active, |d| d.child(icon(Icon::Check, 18.0, theme.rubric)))
        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
            app.settings.language = code.clone();
            app.settings.choosing_language = false;
            app.focus_page(window, cx);
            cx.notify();
        }))
}

/// The version, and how updates stand.
fn version_note(cx: &App) -> (&'static str, String) {
    let version = concat!("Vesper ", env!("CARGO_PKG_VERSION"));
    #[cfg(target_family = "wasm")]
    let updates = {
        let _ = cx;
        "The newest version opens by itself when you are online.".to_string()
    };
    #[cfg(not(target_family = "wasm"))]
    let updates = {
        use crate::update::{MOVE_HINT, UpdateState, state};
        match state(cx) {
            UpdateState::Idle => "Updates arrive by themselves.".into(),
            UpdateState::Checking => "Looking for an update…".into(),
            UpdateState::Downloading => "Downloading an update…".into(),
            UpdateState::Ready { version } => format!("Version {version} opens the next time you start Vesper."),
            UpdateState::NeedsMove => MOVE_HINT.into(),
            UpdateState::Failed(why) => why,
        }
    };
    (version, updates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        Entity, Modifiers, ScrollDelta, ScrollEvent, ScrollHandle, ScrollSource, TestAppContext,
        TouchPhase, VisualTestContext, point, size,
    };

    /// The app with something scrollable behind it, which moves whenever the
    /// app lets a scroll through.
    struct Beneath {
        app: Entity<BibleApp>,
        scroll: ScrollHandle,
    }

    impl Render for Beneath {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .child(
                    div()
                        .id("beneath")
                        .absolute()
                        .inset_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(div().h(px(100_000.0))),
                )
                .child(div().absolute().inset_0().child(self.app.clone()))
        }
    }

    /// With a sheet open, neither its own list at an end nor the shade around
    /// it may pass a wheel or a finger on to the page.
    #[gpui::test]
    fn nothing_scrolls_the_page_beneath_a_sheet(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|window, cx| Beneath {
            app: cx.new(|cx| BibleApp::new(window, cx)),
            scroll: ScrollHandle::new(),
        });
        let (app, beneath) = view.read_with(cx, |v, _| (v.app.clone(), v.scroll.clone()));
        let overlays: Vec<_> = [
            Overlay::Passages,
            Overlay::Translations,
            Overlay::Appearance,
            Overlay::Search,
            Overlay::Saved,
        ]
        .into_iter()
        .chain(SettingsTab::ALL.map(Overlay::Settings))
        .collect();

        for (width, height) in [(1000.0, 700.0), (390.0, 700.0)] {
            cx.simulate_resize(size(px(width), px(height)));
            let scroll = |cx: &mut VisualTestContext, x: f32, y: f32, by: f32, source| {
                cx.simulate_event(ScrollEvent {
                    position: point(px(width * x), px(height * y)),
                    delta: ScrollDelta::Pixels(point(px(0.0), px(by))),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                    source,
                });
            };
            for source in [ScrollSource::Pointer, ScrollSource::Touch] {
                let before = beneath.offset();
                scroll(cx, 0.5, 0.5, -60.0, source);
                assert_ne!(beneath.offset(), before, "with no sheet it scrolls");
            }
            let start = beneath.offset();

            for overlay in &overlays {
                app.update_in(cx, |app, window, cx| app.open_overlay(*overlay, window, cx));
                cx.run_until_parked();
                for source in [ScrollSource::Pointer, ScrollSource::Touch] {
                    for (x, y) in [(0.02, 0.02), (0.5, 0.5), (0.5, 0.95), (0.98, 0.98)] {
                        for by in [-5000.0, -60.0, 9000.0, 60.0] {
                            scroll(cx, x, y, by, source);
                            assert_eq!(beneath.offset(), start, "{overlay:?} at {width}");
                        }
                    }
                }
            }
            app.update_in(cx, |app, window, cx| app.close_overlay(window, cx));
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn erasing_begins_anew(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        app.update_in(cx, |app, window, cx| {
            let latin = crate::bible_api::bundled::bundled_translation("lat_clv").unwrap().info.clone();
            app.add_translation(latin.clone(), window, cx);
            app.set_favourite(Some(latin), cx);
            app.state.memorize_prayer("glory-be", "eng");
            app.set_paper(crate::theme::ThemeMode::Light, cx);
            app.open_overlay(Overlay::Settings(SettingsTab::Data), window, cx);
            app.erase_everything(window, cx);
            assert_eq!(app.state.theme_mode, crate::theme::ThemeMode::Dark);
            assert!(app.state.memorize_data.deck.is_empty());
            assert_eq!(app.state.overlay, None);
            assert_eq!(app.state.library.len(), 1);
            assert_eq!(app.state.vespers.settings.verse_translation, None);
        });
        cx.run_until_parked();
        assert!(!platform::own_dir().join("prefs.json").exists(), "nothing old is written back");
    }
}
