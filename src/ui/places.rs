//! What the reader wants to find again: ribbons that move along with the
//! reading, favourites, highlights, notes and the latest passages.

use crate::memorize::MemoryItem;
use crate::models::{AppTab, PassageRef};
use crate::state::{AppState, Overlay};
use crate::study::{Favourite, Ribbon, VerseNote};
use crate::theme::{HighlightColor, Theme};
use crate::ui::BibleApp;
use crate::ui::kit::{
    Icon, Layout, Sheet, contained, icon, icon_button, primary_button, quiet_button, section_label,
};
use crate::ui::search::in_reading;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, svg,
};

/// Rows of a list shown before "Show all".
const FEW: usize = 6;
/// Letters kept of a favourite's text.
const EXCERPT: usize = 180;

/// The narrowest window whose header has room for the chapter's star and share
/// buttons.
const HEADER_ACTIONS_WIDTH: f32 = 1100.0;

/// A ribbon hanging out of the book, and the outline of one that is not there.
const HANGING: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 40"><path fill="#000" d="M0 0H12V40L6 33.5L0 40Z"/></svg>"##;
const ABSENT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 24"><path fill="none" stroke="#000" stroke-width="1.2" stroke-linejoin="round" d="M1 0V21.5L6 17L11 21.5V0"/></svg>"##;

/// The lists that can grow long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlacesPart {
    Favourites,
    Highlights,
    Notes,
    Recent,
}

/// Something that was just taken away and can be put back.
#[derive(Debug, Clone)]
pub enum Undo {
    Memory(usize, MemoryItem),
    Ribbon(usize, Ribbon),
    Favourite(usize, Favourite),
    Note(usize, VerseNote),
}

impl BibleApp {
    // ----------------------------------------------------------------- Actions

