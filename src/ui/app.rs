//! The root view: owns the state, loads texts, and arranges the screen.

use crate::bible_api::{BibleSource, Loan, catalog};
use crate::commentary::CommentaryManager;
use crate::models::{AppTab, Book, Chapter, PassageRef, TranslationInfo};
use crate::parallel::{align, counterpart_chapters};
use crate::state::{AppState, Overlay, Side, SideText};
use crate::theme::{ThemeMode, TypographySettings};
use crate::ui::activity::Activity;
use crate::ui::animation::AnimatedValue;
use crate::ui::commentary_panel::{COMMENTARY_PANEL_OPEN_WIDTH, panel_width_animation};
use crate::ui::kit::Layout;
use crate::ui::pager::Tonight;
use crate::ui::paintings::Backdrop;
use crate::ui::places::{PlacesPart, Undo};
use crate::ui::reader::ReaderPage;
use crate::ui::prayer_library::PrayerPlace;
use crate::ui::settings::SettingsPlace;
use crate::ui::search::SearchState;
use crate::ui::sidebar::{SIDEBAR_OPEN_WIDTH, render_sidebar};
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::vespers_view::{DailyText, Turn};
use crate::vespers::TimeOfDay;
use gpui::{
    AnyElement, AsyncApp, ClickEvent, Context, Entity, FocusHandle, IntoElement, KeyDownEvent,
    KeyUpEvent, ParentElement, Render, ScrollHandle, Styled, WeakEntity, Window, div, prelude::*, px,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

const MAX_PARALLELS: usize = 2;
/// With less height than this left by the keyboard, a phone's tab bar gives way.
const ROOM_FOR_TABS: f32 = 400.0;

/// How the Read tab was left, to find it that way again after Vespers.
struct ReadDesk {
    page: ReaderPage,
    commentary_open: bool,
}

pub struct BibleApp {
    pub state: AppState,
    focus_handle: FocusHandle,
    sidebar_anim: AnimatedValue,
    commentary_anim: AnimatedValue,
    progress_anim: AnimatedValue,
    pub(super) page: ReaderPage,
    /// Set together with `AppState::resume_passage`.
    read_desk: Option<ReadDesk>,
    /// The last key pressed on the practice screen, until a key is let go.
    key_down: Option<String>,
    /// The selected verse is to be scrolled to once its chapter is there.
    pub(super) seek_verse: bool,
    /// Raised whenever another passage or set of translations is asked for, so
    /// that texts arriving late are not shown in the wrong place.
    load_turn: u64,
    /// Where to go once the translation being opened is there.
    pub(super) go_next: Option<PassageRef>,
    /// Translations whose missing books are being looked for.
    seeking_loans: HashSet<String>,
    /// Whole translations already asked for.
    downloads: HashSet<String>,
    toast_turn: u64,
    /// What the message on screen can put back, with that message.
    pub(super) undo: Option<(String, Undo)>,
    /// Tabs to return to with Android's back button, the latest last. Only
    /// Search and Places, and what is opened from them, leave a trail.
    trail: Vec<AppTab>,
    pub(super) picked_book: Option<String>,
    pub search_input: Entity<TextInput>,
    pub translation_input: Entity<TextInput>,
    pub(super) language_input: Entity<TextInput>,
    pub prayer_input: Entity<TextInput>,
    pub note_input: Entity<TextInput>,
    /// For the label of a ribbon, new or renamed.
    pub ribbon_input: Entity<TextInput>,
    /// The ribbon whose label is being changed.
    pub(super) renaming: Option<String>,
    /// Lists in Places shown in full.
    pub(super) places_open: HashSet<PlacesPart>,
    pub(super) places_scroll: ScrollHandle,
    pub(super) search_scroll: ScrollHandle,
    pub(super) search: SearchState,
    pub(super) daily: Option<DailyText>,
    pub(super) settings: SettingsPlace,
    pub(super) prayers: PrayerPlace,
    /// The translation list is choosing for the verse of the day.
    pub(super) picking_daily: bool,
    pub(super) backdrop: Option<Backdrop>,
    /// What the sheet for sharing shows.
    pub(super) sharing: Option<crate::ui::share::Sharing>,
    pub(super) share_turn: u64,
    pub(super) tonight: Tonight,
    /// The last turn of a page within Vespers.
    pub(super) turn: Turn,
    /// How many parts of the office are filled in at the top.
    pub(super) office_fill: AnimatedValue,
    pub(super) activity: Activity,
    /// Shown instead of the real one, for screenshots.
    pub time_shown: Option<TimeOfDay>,
    pub reminders: crate::ui::reminders::RemindersPage,
}

impl BibleApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ui::ornaments::init_png_ornaments(cx.svg_renderer());
        let state = AppState::new();
        let search_input =
            cx.new(|cx| TextInput::new("A passage like John 3:16, or words", false, cx));
        let translation_input = cx.new(|cx| TextInput::new("Find a translation", false, cx));
        let language_input = cx.new(|cx| TextInput::new("Find a language", false, cx));
        let prayer_input = cx.new(|cx| TextInput::new("Find a prayer", false, cx));
        let note_input = cx.new(|cx| TextInput::new("What do you notice here?", true, cx));
        let ribbon_input = cx.new(|cx| TextInput::new("Name", false, cx));
        cx.subscribe_in(&ribbon_input, window, |app, _, event, window, cx| {
            if *event == InputEvent::Submitted {
                app.ribbon_submitted(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&search_input, window, |app, _, event, window, cx| match event {
            InputEvent::Changed => app.search_changed(cx),
            InputEvent::Submitted => app.search_submitted(window, cx),
        })
        .detach();
        cx.subscribe(&translation_input, |_, _, _, cx| cx.notify()).detach();
        cx.subscribe(&language_input, |_, _, _, cx| cx.notify()).detach();
        cx.subscribe(&prayer_input, |_, _, _, cx| cx.notify()).detach();
        cx.subscribe_in(&note_input, window, |app, _, event, window, cx| {
            if *event == InputEvent::Submitted {
                app.save_note(window, cx);
            }
        })
        .detach();
        #[cfg(not(target_family = "wasm"))]
        cx.observe_global::<crate::update::Updater>(|_, cx| cx.notify()).detach();

        let mut app = Self {
            sidebar_anim: AnimatedValue::for_panel(0.0),
            commentary_anim: panel_width_animation(false),
            progress_anim: AnimatedValue::for_progress(0.0),
            state,
            focus_handle: cx.focus_handle(),
            page: ReaderPage::default(),
            read_desk: None,
            key_down: None,
            seek_verse: false,
            load_turn: 0,
            go_next: None,
            seeking_loans: HashSet::new(),
            downloads: HashSet::new(),
            toast_turn: 0,
            undo: None,
            trail: Vec::new(),
            picked_book: None,
            search_input,
            translation_input,
            language_input,
            prayer_input,
            note_input,
            ribbon_input,
            renaming: None,
            places_open: HashSet::new(),
            places_scroll: ScrollHandle::new(),
            search_scroll: ScrollHandle::new(),
            search: SearchState::default(),
            daily: None,
            settings: SettingsPlace::default(),
            prayers: PrayerPlace::default(),
            picking_daily: false,
            sharing: None,
            share_turn: 0,
            backdrop: None,
            tonight: Tonight::default(),
            turn: Turn::default(),
            office_fill: AnimatedValue::for_progress(0.0),
            activity: Activity::new(window, cx),
            time_shown: None,
            reminders: crate::ui::reminders::RemindersPage::new(cx),
        };
        app.begin(cx);
        app
    }

    /// Opens the page the reader left, or the first one.
    fn begin(&mut self, cx: &mut Context<Self>) {
        self.theme_inputs(cx);
        // So that the painting is there when Vespers opens.
        self.prepare_vespers(cx);
        match crate::prefs::Prefs::load().translation {
            Some(info) if info.id != self.state.current_translation().id => {
                self.open_translation(info.id, false, cx);
            }
            _ => {
                self.use_loans(cx);
                self.load_passage(cx);
            }
        }
    }

    /// Shows a state that has just been read anew, leaving nothing of the
    /// screen before it.
    pub(super) fn restart(&mut self, cx: &mut Context<Self>) {
        self.end_detour();
        self.go_next = None;
        self.snap_animations();
        self.page = ReaderPage::default();
        self.downloads.clear();
        self.picked_book = None;
        self.daily = None;
        self.picking_daily = false;
        self.undo = None;
        self.trail.clear();
        self.stop_renaming(cx);
        self.places_open.clear();
        self.search_input.update(cx, |input, cx| input.set_text("", cx));
        self.search = SearchState::default();
        self.begin(cx);
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn save_prefs(&self) {
        self.state.prefs().save();
    }

    /// Hands the keyboard back to the page.
    pub fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.dismiss_virtual_keyboard();
        window.focus(&self.focus_handle, cx);
    }

    /// Shows a short message that goes away by itself.
    pub fn toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.undo = None;
        self.show_toast(message.into(), Duration::from_millis(3200), cx);
    }

    /// Says what was taken away, and offers to put it back.
    pub fn toast_with_undo(&mut self, message: String, undo: Undo, cx: &mut Context<Self>) {
        self.undo = Some((message.clone(), undo));
        self.show_toast(message, Duration::from_millis(7000), cx);
    }

    fn show_toast(&mut self, message: String, time: Duration, cx: &mut Context<Self>) {
        self.state.toast_message = Some(message);
        self.toast_turn += 1;
        let turn = self.toast_turn;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |app, cx| {
                if app.toast_turn == turn {
                    app.state.toast_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------- Appearance

    fn theme_inputs(&self, cx: &mut Context<Self>) {
        let theme = self.state.theme;
        for input in [
            &self.search_input,
            &self.translation_input,
            &self.language_input,
            &self.prayer_input,
            &self.note_input,
            &self.ribbon_input,
        ] {
            input.update(cx, |input, _| input.theme = theme);
        }
    }

    pub fn change_typography(
        &mut self,
        change: impl FnOnce(&mut TypographySettings),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.state.typography);
        self.save_prefs();
        cx.notify();
    }

    pub fn set_paper(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.state.set_theme_mode(mode);
        self.theme_inputs(cx);
        self.save_prefs();
        cx.notify();
    }

    // ------------------------------------------------------------- Navigation

    pub fn select_tab(&mut self, tab: AppTab, window: &mut Window, cx: &mut Context<Self>) {
        self.count_time();
        self.close_overlay(window, cx);
        if self.state.within_vespers() {
            self.back_to_tonight(cx);
        }
        self.turn.settle();
        self.stop_renaming(cx);
        let old = std::mem::replace(&mut self.state.active_tab, tab);
        match tab {
            AppTab::Search | AppTab::Places => self.leave_trail(old),
            _ => self.trail.clear(),
        }
        if tab == AppTab::Search {
            self.resume_search(cx);
            // The tab that is already open goes to its field.
            if old == tab {
                self.search_input.update(cx, |input, cx| input.focus(window, cx));
            }
        }
        cx.notify();
    }

    /// Remembers the tab that was left for the one now open.
    fn leave_trail(&mut self, old: AppTab) {
        let now = self.state.active_tab;
        if old != now {
            self.trail.retain(|tab| *tab != old && *tab != now);
            self.trail.push(old);
        }
    }

    /// Shows the page for something that is about to be opened there.
    pub(super) fn show_reader(&mut self) {
        let old = std::mem::replace(&mut self.state.active_tab, AppTab::Read);
        match old {
            AppTab::Search | AppTab::Places => self.leave_trail(old),
            AppTab::Read => {}
            _ => self.trail.clear(),
        }
    }

    /// Search is a tab on a phone and a dialog on a wide window.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Layout::of(window).phone && !self.state.within_vespers() {
            self.select_tab(AppTab::Search, window, cx);
        } else {
            self.open_overlay(Overlay::Search, window, cx);
        }
    }

    pub fn open_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        self.count_time();
        self.state.overlay = Some(overlay);
        self.picking_daily = false;
        match overlay {
            Overlay::Passages => self.picked_book = None,
            Overlay::Search => self.enter_search(window, cx),
            Overlay::Settings(tab) => self.enter_settings(tab, cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn toggle_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.overlay == Some(overlay) {
            self.close_overlay(window, cx);
        } else {
            self.open_overlay(overlay, window, cx);
        }
    }

    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.count_time();
        if self.state.overlay.take().is_some() {
            self.renaming = None;
            // Sharing a prayer leads back to the library.
            self.state.overlay = self.sharing.take().and_then(|s| s.over);
            if self.state.overlay.is_none() {
                self.focus_page(window, cx);
            }
            cx.notify();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.state.toggle_sidebar();
        self.sidebar_anim
            .set_target(if self.state.sidebar_open { SIDEBAR_OPEN_WIDTH } else { 0.0 });
        cx.notify();
    }

    /// Puts panels straight into place, for screenshots.
    pub fn snap_animations(&mut self) {
        self.sidebar_anim
            .snap(if self.state.sidebar_open { SIDEBAR_OPEN_WIDTH } else { 0.0 });
        self.commentary_anim
            .snap(if self.state.commentary_open { COMMENTARY_PANEL_OPEN_WIDTH } else { 0.0 });
    }

    /// Opens a passage the reader asked for.
    pub fn go_to(&mut self, passage: PassageRef, cx: &mut Context<Self>) {
        self.count_time();
        let detour = self.end_detour().is_some();
        self.show_reader();
        self.open_passage(passage, cx);
        if detour && self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        self.save_prefs();
    }

    /// Lends the reader to Vespers. The Read tab keeps its place, on the page
    /// as well as in the book.
    pub(super) fn start_detour(&mut self, cx: &mut Context<Self>) {
        // What was on screen until now, before the reader is somewhere else.
        self.count_time();
        if self.state.resume_passage.is_some() {
            return;
        }
        self.keep_note(cx);
        self.state.resume_passage = Some(self.state.current.clone());
        self.state.select_verse(None, false);
        self.read_desk = Some(ReadDesk {
            page: std::mem::take(&mut self.page),
            commentary_open: self.state.commentary_open,
        });
        self.put_commentary(false);
    }

    /// Clears away what Vespers had open and returns the Read tab's passage,
    /// which the caller opens unless there is another to go to.
    pub(super) fn end_detour(&mut self) -> Option<PassageRef> {
        if self.state.within_vespers() {
            self.count_time();
        }
        self.state.daily_chapter = false;
        self.seek_verse = false;
        if self.state.office_place.take().is_some() {
            self.state.active_practice = None;
        }
        if let Some(desk) = self.read_desk.take() {
            self.page = desk.page;
            self.put_commentary(desk.commentary_open);
        }
        self.state.resume_passage.take()
    }

    /// Returns to tonight's page, and the reader to where it was before.
    pub fn back_to_tonight(&mut self, cx: &mut Context<Self>) {
        self.count_time();
        if let Some(passage) = self.end_detour() {
            if self.state.navigate_to(passage) || self.state.current_chapter_data.is_none() {
                self.load_passage(cx);
            } else if self.state.commentary_open {
                self.refresh_commentary_if_needed(cx);
            }
        }
        self.turn.back();
        cx.notify();
    }

    pub(super) fn open_passage(&mut self, passage: PassageRef, cx: &mut Context<Self>) {
        self.count_time();
        self.keep_note(cx);
        if self.state.navigate_to(passage) || self.state.current_chapter_data.is_none() {
            self.load_passage(cx);
        } else if let Some(index) = self.selected_index() {
            self.scroll_to_verse(index);
        }
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        let number = self.state.current.verse?;
        self.state.current_chapter()?.verses.iter().position(|v| v.number == number)
    }

    pub fn turn_chapter(&mut self, step: i32, cx: &mut Context<Self>) {
        if self.state.office_place.is_some() {
            return;
        }
        let Some(passage) = self.state.neighbour(step) else {
            return;
        };
        if self.state.daily_chapter {
            self.open_passage(passage, cx);
        } else {
            if step > 0 {
                self.carry_ribbon(&passage);
            }
            self.go_to(passage, cx);
        }
    }

    /// In the sidebar, the first click shows a book's chapters.
    pub fn expand_or_open_book(&mut self, book_id: &str, cx: &mut Context<Self>) {
        let chapters = self
            .state
            .books()
            .iter()
            .find(|b| b.id == book_id)
            .map_or(1, |b| b.chapter_count);
        if chapters == 1 {
            self.go_to(PassageRef::chapter(book_id, 1), cx);
            return;
        }
        let open = self.state.expanded_book_id.as_deref() == Some(book_id);
        self.state.expanded_book_id = (!open).then(|| book_id.to_string());
        cx.notify();
    }

    // ---------------------------------------------------------------- Loading

    fn active_parallels(&self) -> Vec<TranslationInfo> {
        if self.state.parallel_on {
            self.state.parallels.iter().take(MAX_PARALLELS).cloned().collect()
        } else {
            Vec::new()
        }
    }

    /// Loads the current chapter in every translation on screen: at once when
    /// the texts are on the device, otherwise as they arrive.
    pub fn load_passage(&mut self, cx: &mut Context<Self>) {
        self.load_turn += 1;
        let turn = self.load_turn;
        let source = self.state.bible_repo.source();
        let main_id = self.state.shown_translation().id.clone();
        let (book, number) = (self.state.current.book_id.clone(), self.state.current.chapter);
        let parallels = self.active_parallels();

        let main = source.load_chapter_local(&main_id, &book, number).map(Arc::new);
        let shown = self.state.current_chapter();
        if main.is_none() || shown.is_some_and(|c| c.book_id != book || c.number != number) {
            self.page.set_aside(&self.state);
        }
        self.state.chapter_error = None;
        self.state.chapter_loading = main.is_none();
        self.state.sides = parallels
            .iter()
            .map(|info| Side {
                info: info.clone(),
                text: main
                    .as_ref()
                    .and_then(|main| local_side(&source, &main_id, main, &info.id))
                    .unwrap_or(SideText::Loading),
            })
            .collect();
        let main_ready = main.is_some();
        let sides_ready = self
            .state
            .sides
            .iter()
            .all(|s| !matches!(s.text, SideText::Loading));
        self.state.current_chapter_data = main;
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            if !main_ready || !sides_ready {
                let main = load_chapter(&source, &main_id, &book, number, cx).await;
                let error = match &main {
                    Ok(_) => None,
                    Err(_) => Some(explain_failure(&source, &main_id, &book, cx).await),
                };
                let main = main.ok().map(Arc::new);
                let current = this
                    .update(cx, |app, cx| {
                        if app.load_turn != turn {
                            return false;
                        }
                        app.state.chapter_loading = false;
                        app.state.chapter_error = error;
                        app.state.current_chapter_data = main.clone();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                let Some(main) = main.filter(|_| current) else {
                    return;
                };
                for (i, info) in parallels.iter().enumerate() {
                    let text = load_side(&source, &main_id, &main, &info.id, cx).await;
                    let _ = this.update(cx, |app, cx| {
                        if app.load_turn == turn
                            && let Some(side) = app.state.sides.get_mut(i)
                        {
                            side.text = text;
                            cx.notify();
                        }
                    });
                }
            }
            prepare_ahead(&this, &source, turn, cx).await;
        })
        .detach();
    }

    pub(super) fn load_catalog(&mut self, cx: &mut Context<Self>) {
        let only_bundled = crate::bible_api::bundled::bundled_library().len();
        if self.state.catalog.len() > only_bundled || self.state.library_refreshing {
            return;
        }
        self.state.library_refreshing = true;
        self.state.library_status = None;
        let source = self.state.bible_repo.source();
        cx.spawn(async move |this, cx| {
            source.ensure_catalog().await;
            let list = cx
                .background_executor()
                .spawn(async move { source.list_catalog() })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |app, cx| {
                app.state.library_refreshing = false;
                if list.len() > only_bundled {
                    app.state.catalog = list;
                } else {
                    app.state.library_status =
                        Some("You’re offline, so only a few translations are listed.".into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ----------------------------------------------------------- Translations

    pub fn switch_translation(&mut self, id: String, cx: &mut Context<Self>) {
        self.state.overlay = None;
        let old = self.state.current_translation().clone();
        if id == old.id {
            cx.notify();
            return;
        }
        // Choosing the one alongside trades places with it.
        if let Some(side) = self.state.parallels.iter_mut().find(|p| p.id == id) {
            *side = old;
        }
        self.open_translation(id, true, cx);
    }

    pub fn swap_translations(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.state.parallels.first().map(|p| p.id.clone()) {
            let overlay = self.state.overlay;
            self.switch_translation(first, cx);
            self.state.overlay = overlay;
        }
    }

    pub(super) fn open_translation(&mut self, id: String, announce: bool, cx: &mut Context<Self>) {
        self.load_turn += 1;
        let turn = self.load_turn;
        self.state.chapter_loading = true;
        let source = self.state.bible_repo.source();
        cx.spawn(async move |this, cx| {
            source.ensure_books(&id).await;
            let wanted = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { source.prepare_translation(&wanted) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.load_turn != turn {
                    return;
                }
                match result {
                    Ok((info, books)) => {
                        let old = app.state.shown_translation().id.clone();
                        app.state.bible_repo.apply_translation(info, books);
                        app.use_loans(cx);
                        let new = app.state.shown_translation().id.clone();
                        let current = &mut app.state.current;
                        // Stay with the same psalm where the numbering differs.
                        if announce
                            && let Some(chapter) =
                                counterpart_chapters(&old, &new, &current.book_id, current.chapter)
                                    .first()
                            && *chapter != current.chapter
                        {
                            *current = PassageRef::chapter(current.book_id.clone(), *chapter);
                        }
                        if let Some(passage) = app.go_next.take() {
                            app.state.navigate_to(passage);
                        }
                    }
                    Err(_) => app.toast("That translation couldn’t be opened. Are you online?", cx),
                }
                // What is being read is always among the reader's own, also
                // when it was to be replaced and that failed.
                app.state.add_to_library(app.state.current_translation().clone());
                app.save_prefs();
                app.load_passage(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Puts a translation alongside, or takes it away again.
    pub fn toggle_side(&mut self, id: &str, cx: &mut Context<Self>) {
        let state = &mut self.state;
        let showing = state.is_parallel() && state.parallels.iter().any(|p| p.id == id);
        if showing {
            state.parallels.retain(|p| p.id != id);
        } else {
            let Some(info) = state.library.iter().find(|t| t.id == id).cloned() else {
                return;
            };
            if !state.parallel_on {
                state.parallels.clear();
            }
            state.parallels.retain(|p| p.id != id);
            // The newest choice comes first, which is the one a phone shows.
            state.parallels.insert(0, info);
            state.parallels.truncate(MAX_PARALLELS);
        }
        state.parallel_on = !state.parallels.is_empty();
        self.save_prefs();
        self.load_passage(cx);
    }

    /// Turns reading two together on or off. The first time, it takes the next
    /// of the reader's translations, or offers to add a second one.
    pub fn toggle_parallel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.parallels.is_empty() {
            let Some(partner) = self.state.next_in_library() else {
                self.offer_translations(true, window, cx);
                return;
            };
            self.state.parallels = vec![partner];
            self.state.parallel_on = true;
        } else {
            self.state.parallel_on = !self.state.parallel_on;
        }
        self.save_prefs();
        self.load_passage(cx);
    }

    // ---------------------------------------------------------- Missing books

    /// Gives the translation being read the books it takes from others, and
    /// looks for those of the favourite as well.
    pub(super) fn use_loans(&mut self, cx: &mut Context<Self>) {
        let reading = self.state.current_translation().clone();
        let favourite = self.state.favourite().clone();
        let loans = self.state.loans_for(&reading.id);
        self.state.bible_repo.apply_loans(loans);
        if !self.state.fill_missing_books {
            return;
        }
        for info in [reading, favourite] {
            if self.state.loans.contains_key(&info.id) || !self.seeking_loans.insert(info.id.clone()) {
                continue;
            }
            let source = self.state.bible_repo.source();
            cx.spawn(async move |this, cx| {
                let found = find_loans(&source, &info, cx).await;
                let _ = this.update(cx, |app, cx| {
                    app.seeking_loans.remove(&info.id);
                    // Out of reach for now, so the next opening tries again.
                    let Some(loans) = found else { return };
                    app.state.loans.insert(info.id.clone(), loans);
                    app.save_prefs();
                    if info.id == app.state.current_translation().id {
                        app.use_loans(cx);
                        if app.state.chapter_error.is_some() {
                            app.load_passage(cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn set_fill_missing_books(&mut self, on: bool, cx: &mut Context<Self>) {
        let lent = self.state.shown_translation().id != self.state.current_translation().id;
        self.state.fill_missing_books = on;
        self.use_loans(cx);
        if !on && lent {
            // The page is in a book that has just gone.
            let first = self.state.books().first().map_or("GEN".to_string(), |b| b.id.clone());
            self.state.navigate_to(PassageRef::chapter(first, 1));
        }
        if !on && lent || self.state.chapter_error.is_some() {
            self.load_passage(cx);
        }
        self.save_prefs();
        cx.notify();
    }

    // ------------------------------------------------------------- Commentary

    pub fn toggle_commentary_panel(&mut self, cx: &mut Context<Self>) {
        self.state.commentary_open = !self.state.commentary_open;
        self.commentary_anim.set_target(if self.state.commentary_open {
            COMMENTARY_PANEL_OPEN_WIDTH
        } else {
            0.0
        });
        if self.state.commentary_open {
            self.refresh_commentary_if_needed(cx);
        }
        cx.notify();
    }

    /// Opens or closes the commentary along with the page, without sliding.
    pub(super) fn put_commentary(&mut self, open: bool) {
        self.state.commentary_open = open;
        self.commentary_anim.snap(if open { COMMENTARY_PANEL_OPEN_WIDTH } else { 0.0 });
    }

    pub fn open_commentary_for_selection(&mut self, cx: &mut Context<Self>) {
        if !self.state.commentary_open {
            self.toggle_commentary_panel(cx);
        }
    }

    pub fn refresh_commentary_if_needed(&mut self, cx: &mut Context<Self>) {
        // Strictly opt-in: nothing is fetched until a source has been enabled.
        let manager = self.state.commentary_manager.lock().ok().map(|m| m.clone());
        let enabled = |id: &String| {
            manager
                .as_ref()
                .and_then(|m| m.sources().get(id))
                .is_some_and(|s| s.enabled && CommentaryManager::is_available(s))
        };
        let source_id = self.state.active_commentary_source_id.clone().filter(enabled);
        let (Some(source_id), Some(manager)) = (source_id, manager.clone()) else {
            self.state.loaded_commentary = None;
            self.state.commentary_loading = false;
            self.state.commentary_error = None;
            return;
        };
        let (book, chapter) = (self.state.current.book_id.clone(), self.state.current.chapter);
        if self.state.loaded_commentary.as_ref().is_some_and(|c| {
            c.source_id == source_id && c.book_id.eq_ignore_ascii_case(&book) && c.chapter == chapter
        }) {
            return;
        }
        if let Some(cached) = manager.cached(&source_id, &book, chapter) {
            self.state.loaded_commentary = Some(cached);
            self.state.commentary_loading = false;
            self.state.commentary_error = None;
            return;
        }

        self.state.loaded_commentary = None;
        self.state.commentary_loading = true;
        self.state.commentary_error = None;
        cx.spawn(async move |this, cx| {
            manager.ensure_cached(&source_id, &book, chapter).await;
            let (wanted, wanted_book) = (source_id.clone(), book.clone());
            let result = cx
                .background_executor()
                .spawn(async move { manager.fetch_or_offline(&wanted, &wanted_book, chapter) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.state;
                if state.current.book_id != book
                    || state.current.chapter != chapter
                    || state.active_commentary_source_id.as_ref() != Some(&source_id)
                {
                    return;
                }
                state.commentary_loading = false;
                match result {
                    Ok(commentary) => state.loaded_commentary = Some(commentary),
                    Err(err) => state.commentary_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn session_progress(&self) -> f32 {
        self.progress_anim.current()
    }

    // --------------------------------------------------------------- Keyboard

    /// Closes whatever was opened last. Returns false if nothing was.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.stop_renaming(cx) {
            self.focus_page(window, cx);
        } else if let Some(overlay) = self.state.overlay {
            let settings = matches!(overlay, Overlay::Settings(_));
            if !(settings && self.settings_back(Layout::of(window).phone, cx)) {
                self.close_overlay(window, cx);
            }
        } else if self.state.note_editor_open {
            self.keep_note(cx);
            self.focus_page(window, cx);
        } else if self.state.current.verse.is_some() && self.chapter_on_screen() {
            self.state.select_verse(None, false);
        } else if self.state.within_vespers() {
            if self.state.commentary_open {
                self.toggle_commentary_panel(cx);
            } else {
                self.back_to_tonight(cx);
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// Android's back button. Returns false when there is nothing left to go
    /// back to, which is when it leaves the app.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.count_time();
        // On a phone the commentary covers the page.
        let covered = Layout::of(window).phone
            && self.state.commentary_open
            && self.state.overlay.is_none()
            && self.chapter_on_screen();
        if covered {
            self.toggle_commentary_panel(cx);
        } else if self.dismiss(window, cx) {
        } else if self.in_side_tab() {
            self.state.active_tab = self.trail.pop().unwrap_or(AppTab::Read);
            self.resume_search(cx);
        } else if self.state.active_tab == AppTab::Read && !self.trail.is_empty() {
            self.state.active_tab = self.trail.pop().unwrap_or(AppTab::Read);
            self.resume_search(cx);
        } else if self.state.active_practice.take().is_some() {
        } else if self.state.active_tab != AppTab::Read {
            self.state.active_tab = AppTab::Read;
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let command = mods.platform || mods.control;

        if command && (key.eq_ignore_ascii_case("k") || key.eq_ignore_ascii_case("f")) {
            if self.state.overlay == Some(Overlay::Search) {
                self.close_overlay(window, cx);
            } else {
                self.open_search(window, cx);
            }
            window.prevent_default();
            return;
        }
        if command && key == "," {
            self.open_settings(window, cx);
            window.prevent_default();
            return;
        }
        if key == "escape" {
            self.dismiss(window, cx);
            return;
        }
        // The rest are plain keys, which belong to a text field if one is open.
        if command || self.state.overlay.is_some() || self.state.note_editor_open {
            return;
        }
        let typed = event.keystroke.key_char.as_ref().and_then(|s| s.chars().next());
        // Linux under X11 does not say that a key repeats.
        let held = event.is_held
            || (cfg!(target_os = "linux") && self.key_down.as_deref() == Some(key));
        self.key_down = Some(key.to_string());
        if self.practice_key(key, typed, held, cx) {
            return;
        }
        if self.state.active_tab == AppTab::Read || self.state.daily_chapter {
            match key {
                "left" => self.turn_chapter(-1, cx),
                "right" => self.turn_chapter(1, cx),
                _ => {}
            }
        } else if self.state.active_tab == AppTab::Vespers && !self.state.within_vespers() {
            self.tonight_key(event, cx);
        }
    }

    /// Whether a chapter is being read, in the Read tab or in Vespers.
    pub(super) fn chapter_on_screen(&self) -> bool {
        match self.state.active_tab {
            AppTab::Read => true,
            AppTab::Vespers => self.state.daily_chapter || self.office_is_reading(),
            AppTab::Memorize | AppTab::Search | AppTab::Places => false,
        }
    }

    /// The chapter with everything that belongs to it: actions on a verse, and
    /// on a wide screen the commentary beside it.
    pub(super) fn render_chapter(&mut self, layout: Layout, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let commentary = if layout.phone { 0.0 } else { self.commentary_anim.current() };
        let reader = self.render_reader(layout, width - commentary, cx);
        // The page has been laid out by now, but not yet drawn.
        if self.seek_verse && let Some(index) = self.selected_index() {
            self.seek_verse = false;
            self.scroll_to_verse(index);
        }
        let page = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .child(reader)
            .children(self.render_hanging_ribbon(cx))
            .children(self.render_thumb_buttons(layout, cx))
            .children(self.render_verse_card(layout, cx));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .child(page)
            .when(!layout.phone, |d| d.child(self.render_commentary(commentary, layout, cx)))
            .into_any_element()
    }
}

/// Loads a chapter, over the network if need be.
pub(super) async fn load_chapter(
    source: &Arc<BibleSource>,
    id: &str,
    book: &str,
    chapter: u16,
    cx: &mut AsyncApp,
) -> anyhow::Result<Chapter> {
    source.ensure_chapter(id, book, chapter).await;
    let (source, id, book) = (source.clone(), id.to_string(), book.to_string());
    cx.background_executor()
        .spawn(async move { source.load_chapter(&id, &book, chapter) })
        .await
}

/// Whether a translation has a book; `None` if its book list is out of reach.
async fn has_book(source: &Arc<BibleSource>, id: &str, book: &str, cx: &mut AsyncApp) -> Option<bool> {
    books_of(source, id, cx)
        .await
        .map(|books| books.iter().any(|b| b.id.eq_ignore_ascii_case(&book)))
}

async fn explain_failure(source: &Arc<BibleSource>, id: &str, book: &str, cx: &mut AsyncApp) -> String {
    if has_book(source, id, book, cx).await == Some(false) {
        "This translation doesn’t include this book. Choose another translation or passage.".into()
    } else {
        "Vesper couldn’t reach the text. Check your connection.".into()
    }
}

/// The books `info` lacks and who has them; `None` if that is out of reach.
async fn find_loans(
    source: &Arc<BibleSource>,
    info: &TranslationInfo,
    cx: &mut AsyncApp,
) -> Option<Vec<Loan>> {
    source.ensure_catalog().await;
    let list = {
        let source = source.clone();
        cx.background_executor().spawn(async move { source.list_catalog() }).await.ok()?
    };
    if list.len() <= crate::bible_api::bundled::bundled_library().len() {
        return None;
    }
    let own = books_of(source, &info.id, cx).await?;
    let mut loans: Vec<Loan> = Vec::new();
    for (part, lenders) in catalog::lenders(&list, info, &own) {
        for lender in lenders.into_iter().take(12) {
            let mut books = books_of(source, &lender.id, cx).await?;
            books.retain(|b| b.testament == part && !own.iter().any(|o| o.id == b.id));
            if books.is_empty() {
                continue;
            }
            match loans.iter_mut().find(|l| l.from.id == lender.id) {
                Some(loan) => loan.books.append(&mut books),
                None => loans.push(Loan { from: lender.clone(), books }),
            }
            break;
        }
    }
    Some(loans)
}

pub(super) async fn books_of(source: &Arc<BibleSource>, id: &str, cx: &mut AsyncApp) -> Option<Vec<Book>> {
    source.ensure_books(id).await;
    let (source, id) = (source.clone(), id.to_string());
    cx.background_executor().spawn(async move { source.load_books(&id) }).await.ok()
}

fn local_side(source: &BibleSource, main_id: &str, main: &Chapter, id: &str) -> Option<SideText> {
    let chapters: Vec<Chapter> = counterpart_chapters(main_id, id, &main.book_id, main.number)
        .into_iter()
        .map(|c| source.load_chapter_local(id, &main.book_id, c))
        .collect::<Option<_>>()?;
    Some(aligned(main_id, main, id, chapters))
}

fn aligned(main_id: &str, main: &Chapter, id: &str, chapters: Vec<Chapter>) -> SideText {
    SideText::Ready {
        rows: align(main_id, main, id, &chapters),
        chapters: chapters.into_iter().map(Arc::new).collect(),
    }
}

async fn load_side(
    source: &Arc<BibleSource>,
    main_id: &str,
    main: &Chapter,
    id: &str,
    cx: &mut AsyncApp,
) -> SideText {
    let mut chapters = Vec::new();
    for number in counterpart_chapters(main_id, id, &main.book_id, main.number) {
        if let Ok(chapter) = load_chapter(source, id, &main.book_id, number, cx).await {
            chapters.push(chapter);
        }
    }
    if chapters.is_empty() {
        return if has_book(source, id, &main.book_id, cx).await == Some(false) {
            SideText::Missing
        } else {
            SideText::Failed
        };
    }
    aligned(main_id, main, id, chapters)
}

/// Fetches the next chapter, then the whole of each translation on screen, so
/// that everything after the first page opens without waiting.
async fn prepare_ahead(
    this: &WeakEntity<BibleApp>,
    source: &Arc<BibleSource>,
    turn: u64,
    cx: &mut AsyncApp,
) {
    let next = this
        .read_with(cx, |app, _| {
            let next = app.state.neighbour(1);
            let mut ids = vec![app.state.shown_translation().id.clone()];
            ids.extend(app.active_parallels().into_iter().map(|p| p.id));
            let own = &app.state.current_translation().id;
            if !ids.contains(own) {
                ids.push(own.clone());
            }
            (ids, next)
        })
        .ok();
    let Some((ids, next)) = next else { return };
    if let Some(next) = next {
        for id in &ids {
            if !source.has_complete(id) {
                let _ = load_chapter(source, id, &next.book_id, next.chapter, cx).await;
            }
        }
    }
    // Let the reader settle first.
    cx.background_executor().timer(Duration::from_millis(1500)).await;
    for id in ids {
        let wanted = this
            .update(cx, |app, _| app.load_turn == turn && app.downloads.insert(id.clone()))
            .unwrap_or(false);
        if !wanted {
            continue;
        }
        source.ensure_complete(&id).await;
        let (source, id_) = (source.clone(), id.clone());
        let done = cx
            .background_executor()
            .spawn(async move { source.load_complete(&id_).is_ok() })
            .await;
        if !done {
            // Try again with a later passage.
            let _ = this.update(cx, |app, _| app.downloads.remove(&id));
        }
    }
}

impl Render for BibleApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = Layout::of(window);
        let theme = self.state.theme;
        let sidebar_width = if layout.phone { 0.0 } else { self.sidebar_anim.sample(window) };
        self.commentary_anim.sample(window);
        let target = self
            .state
            .active_practice
            .as_ref()
            .map_or(0.0, |p| p.session.progress_fraction());
        self.progress_anim.set_target(target);
        self.progress_anim.sample(window);

        let within_vespers = self.state.within_vespers();
        let practising = self.state.active_practice.is_some();
        let body: AnyElement = match self.state.active_tab {
            AppTab::Vespers => self.render_vespers(layout, window, cx),
            AppTab::Memorize => self.render_memorize(layout, cx),
            AppTab::Search => self.render_search_tab(layout, window, cx),
            AppTab::Places => self.render_places_tab(layout, cx),
            AppTab::Read => {
                let chapter = self.render_chapter(layout, layout.width - sidebar_width, cx);
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .when(!layout.phone, |d| d.child(render_sidebar(self, sidebar_width, layout, cx)))
                    .child(chapter)
                    .into_any_element()
            }
        };

        let show_header = !within_vespers && !(layout.phone && practising);
        let room = layout.height - f32::from(layout.insets.bottom);
        let show_tabs = layout.phone
            && !within_vespers
            && !practising
            && !self.state.note_editor_open
            && room >= ROOM_FOR_TABS;
        let commentary_page = (layout.phone
            && self.state.commentary_open
            && self.chapter_on_screen())
            .then(|| self.render_commentary(layout.width, layout, cx));
        let overlay = self.render_overlay(layout, window, cx);
        let toast = self.state.toast_message.clone();
        let undo = self.undo.as_ref().is_some_and(|(message, _)| Some(message) == toast.as_ref());
        // With the tab bar hidden, content must clear the keyboard by itself.
        let keyboard = if show_tabs || within_vespers { px(0.0) } else { layout.insets.bottom };

        div()
            .id("bible-app-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(|app, _: &KeyUpEvent, _, _| app.key_down = None))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .text_color(theme.text_primary)
            .child(self.activity.watch())
            .when(show_header, |d| d.child(self.render_header(layout, cx)))
            .when(layout.phone && practising && !within_vespers, |d| d.pt(layout.insets.top))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .pb(keyboard)
                    .child(body),
            )
            .when(show_tabs, |d| d.child(self.render_tab_bar(layout, cx)))
            .children(commentary_page)
            .children(overlay)
            .when_some(toast, |d, message| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .map(|d| {
                            if self.state.current.verse.is_some() && self.chapter_on_screen() {
                                d.top(layout.insets.top + px(62.0))
                            } else {
                                d.bottom(layout.insets.bottom + px(if layout.phone { 132.0 } else { 30.0 }))
                            }
                        })
                        .flex()
                        .justify_center()
                        .px(px(20.0))
                        .child(
                            div()
                                .id("toast")
                                .max_w_full()
                                .px(px(16.0))
                                .py(px(9.0))
                                .rounded(px(10.0))
                                .bg(theme.text_primary)
                                .text_size(layout.ui_text())
                                .text_color(theme.bg_app)
                                .shadow_lg()
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                    app.state.toast_message = None;
                                    cx.notify();
                                }))
                                .flex()
                                .items_center()
                                .gap(px(14.0))
                                .child(div().min_w_0().child(message))
                                .when(undo, |d| {
                                    d.child(
                                        div()
                                            .id("undo")
                                            .debug_selector(|| "undo".into())
                                            // Room for a finger, without a taller message.
                                            .my(px(-9.0))
                                            .mr(px(-16.0))
                                            .px(px(16.0))
                                            .h(layout.target())
                                            .flex()
                                            .flex_shrink_0()
                                            .items_center()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child("Undo")
                                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                                cx.stop_propagation();
                                                app.undo(cx);
                                            })),
                                    )
                                }),
                        ),
                )
            })
    }
}
