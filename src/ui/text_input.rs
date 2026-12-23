//! An editable text field: one line for searches, several for notes.
//!
//! Implements the platform input handler, so input methods, dictation,
//! autocorrect and on-screen keyboards all work.

use crate::theme::Theme;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
    div, fill, point, prelude::*, px, relative, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Changed,
    /// Return in a single-line field, Command-Return in a multi-line one.
    Submitted,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    text: String,
    placeholder: SharedString,
    multiline: bool,
    pub theme: Theme,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    dragging: bool,
    /// How far a single line has scrolled to keep the caret in view.
    scroll_x: Pixels,
    layout: Option<Lines>,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, multiline: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            text: String::new(),
            placeholder: placeholder.into(),
            multiline,
            theme: Theme::default(),
            selection: 0..0,
            reversed: false,
            marked: None,
            dragging: false,
            scroll_x: px(0.0),
            layout: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Shown while the field is empty.
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// Replaces the contents without reporting a change.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.selection = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.scroll_x = px(0.0);
        cx.notify();
    }

    /// Focuses the field, bringing up the on-screen keyboard if there is one.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
    }

    fn caret(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    fn move_to(&mut self, offset: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        if extend {
            let anchor = if self.reversed { self.selection.end } else { self.selection.start };
            self.reversed = offset < anchor;
            self.selection = offset.min(anchor)..offset.max(anchor);
        } else {
            self.selection = offset..offset;
            self.reversed = false;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace(&mut self, range: Range<usize>, new: &str, window: &Window, cx: &mut Context<Self>) {
        self.text.replace_range(range.clone(), new);
        let caret = range.start + new.len();
        self.selection = caret..caret;
        self.reversed = false;
        self.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn insert(&mut self, item: ClipboardItem, window: &Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            let text = if self.multiline { text } else { text.replace('\n', " ") };
            self.replace(self.selection.clone(), &text, window, cx);
        }
    }

    fn before(&self, offset: usize, word: bool) -> usize {
        let head = &self.text[..offset];
        if word {
            head.unicode_word_indices().next_back().map_or(0, |(i, _)| i)
        } else {
            head.grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
        }
    }

    fn after(&self, offset: usize, word: bool) -> usize {
        let tail = &self.text[offset..];
        let step = if word {
            tail.unicode_word_indices().next().map(|(i, w)| i + w.len())
        } else {
            tail.graphemes(true).next().map(str::len)
        };
        offset + step.unwrap_or(tail.len())
    }

    /// Where the caret lands one visual line up or down.
    fn vertically(&self, lines: f32) -> usize {
        let Some(layout) = &self.layout else {
            return self.caret();
        };
        let at = layout.position(self.caret());
        let y = at.y + layout.line_height * (lines + 0.5);
        if y < px(0.0) {
            0
        } else if y > layout.height() {
            self.text.len()
        } else {
            layout.index(point(at.x, y))
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let m = keys.modifiers;
        let command = m.secondary(cx);
        let (caret, extend) = (self.caret(), m.shift);
        match keys.key.as_str() {
            "backspace" | "delete" => {
                let range = if !self.selection.is_empty() {
                    self.selection.clone()
                } else if keys.key == "backspace" {
                    let start = if m.platform { 0 } else { self.before(caret, m.alt) };
                    start..caret
                } else {
                    caret..self.after(caret, m.alt)
                };
                if !range.is_empty() {
                    self.replace(range, "", window, cx);
                }
            }
            "left" => {
                let to = if m.platform {
                    0
                } else if !extend && !self.selection.is_empty() {
                    self.selection.start
                } else {
                    self.before(caret, m.alt)
                };
                self.move_to(to, extend, window, cx);
            }
            "right" => {
                let to = if m.platform {
                    self.text.len()
                } else if !extend && !self.selection.is_empty() {
                    self.selection.end
                } else {
                    self.after(caret, m.alt)
                };
                self.move_to(to, extend, window, cx);
            }
            "home" => self.move_to(0, extend, window, cx),
            "end" => self.move_to(self.text.len(), extend, window, cx),
            "up" if self.multiline => self.move_to(self.vertically(-1.0), extend, window, cx),
            "down" if self.multiline => self.move_to(self.vertically(1.0), extend, window, cx),
            "enter" if self.multiline && !command => {
                self.replace(self.selection.clone(), "\n", window, cx);
            }
            "enter" => cx.emit(InputEvent::Submitted),
            "a" if command => {
                self.selection = 0..self.text.len();
                self.reversed = false;
                cx.notify();
            }
            "c" | "x" if command => {
                if !self.selection.is_empty() {
                    let picked = self.text[self.selection.clone()].to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(picked));
                    if keys.key == "x" {
                        self.replace(self.selection.clone(), "", window, cx);
                    }
                }
            }
            // A browser hands over the clipboard only in an event of its own,
            // which follows this key and ends in `paste`.
            "v" if command && !cfg!(target_family = "wasm") => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.insert(item, window, cx);
                }
            }
            // Escape, shortcuts and plain typing are handled elsewhere.
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match &self.layout {
            Some(layout) if !self.text.is_empty() => {
                layout.index(position - layout.bounds.origin + point(self.scroll_x, px(0.0)))
            }
            _ => 0,
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.dragging = true;
        let at = self.index_at(event.position);
        match event.click_count {
            2 => {
                let (start, end) = (self.before(self.after(at, false), true), self.after(at, true));
                self.selection = start..end.max(start);
                self.reversed = false;
                cx.notify();
            }
            3 => {
                self.selection = 0..self.text.len();
                cx.notify();
            }
            _ => self.move_to(at, event.modifiers.shift, window, cx),
        }
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging && event.pressed_button == Some(MouseButton::Left) {
            self.move_to(self.index_at(event.position), true, window, cx);
        }
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        self.text
            .char_indices()
            .find(|(_, c)| {
                let here = units;
                units += c.len_utf16();
                here >= offset
            })
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.text[..offset].encode_utf16().count()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.from_utf16(range.start)..self.from_utf16(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    fn target_range(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|r| self.range_from_utf16(&r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = self.range_from_utf16(&range);
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.multiline && new == "\n" {
            cx.emit(InputEvent::Submitted);
            return;
        }
        let range = self.target_range(range);
        self.replace(range, new, window, cx);
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        self.insert(item, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.target_range(range);
        self.replace(range.clone(), new, window, cx);
        if new.is_empty() {
            return;
        }
        self.marked = Some(range.start..range.start + new.len());
        if let Some(selected) = selected {
            let base = self.to_utf16(range.start);
            self.selection =
                self.range_from_utf16(&(base + selected.start..base + selected.end));
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range);
        let (start, end) = (layout.position(range.start), layout.position(range.end));
        let width = if start.y == end.y { end.x - start.x } else { px(1.0) };
        Some(Bounds::new(
            bounds.origin + start - point(self.scroll_x, px(0.0)),
            size(width, layout.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.layout.as_ref()?;
        Some(self.to_utf16(self.index_at(position)))
    }
}

/// Shaped text with one entry per typed line, each possibly wrapped.
struct Lines {
    lines: Vec<WrappedLine>,
    line_height: Pixels,
    bounds: Bounds<Pixels>,
}

impl Lines {
    fn shape(input: &TextInput, width: Option<Pixels>, window: &Window) -> Self {
        let style = window.text_style();
        let empty = input.text.is_empty();
        let text: SharedString = if empty {
            input.placeholder.clone()
        } else {
            input.text.clone().into()
        };
        let run = |len, marked: bool| TextRun {
            len,
            font: style.font(),
            color: if empty { input.theme.text_muted } else { style.color },
            background_color: None,
            underline: marked.then_some(UnderlineStyle {
                color: Some(style.color),
                thickness: px(1.0),
                wavy: false,
            }),
            strikethrough: None,
        };
        let runs = match input.marked.as_ref().filter(|_| !empty) {
            Some(marked) => vec![
                run(marked.start, false),
                run(marked.len(), true),
                run(text.len() - marked.end, false),
            ],
            None => vec![run(text.len(), false)],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let wrap = width.filter(|_| input.multiline);
        let lines = window
            .text_system()
            .shape_text(text, font_size, &runs, wrap, None)
            .map(|lines| lines.into_vec())
            .unwrap_or_default();
        Self {
            lines,
            line_height: window.line_height(),
            bounds: Bounds::default(),
        }
    }

    fn height(&self) -> Pixels {
        let rows: Pixels = self.lines.iter().map(|l| l.size(self.line_height).height).sum();
        rows.max(self.line_height)
    }

    fn position(&self, index: usize) -> Point<Pixels> {
        let (mut start, mut y) = (0, px(0.0));
        for line in &self.lines {
            if index <= start + line.len() {
                let at = line
                    .position_for_index(index - start, self.line_height)
                    .unwrap_or_default();
                return point(at.x, at.y + y);
            }
            start += line.len() + 1;
            y += line.size(self.line_height).height;
        }
        point(px(0.0), y)
    }

    fn index(&self, position: Point<Pixels>) -> usize {
        let (mut start, mut y) = (0, px(0.0));
        for line in &self.lines {
            let height = line.size(self.line_height).height;
            if position.y < y + height {
                let local = point(position.x, (position.y - y).max(px(0.0)));
                let (Ok(i) | Err(i)) = line.closest_index_for_position(local, self.line_height);
                return start + i;
            }
            start += line.len() + 1;
            y += height;
        }
        start.saturating_sub(1)
    }

    /// One rectangle per visual line of `range`.
    fn selection_rects(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let (start, end) = (self.position(range.start), self.position(range.end));
        let mut rects = Vec::new();
        let mut y = start.y;
        while y <= end.y {
            let left = if y == start.y { start.x } else { px(0.0) };
            let right = if y == end.y { end.x } else { width };
            rects.push(Bounds::new(point(left, y), size((right - left).max(px(2.0)), self.line_height)));
            y += self.line_height;
        }
        rects
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct Prepared {
    lines: Lines,
    origin: Point<Pixels>,
    caret: PaintQuad,
    selection: Vec<PaintQuad>,
}

impl gpui::Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !self.input.read(cx).multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let input = self.input.clone();
        let text_style = window.text_style();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let refinement = gpui::TextStyleRefinement {
                font_family: Some(text_style.font_family.clone()),
                font_size: Some(text_style.font_size),
                line_height: Some(text_style.line_height),
                ..Default::default()
            };
            window.with_text_style(Some(refinement), |window| {
                let lines = Lines::shape(input.read(cx), width, window);
                size(width.unwrap_or(px(200.0)), lines.height())
            })
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let theme = self.input.read(cx).theme;
        let mut lines = Lines::shape(self.input.read(cx), Some(bounds.size.width), window);
        lines.bounds = bounds;
        let caret_at = lines.position(self.input.read(cx).caret());
        let scroll_x = self.input.update(cx, |input, _| {
            if input.multiline || input.text.is_empty() {
                input.scroll_x = px(0.0);
            } else {
                let room = bounds.size.width - px(4.0);
                input.scroll_x = input
                    .scroll_x
                    .max(caret_at.x - room)
                    .min(caret_at.x)
                    .max(px(0.0));
            }
            input.scroll_x
        });
        let input = self.input.read(cx);
        let origin = bounds.origin - point(scroll_x, px(0.0));
        let selection = if input.selection.is_empty() {
            Vec::new()
        } else {
            lines
                .selection_rects(&input.selection, bounds.size.width)
                .into_iter()
                .map(|r| fill(Bounds::new(origin + r.origin, r.size), theme.accent.opacity(0.28)))
                .collect()
        };
        Prepared {
            caret: fill(
                Bounds::new(origin + caret_at, size(px(1.5), lines.line_height)),
                theme.rubric,
            ),
            lines,
            origin,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.input.clone()), cx);
        for quad in prepared.selection.drain(..) {
            window.paint_quad(quad);
        }
        let lines = std::mem::replace(
            &mut prepared.lines,
            Lines { lines: Vec::new(), line_height: px(0.0), bounds },
        );
        let mut origin = prepared.origin;
        for line in &lines.lines {
            let _ = line.paint(origin, lines.line_height, TextAlign::Left, None, window, cx);
            origin.y += line.size(lines.line_height).height;
        }
        if focus.is_focused(window) {
            window.paint_quad(prepared.caret.clone());
        }
        self.input.update(cx, |input, _| input.layout = Some(lines));
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("text-input")
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(|input, _, _, _| input.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|input, _, _, _| input.dragging = false))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() })
    }
}