    /// Puts back what the message on screen says was taken away.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        fn put<T>(list: &mut Vec<T>, at: usize, value: T) {
            list.insert(at.min(list.len()), value);
        }
        self.state.toast_message = None;
        let Some((_, undo)) = self.undo.take() else {
            return;
        };
        let state = &mut self.state;
        match undo {
            Undo::Memory(at, item) => {
                if !state.memorize_data.deck.contains(&item.key) {
                    put(&mut state.memorize_data.deck.items, at, item);
                    let _ = state.memorize_store.save(&state.memorize_data);
                }
            }
            Undo::Ribbon(at, ribbon) => put(&mut state.study.ribbons, at, ribbon),
            Undo::Favourite(at, favourite) => {
                if state.favourite_at(&favourite.passage).is_none() {
                    put(&mut state.study.favourites, at, favourite);
                }
            }
            Undo::Note(at, note) => {
                if state.study.note_for_passage(&note.passage).is_none() {
                    put(&mut state.study.notes, at, note);
                }
            }
        }
        let _ = self.state.study.save();
        cx.notify();
    }

    /// Opens a saved place in the translation being read.
    fn open_place(&mut self, passage: PassageRef, translation: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(window, cx);
        let passage = if translation.is_empty() { passage } else { in_reading(&self.state, passage, translation) };
        self.go_to(passage, cx);
    }

    pub fn open_ribbon(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ribbon) = self.state.study.ribbon(id).cloned() else {
            return;
        };
        self.state.study.use_ribbon(id);
        self.open_place(ribbon.passage, &ribbon.translation, window, cx);
    }

    pub fn open_ribbons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_note(cx);
        self.stop_renaming(cx);
        let book = self.state.book_name(&self.state.current.book_id);
        self.ribbon_input.update(cx, |input, _| input.set_placeholder(book));
        self.open_overlay(Overlay::Ribbons, window, cx);
    }

    /// Where a ribbon placed now would lie: the chapter, or the selected verse.
    fn ribbon_place(&self) -> PassageRef {
        PassageRef { verse_end: None, ..self.state.current.clone() }
    }

    /// Places a new ribbon, named after the book unless something was typed.
    pub fn place_ribbon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.ribbon_input.read(cx).text().trim().to_string();
        let place = self.ribbon_place();
        let label = if typed.is_empty() { self.state.book_name(&place.book_id) } else { typed };
        let translation = self.state.shown_translation().id.clone();
        let name = self.state.place_name(&place);
        self.state.study.add_ribbon(&label, place, &translation);
        self.ribbon_placed(name, window, cx);
    }

    pub fn move_ribbon_here(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.ribbon_place();
        let translation = self.state.shown_translation().id.clone();
        let name = self.state.place_name(&place);
        self.state.study.move_ribbon(id, place, &translation);
        self.ribbon_placed(name, window, cx);
    }

    fn ribbon_placed(&mut self, place: String, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.state.study.save();
        self.ribbon_input.update(cx, |input, cx| input.set_text("", cx));
        self.close_overlay(window, cx);
        self.toast(format!("Ribbon at {place}"), cx);
    }

    /// Takes the ribbon along when its reader goes on to the next chapter.
    pub(super) fn carry_ribbon(&mut self, to: &PassageRef) {
        let (book, chapter) = (self.state.current.book_id.clone(), self.state.current.chapter);
        let Some(id) = self.state.followed_ribbon(&book, chapter).map(|r| r.id.clone()) else {
            return;
        };
        let translation = self.state.bible_repo.translation_of(&to.book_id).id.clone();
        self.state.study.move_ribbon(&id, to.clone(), &translation);
    }

    pub fn rename_ribbon(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.state.study.ribbon(id).map(|r| r.label.clone()) else {
            return;
        };
        self.renaming = Some(id.to_string());
        self.ribbon_input.update(cx, |input, cx| {
            input.set_text(&label, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Leaves the field for a ribbon's label. Returns whether it was open.
    pub(super) fn stop_renaming(&mut self, cx: &mut Context<Self>) -> bool {
        self.ribbon_input.update(cx, |input, cx| input.set_text("", cx));
        self.renaming.take().is_some()
    }

    /// Return in the field for a label.
    pub(super) fn ribbon_submitted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.renaming.clone() else {
            if self.state.overlay == Some(Overlay::Ribbons) {
                self.place_ribbon(window, cx);
            }
            return;
        };
        let label = self.ribbon_input.read(cx).text().to_string();
        self.state.study.rename_ribbon(&id, &label);
        let _ = self.state.study.save();
        self.stop_renaming(cx);
        self.focus_page(window, cx);
        cx.notify();
    }

    fn remove_ribbon(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_renaming(cx);
        self.focus_page(window, cx);
        if let Some((at, ribbon)) = self.state.study.remove_ribbon(id) {
            let _ = self.state.study.save();
            let message = format!("Removed the ribbon “{}”", ribbon.label);
            self.toast_with_undo(message, Undo::Ribbon(at, ribbon), cx);
        }
    }

    /// Takes a passage out of the deck, from its list.
    pub(super) fn remove_from_deck(&mut self, storage_id: &str, cx: &mut Context<Self>) {
        let items = &self.state.memorize_data.deck.items;
        let Some(at) = items.iter().position(|i| i.key.storage_id() == storage_id) else {
            return;
        };
        let item = items[at].clone();
        self.state.remove_memorize_item_by_storage_id(storage_id);
        let message = format!("Removed {} from memory", item.title);
        self.toast_with_undo(message, Undo::Memory(at, item), cx);
    }

    /// Adds a passage of the page to the favourites, or takes it out again.
    pub fn toggle_favourite(&mut self, passage: PassageRef, cx: &mut Context<Self>) {
        if let Some(id) = self.state.favourite_at(&passage).map(|f| f.id.clone()) {
            self.remove_favourite(&id, cx);
            return;
        }
        let chapter = self.state.current_chapter().filter(|c| c.number == passage.chapter);
        let text = chapter.map(|c| excerpt(c.verses.iter().filter(|v| {
            passage.selected_range().is_none_or(|(start, end)| (start..=end).contains(&v.number))
        }).map(|v| v.text.as_str())));
        let translation = self.state.shown_translation().id.clone();
        let name = self.state.place_name(&passage);
        self.state.study.add_favourite(passage, &translation, &text.unwrap_or_default());
        let _ = self.state.study.save();
        self.toast(format!("Added {name} to your favourites"), cx);
    }

    fn remove_favourite(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some((at, favourite)) = self.state.study.remove_favourite(id) {
            let _ = self.state.study.save();
            let message = format!("Removed {} from your favourites", self.state.place_name(&favourite.passage));
            self.toast_with_undo(message, Undo::Favourite(at, favourite), cx);
        }
    }

    fn remove_note(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.state.study.notes.iter().position(|n| n.id == id) {
            let note = self.state.study.notes.remove(at);
            let _ = self.state.study.save();
            let message = format!("Deleted the note on {}", self.state.place_name(&note.passage));
            self.toast_with_undo(message, Undo::Note(at, note), cx);
        }
    }

    // ------------------------------------------------------------- In the reader

    /// The ribbon hanging down from the header over the edge of the page, or
    /// the faint outline of one.
    pub(super) fn render_hanging_ribbon(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.state.within_vespers() || self.state.current_chapter().is_none() {
            return None;
        }
        let theme = self.state.theme;
        let current = &self.state.current;
        let here = self.state.followed_ribbon(&current.book_id, current.chapter);
        let (shape, height, color) = match here {
            Some(_) => (HANGING, 40.0, theme.rubric),
            None => (ABSENT, 24.0, theme.text_muted.opacity(0.75)),
        };
        let name = match here {
            Some(ribbon) => format!("Ribbon: {}", ribbon.label),
            None => "Place a ribbon".to_string(),
        };
        Some(
            div()
                .id("hanging-ribbon")
                .debug_selector(|| "hanging-ribbon".into())
                .aria_label(name)
                .absolute()
                .top_0()
                .right_0()
                .w(px(44.0))
                .h(px(48.0))
                .pr(px(4.0))
                .flex()
                .justify_end()
                .items_start()
                .cursor_pointer()
                .hover(|s| s.opacity(0.75))
                .child(svg().data(shape).flex_shrink_0().w(px(12.0)).h(px(height)).text_color(color))
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    app.open_ribbons(window, cx);
                }))
                .into_any_element(),
        )
    }

    /// A star that keeps a chapter among the favourites.
    pub(super) fn chapter_star(&self, id: &'static str, chapter: PassageRef, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = self.state.theme;
        let on = self.state.favourite_at(&chapter).is_some();
        let color = if on { theme.rubric } else { theme.text_muted };
        div()
            .id(id)
            .aria_label(if on { "Remove the chapter from your favourites" } else { "Add the chapter to your favourites" })
            .size(layout.target())
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .child(icon(if on { Icon::StarFilled } else { Icon::Star }, 18.0, color))
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                app.toggle_favourite(chapter.clone(), cx);
            }))
    }

    /// The end of a chapter: whether a ribbon goes along from here, and the way
    /// to the ribbons. A button like the star beside it.
    pub(super) fn ribbon_at_end(&self, chapter: &PassageRef, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = self.state.theme;
        let here = self.state.followed_ribbon(&chapter.book_id, chapter.chapter);
        let (glyph, color, label) = match here {
            Some(ribbon) => (Icon::RibbonFilled, theme.rubric, format!("Ribbon: {}", ribbon.label)),
            None => (Icon::Ribbon, theme.text_muted, "Place a ribbon".to_string()),
        };
        div()
            .id("ribbon-at-end")
            .debug_selector(|| "ribbon-at-end".into())
            .aria_label(label)
            .size(layout.target())
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .child(icon(glyph, 18.0, color))
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                app.open_ribbons(window, cx);
            }))
    }

    /// Whether the header has room for the star and share buttons of the
    /// chapter. Where it has not, they are in the ribbons' sheet.
    pub(super) fn chapter_actions_in_header(layout: Layout) -> bool {
        !layout.phone && layout.width >= HEADER_ACTIONS_WIDTH
    }

    /// The chapter being read: keeping it or sharing it, without scrolling to
    /// its end.
    fn chapter_actions(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let current = &self.state.current;
        let chapter = PassageRef::chapter(current.book_id.clone(), current.chapter);
        let on = self.state.favourite_at(&chapter).is_some();
        let button = |id: &'static str, glyph, color, label: &'static str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .h(layout.target())
                .px(px(8.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(layout.ui_text())
                .text_color(theme.text_secondary)
                .cursor_pointer()
                .hover(move |s| s.bg(theme.bg_surface_hover))
                .child(icon(glyph, 17.0, color))
                .child(label)
        };
        let (star, color, label) = if on {
            (Icon::StarFilled, theme.rubric, "Remove from favourites")
        } else {
            (Icon::Star, theme.text_muted, "Add to favourites")
        };
        div()
            .flex_shrink_0()
            .mx(px(if layout.phone { 12.0 } else { 14.0 }))
            .pb(px(4.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .child(button("ribbons-favourite", star, color, label).on_click(cx.listener(
                move |app, _: &ClickEvent, _, cx| app.toggle_favourite(chapter.clone(), cx),
            )))
            .child(button("ribbons-share", Icon::Share, theme.text_muted, "Share chapter").on_click(
                cx.listener(|app, _: &ClickEvent, window, cx| app.share_chapter(window, cx)),
            ))
    }

    // ------------------------------------------------------------ Ribbon sheet

    pub(super) fn render_ribbons(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let current = &self.state.current;
        let place = self.state.place_name(&self.ribbon_place());
        let margin = px(if layout.phone { 20.0 } else { 22.0 });
        let followed = self.state.followed_ribbon(&current.book_id, current.chapter).map(|r| r.id.clone());
        let ribbons = &self.state.study.ribbons;

        let rows: Vec<_> = ribbons
            .iter()
            .map(|ribbon| {
                if self.renaming.as_ref() == Some(&ribbon.id) {
                    return self.ribbon_editor(ribbon, layout, cx).px(margin).py(px(8.0)).into_any_element();
                }
                let here = followed.as_ref() == Some(&ribbon.id);
                let beside = !here && self.state.lies_in(ribbon, &current.book_id, current.chapter);
                let at = match (here, ribbon_name(&self.state, ribbon)) {
                    (true, at) => format!("{at} · moves on with you"),
                    (false, at) => at,
                };
                let id = ribbon.id.clone();
                let place_here = (!here).then(|| {
                    let label = if beside { "Follow" } else { "Move here" };
                    quiet_button(SharedString::from(format!("move-{id}")), label, layout, theme).on_click(
                        cx.listener({
                            let id = id.clone();
                            move |app, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                app.move_ribbon_here(&id, window, cx);
                            }
                        }),
                    )
                });
                self.ribbon_row(ribbon, at, here, layout, cx)
                    .pl(margin)
                    .pr(px(if layout.phone { 8.0 } else { 14.0 }))
                    .children(place_here)
                    .child(self.rename_button(&id, layout, cx))
                    .into_any_element()
            })
            .collect();

        let intro = ribbons.is_empty().then(|| {
            div()
                .text_size(layout.ui_text())
                .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                .text_color(theme.text_secondary)
                .child(
                    "A ribbon keeps your place, and goes along when you turn to the next chapter. \
                     Give each study its own.",
                )
        });
        let new = self.renaming.is_none().then(|| {
            div()
                .px(margin)
                .pt(px(if ribbons.is_empty() { 0.0 } else { 12.0 }))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(intro)
                .child(section_label("New ribbon", layout, theme))
                .child(self.label_field(layout))
                .child(
                    div().flex().child(
                        primary_button("place-ribbon", format!("Place it at {place}"), layout, theme).on_click(
                            cx.listener(|app, _: &ClickEvent, window, cx| app.place_ribbon(window, cx)),
                        ),
                    ),
                )
        });
        let actions = (!Self::chapter_actions_in_header(layout) && !self.state.within_vespers())
            .then(|| self.chapter_actions(layout, cx));
        let body = div()
            .id("ribbons-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(20.0))
            .flex()
            .flex_col()
            .children(actions)
            .child(div().flex_shrink_0().children(rows))
            .children(new);
        Sheet { id: "ribbons", title: "Ribbons".into(), width: 480.0, tall: false, leading: None }
            .render(body, layout, theme, cx)
    }

    fn label_field(&self, layout: Layout) -> Div {
        self.input_box(&self.ribbon_input, layout, Icon::Ribbon)
    }

    /// A ribbon's label being changed.
    fn ribbon_editor(&self, ribbon: &Ribbon, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let id = ribbon.id.clone();
        div().flex().flex_col().gap(px(8.0)).child(self.label_field(layout)).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("remove-ribbon")
                        .h(layout.target())
                        .flex()
                        .items_center()
                        .text_size(layout.ui_text())
                        .text_color(theme.danger)
                        .cursor_pointer()
                        .child("Remove")
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.remove_ribbon(&id, window, cx);
                        })),
                )
                .child(div().flex_1())
                .child(quiet_button("keep-label", "Cancel", layout, theme).on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| {
                        app.stop_renaming(cx);
                        app.focus_page(window, cx);
                        cx.notify();
                    },
                )))
                .child(quiet_button("save-label", "Save", layout, theme).on_click(
                    cx.listener(|app, _: &ClickEvent, window, cx| app.ribbon_submitted(window, cx)),
                )),
        )
    }

    fn rename_button(&self, id: &str, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let (entity, id) = (cx.entity(), id.to_string());
        icon_button(SharedString::from(format!("rename-{id}")), Icon::Note, "Rename or remove", false, layout, self.state.theme)
            .on_click(contained(move |window, cx| {
                entity.update(cx, |app, cx| app.rename_ribbon(&id, window, cx));
            }))
    }

    /// A ribbon's label and place. A tap goes there.
    fn ribbon_row(&self, ribbon: &Ribbon, at: String, here: bool, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = self.state.theme;
        let id = ribbon.id.clone();
        row(SharedString::from(format!("open-{id}")), layout, theme)
            .child(icon(Icon::RibbonFilled, 20.0, theme.rubric))
            .child(
                two_lines(ribbon.label.clone(), Some(at), layout, theme)
                    .when(here, |d| d.text_color(theme.rubric)),
            )
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| app.open_ribbon(&id, window, cx)))
    }

    // ------------------------------------------------------------------ Places

    /// The Places tab of a phone.
    pub(super) fn render_places_tab(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("places-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.places_scroll)
            .flex()
            .flex_col()
            .items_center()
            .child(div().w_full().max_w(px(640.0)).flex_shrink_0().pt(px(14.0)).pb(px(28.0)).child(self.places(layout, cx)))
            .into_any_element()
    }

    /// Everything saved, one list below the other. Rows fill the width.
    pub(super) fn places(&self, layout: Layout, cx: &mut Context<Self>) -> Div {
        let (state, theme) = (&self.state, self.state.theme);
        let study = &state.study;
        // The field for a label is only ever in one place.
        let sheet_open = state.overlay == Some(Overlay::Ribbons);
        let side = px(if layout.phone { 20.0 } else { 10.0 });

        let ribbons = study.ribbons.iter().map(|ribbon| {
            if !sheet_open && self.renaming.as_ref() == Some(&ribbon.id) {
                return self.ribbon_editor(ribbon, layout, cx).px(side).py(px(8.0)).into_any_element();
            }
            self.ribbon_row(ribbon, ribbon_name(state, ribbon), false, layout, cx)
                .child(self.rename_button(&ribbon.id, layout, cx))
                .into_any_element()
        });
        let mut ribbons: Vec<AnyElement> = ribbons.collect();
        let here = state.place_name(&PassageRef::chapter(state.current.book_id.clone(), state.current.chapter));
        ribbons.push(
            row("new-ribbon", layout, theme)
                .text_size(layout.ui_text())
                .text_color(theme.text_secondary)
                .child(div().w(px(20.0)).flex().justify_center().child(icon(Icon::Plus, 16.0, theme.text_muted)))
                .child(div().min_w_0().truncate().child(format!("New ribbon at {here}")))
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.open_ribbons(window, cx)))
                .into_any_element(),
        );

        let favourites: Vec<_> = study
            .favourites
            .iter()
            .map(|favourite| {
                let (id, passage, from) = (favourite.id.clone(), favourite.passage.clone(), favourite.translation.clone());
                let (entity, remove) = (cx.entity(), favourite.id.clone());
                let text = (!favourite.text.is_empty()).then(|| favourite.text.clone());
                row(SharedString::from(id), layout, theme)
                    .child(two_lines(state.place_name(&passage), text, layout, theme))
                    .child(
                        icon_button(
                            SharedString::from(format!("drop-{remove}")),
                            Icon::StarFilled,
                            "Remove from your favourites",
                            false,
                            layout,
                            Theme { text_secondary: theme.rubric, ..theme },
                        )
                        .on_click(contained(move |_, cx| {
                            entity.update(cx, |app, cx| app.remove_favourite(&remove, cx));
                        })),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_place(passage.clone(), &from, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let highlights: Vec<_> = highlighted(state)
            .into_iter()
            .map(|(passage, color)| {
                row(SharedString::from(format!("marked-{}", passage.storage_key())), layout, theme)
                    .child(dot(theme.highlight_bg(color), theme))
                    .child(two_lines(state.place_name(&passage), None, layout, theme))
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_place(passage.clone(), "", window, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let mut notes: Vec<&VerseNote> = study.notes.iter().collect();
        notes.sort_by_key(|n| std::cmp::Reverse(n.updated_at));
        let notes: Vec<_> = notes
            .into_iter()
            .map(|note| {
                let (passage, id, entity) = (note.passage.clone(), note.id.clone(), cx.entity());
                row(SharedString::from(format!("open-{id}")), layout, theme)
                    .child(two_lines(state.place_name(&passage), Some(excerpt([note.body.as_str()])), layout, theme))
                    .child(
                        icon_button(SharedString::from(format!("drop-{id}")), Icon::Close, "Delete the note", false, layout, theme)
                            .on_click(contained(move |_, cx| {
                                entity.update(cx, |app, cx| app.remove_note(&id, cx));
                            })),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_place(passage.clone(), "", window, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let recent = study.history.iter().map(|entry| {
            let passage = entry.passage.clone();
            row(SharedString::from(format!("recent-{}", passage.storage_key())), layout, theme)
                .child(two_lines(state.place_name(&passage), None, layout, theme))
                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                    app.open_place(passage.clone(), "", window, cx);
                }))
                .into_any_element()
        });
        let recent: Vec<_> = recent.collect();

        let hint = favourites.is_empty().then(|| {
            div()
                .px(side)
                .py(px(4.0))
                .text_size(layout.ui_text())
                .line_height(px(if layout.phone { 22.0 } else { 19.0 }))
                .text_color(theme.text_secondary)
                .child("The star on a verse or beside a chapter’s title keeps it here.")
                .into_any_element()
        });
        let favourites = if let Some(hint) = hint { vec![hint] } else { favourites };
        let heading = |text| section_label(text, layout, theme).px(side).pb(px(4.0));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if layout.phone { 22.0 } else { 18.0 }))
            .child(div().child(heading("Ribbons")).children(ribbons))
            .child(self.some(PlacesPart::Favourites, heading("Favourites"), favourites, layout, cx))
            .when(!highlights.is_empty(), |d| {
                d.child(self.some(PlacesPart::Highlights, heading("Highlights"), highlights, layout, cx))
            })
            .when(!notes.is_empty(), |d| {
                d.child(self.some(PlacesPart::Notes, heading("Notes"), notes, layout, cx))
            })
            .when(!recent.is_empty(), |d| {
                d.child(self.some(PlacesPart::Recent, heading("Recently read"), recent, layout, cx))
            })
    }

    /// The first rows of a list, and all of them once asked for.
    fn some(&self, part: PlacesPart, heading: Div, mut rows: Vec<AnyElement>, layout: Layout, cx: &mut Context<Self>) -> Div {
        let theme = self.state.theme;
        let (count, open) = (rows.len(), self.places_open.contains(&part));
        if !open {
            // One more row takes no more room than saying that there is one.
            rows.truncate(if count == FEW + 1 { count } else { FEW });
        }
        let more = count > FEW + 1;
        div().child(heading).children(rows).when(more, |d| {
            d.child(
                row(SharedString::from(format!("all-{part:?}")), layout, theme)
                    .text_size(layout.small_text())
                    .text_color(theme.text_muted)
                    .child(if open { "Show fewer".to_string() } else { format!("Show all {count}") })
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        if !app.places_open.remove(&part) {
                            app.places_open.insert(part);
                        }
                        cx.notify();
                    })),
            )
        })
    }

    /// Whether a phone's Search or Places tab is in front.
    pub(super) fn in_side_tab(&self) -> bool {
        matches!(self.state.active_tab, AppTab::Search | AppTab::Places)
    }
}

fn ribbon_name(state: &AppState, ribbon: &Ribbon) -> String {
    state.place_name(&ribbon.passage)
}

/// The highlighted verses in the order of the Bible, neighbours of one colour
/// together.
fn highlighted(state: &AppState) -> Vec<(PassageRef, HighlightColor)> {
    let books = state.books();
    let mut verses: Vec<_> = (state.study.highlights.iter())
        .filter_map(|(key, color)| {
            let mut parts = key.split(':');
            let (book, chapter) = (parts.next()?, parts.next()?.parse().ok()?);
            let (start, end) = match parts.next()? {
                verses if verses.contains('-') => verses.split_once('-')?,
                verse => (verse, verse),
            };
            let at = books.iter().position(|b| b.id.eq_ignore_ascii_case(book)).unwrap_or(usize::MAX);
            let passage = PassageRef::verse_range(book, chapter, start.parse().ok()?, end.parse().ok()?);
            Some((at, passage, *color))
        })
        .collect();
    verses.sort_by(|(a, p, _), (b, q, _)| {
        (a, &p.book_id, p.chapter, p.verse).cmp(&(b, &q.book_id, q.chapter, q.verse))
    });
    let mut out: Vec<(PassageRef, HighlightColor)> = Vec::new();
    for (_, passage, color) in verses {
        let (start, end) = passage.selected_range().unwrap_or_default();
        if let Some((last, last_color)) = out.last_mut()
            && *last_color == color
            && (&last.book_id, last.chapter) == (&passage.book_id, passage.chapter)
            && last.selected_range().is_some_and(|(_, e)| e + 1 == start)
        {
            last.verse_end = Some(end);
        } else {
            out.push((passage, color));
        }
    }
    out
}

/// The beginning of a text, on one line.
fn excerpt<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for word in texts.into_iter().flat_map(str::split_whitespace) {
        if out.chars().count() + word.chars().count() >= EXCERPT {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn dot(color: Hsla, theme: Theme) -> Div {
    div().size(px(16.0)).mx(px(2.0)).flex_shrink_0().rounded_full().bg(color).border_1().border_color(theme.accent.opacity(0.45))
}

fn row(id: impl Into<gpui::ElementId>, layout: Layout, theme: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(if layout.phone { 48.0 } else { 34.0 }))
        .pl(px(if layout.phone { 20.0 } else { 10.0 }))
        .pr(px(if layout.phone { 8.0 } else { 4.0 }))
        .py(px(if layout.phone { 6.0 } else { 4.0 }))
        .rounded(px(if layout.phone { 0.0 } else { 7.0 }))
        .flex()
        .items_center()
        .gap(px(if layout.phone { 11.0 } else { 8.0 }))
        .cursor_pointer()
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .active(move |s| s.bg(theme.bg_surface_hover))
}

fn two_lines(title: String, text: Option<String>, layout: Layout, theme: Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .text_color(theme.text_primary)
        .child(
            div()
                .truncate()
                .text_size(px(if layout.phone { 16.0 } else { 13.5 }))
                .line_height(px(if layout.phone { 22.0 } else { 18.0 }))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .children(text.map(|text| {
            div()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(layout.small_text())
                .line_height(px(if layout.phone { 18.0 } else { 16.0 }))
                .text_color(theme.text_secondary)
                .child(text)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_highlights_are_listed_as_one() {
        let mut state = AppState::new();
        state.study.highlights.clear();
        for (book, chapter, verse, color) in [
            ("JHN", 3, 17, HighlightColor::Gold),
            ("JHN", 3, 16, HighlightColor::Gold),
            ("JHN", 3, 18, HighlightColor::Sky),
            ("GEN", 10, 1, HighlightColor::Gold),
            ("GEN", 9, 2, HighlightColor::Gold),
        ] {
            state.study.set_highlight(&PassageRef::verse(book, chapter, verse), color);
        }
        let listed: Vec<_> = highlighted(&state).iter().map(|(p, _)| p.storage_key()).collect();
        assert_eq!(listed, ["GEN:9:2", "GEN:10:1", "JHN:3:16-17", "JHN:3:18"]);
    }

    #[test]
    fn excerpts_end_between_words() {
        assert_eq!(excerpt(["In  the\nbeginning", "God"]), "In the beginning God");
        let long = excerpt(["größer "].iter().cycle().take(60).copied());
        assert!(long.ends_with("größer…") && long.chars().count() <= EXCERPT);
    }
}
