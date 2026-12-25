//! Shared building blocks: layout classes, icons, buttons and sheets.

use crate::theme::{DISPLAY_FONT, Theme, ThemeMode};
use crate::ui::BibleApp;
use gpui::{
    Animation, AnimationExt, AnyElement, App, BoxShadow, ClickEvent, Context, Div, Easing, Edges,
    ElementId, FontWeight, Hsla, IntoElement, ParentElement, Pixels, SharedString, Stateful, Styled,
    TimedTransformation, Transformation, Window, div, ease_out_quint, hsla, linear_color_stop, linear_gradient, point, prelude::*, px, svg,
};
use std::time::Duration;

/// Below this width the app switches to its phone layout.
const PHONE_WIDTH: f32 = 720.0;
/// Below this height, not counting the status bar, a phone counts as short. An
/// iPhone SE has 647, and a tall phone about 660 between a browser's bars.
const SHORT_HEIGHT: f32 = 700.0;
/// Below this width long names no longer fit beside anything. An iPhone SE with
/// its display zoomed has 320.
const NARROW_WIDTH: f32 = 360.0;

/// What a view needs to know about the window it is drawn in.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub phone: bool,
    /// Space taken by notches, the home indicator and the on-screen keyboard.
    pub insets: Edges<Pixels>,
}

impl Layout {
    pub fn of(window: &Window) -> Self {
        let size = window.viewport_size();
        let width: f32 = size.width.into();
        Self {
            width,
            height: size.height.into(),
            phone: width < PHONE_WIDTH,
            insets: window.insets().effective(),
        }
    }

    /// A phone with little height, where the text needs what bars and spacing
    /// would take. A keyboard does not make it one, so nothing jumps with it.
    pub fn short(self) -> bool {
        self.phone && self.height - f32::from(self.insets.top) < SHORT_HEIGHT
    }

    pub fn narrow(self) -> bool {
        self.width < NARROW_WIDTH
    }

    /// Height of the bar at the top of a page, without the status bar over it.
    pub fn bar(self) -> f32 {
        if self.short() { 46.0 } else { 52.0 }
    }

    /// Comfortable size for something tapped with a finger, or clicked.
    pub fn target(self) -> Pixels {
        if self.phone { px(44.0) } else { px(30.0) }
    }

    /// Size of interface text (labels, buttons, lists).
    pub fn ui_text(self) -> Pixels {
        if self.phone { px(15.0) } else { px(13.0) }
    }

    pub fn small_text(self) -> Pixels {
        if self.phone { px(13.0) } else { px(12.0) }
    }
}

pub const TRANSPARENT: Hsla = Hsla {
    h: 0.0,
    s: 0.0,
    l: 0.0,
    a: 0.0,
};

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

macro_rules! icons {
    ($($name:ident => $body:literal),+ $(,)?) => {
        /// Line icons, drawn on a 24-unit grid.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),+ }

        impl Icon {
            fn svg(self) -> &'static [u8] {
                match self {
                    $(Icon::$name => concat!(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">"##,
                        $body,
                        "</svg>",
                    ).as_bytes()),+
                }
            }
        }
    };
}

icons! {
    Menu => r##"<path d="M4 7h16M4 12h16M4 17h16"/>"##,
    Book => r##"<path d="M12 6.5C10 5 7 4.5 3.5 4.5v13.5C7 18 10 18.5 12 20c2-1.5 5-2 8.5-2V4.5C17 4.5 14 5 12 6.5zM12 6.5V20"/>"##,
    Search => r##"<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>"##,
    Brain => r##"<path d="M5 19V6.5A2.5 2.5 0 0 1 7.5 4H19v13H7.5A2.5 2.5 0 0 0 5 19.5 1.5 1.5 0 0 0 6.5 21H19M9 8.5h6M9 12h4"/>"##,
    Ribbon => r##"<path d="M8 3.5h8v17l-4-4-4 4z"/>"##,
    RibbonFilled => r##"<path fill="#000" d="M8 3.5h8v17l-4-4-4 4z"/>"##,
    Star => r##"<path d="M12 4l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z"/>"##,
    StarFilled => r##"<path fill="#000" d="M12 4l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z"/>"##,
    Candle => r##"<path d="M12 2.5c1.8 2 2.6 3.2 2.6 4.5a2.6 2.6 0 0 1-5.2 0c0-1.3.8-2.5 2.6-4.5zM12 9.5V12M9 12h6v7.5H9zM5.5 20.5h13"/>"##,
    Columns => r##"<rect x="3.5" y="5" width="17" height="14" rx="1.5"/><path d="M12 5v14M6.5 9h2.5M6.5 12h2.5M15 9h2.5M15 12h2.5"/>"##,
    ChevronLeft => r##"<path d="M14.5 5.5L8 12l6.5 6.5"/>"##,
    ChevronRight => r##"<path d="M9.5 5.5L16 12l-6.5 6.5"/>"##,
    ChevronDown => r##"<path d="M6 9.5l6 6 6-6"/>"##,
    ChevronUp => r##"<path d="M6 14.5l6-6 6 6"/>"##,
    ArrowUp => r##"<path d="M12 19V5.5M6 11l6-6 6 6"/>"##,
    ArrowDown => r##"<path d="M12 5v13.5M6 13l6 6 6-6"/>"##,
    Swap => r##"<path d="M7 4v15M3.5 15.5L7 19l3.5-3.5M17 20V5M13.5 8.5L17 5l3.5 3.5"/>"##,
    Close => r##"<path d="M6 6l12 12M18 6L6 18"/>"##,
    Check => r##"<path d="M5 12.5l4.5 4.5L19 7.5"/>"##,
    Plus => r##"<path d="M12 5v14M5 12h14"/>"##,
    Minus => r##"<path d="M5 12h14"/>"##,
    Settings => r##"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"##,
    Note => r##"<path d="M4.5 19.5l1-4.2L16.3 4.5a1.8 1.8 0 0 1 2.6 0l.6.6a1.8 1.8 0 0 1 0 2.6L8.7 18.5zM14.5 6.5l3 3"/>"##,
    Copy => r##"<rect x="8.5" y="8.5" width="11" height="11.5" rx="1.5"/><path d="M15.5 8.5V5.5A1.5 1.5 0 0 0 14 4H6a1.5 1.5 0 0 0-1.5 1.5V14A1.5 1.5 0 0 0 6 15.5h2.5"/>"##,
    Commentary => r##"<path d="M4 5h16v11.5h-8L7.5 20v-3.5H4zM8 9h8M8 12.5h5"/>"##,
    Share => r##"<path d="M12 15V4M8 7.5L12 3.5l4 4M6 11.5v8h12v-8"/>"##,
    Download => r##"<path d="M12 3.5V15M8 11.5l4 4 4-4M5 15.5v4h14v-4"/>"##,
    Refresh => r##"<path d="M19.5 12a7.5 7.5 0 1 1-2.3-5.4M19.5 4v4h-4"/>"##,
}

pub fn icon(icon: Icon, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .data(icon.svg())
        .flex_shrink_0()
        .size(px(size))
        .text_color(color)
}

/// An icon that keeps drifting down a little and back. The window moves it in
/// the picture it already has, so nothing is laid out or drawn again.
pub fn drifting_icon(icon: Icon, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .data(icon.svg())
        .flex_shrink_0()
        .size(px(size))
        .text_color(color)
        .with_timed_transformation(
            TimedTransformation::new(Duration::from_millis(2400))
                .from(Transformation::translate(point(px(0.0), px(-2.5))).with_alpha(0.7))
                .to(Transformation::translate(point(px(0.0), px(3.5))))
                .with_easing(Easing::EaseInOut)
                .alternate()
                .with_max_fps(30.0),
        )
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

/// A square button showing only an icon. `label` is read by assistive tools.
pub fn icon_button(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: &'static str,
    active: bool,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    let color = if active { theme.rubric } else { theme.text_secondary };
    div()
        .id(id)
        .aria_label(label)
        .size(layout.target())
        .flex_shrink_0()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(active, |d| d.bg(theme.rubric_soft))
        .hover(move |s| s.bg(theme.bg_surface_hover))
        .active(move |s| s.bg(theme.bg_surface_hover))
        .child(icon(glyph, if layout.phone { 21.0 } else { 17.0 }, color))
}

/// How buttons look, whatever their size.
pub trait ButtonLook: Styled + StatefulInteractiveElement + ParentElement + Sized {
    /// The one important action: rubric red like a wax seal, with a fine
    /// engraved line inside its edge.
    fn primary_look(self, theme: Theme) -> Self {
        let top = theme.rubric.blend(gpui::white().opacity(0.13));
        let foot = theme.rubric.blend(gpui::black().opacity(0.16));
        self.relative()
            .bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(foot, 1.0)))
            .border_1()
            .border_color(theme.rubric.blend(gpui::black().opacity(0.3)))
            .shadow(vec![
                button_shadow(theme.rubric.blend(gpui::black().opacity(0.5)).opacity(0.28), 3.0, 8.0),
                button_shadow(gpui::black().opacity(0.14), 1.0, 2.0),
            ])
            .font_family(DISPLAY_FONT)
            .font_weight(FontWeight::BOLD)
            .text_color(theme.on_rubric())
            .cursor_pointer()
            .hover(move |s| {
                s.bg(linear_gradient(
                    180.0,
                    linear_color_stop(top.blend(gpui::white().opacity(0.07)), 0.0),
                    linear_color_stop(theme.rubric, 1.0),
                ))
            })
            .active(move |s| s.bg(foot).shadow(vec![]))
            .child(
                div()
                    .absolute()
                    .inset(px(2.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(theme.on_rubric().opacity(0.24)),
            )
    }

    /// Everything else: a slip of paper, slightly raised.
    fn quiet_look(self, theme: Theme) -> Self {
        let (top, foot) = if theme.mode == ThemeMode::Dark {
            (theme.bg_surface_hover, theme.bg_surface)
        } else {
            (gpui::white().opacity(0.85).blend(theme.bg_surface.opacity(0.4)), theme.bg_surface)
        };
        self.bg(linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(foot, 1.0)))
            .border_1()
            .border_color(theme.border)
            .shadow(vec![button_shadow(gpui::black().opacity(0.09), 1.0, 3.0)])
            .font_family(DISPLAY_FONT)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_primary)
            .cursor_pointer()
            .hover(move |s| s.border_color(theme.rubric.opacity(0.55)).text_color(theme.rubric))
            .active(move |s| s.bg(theme.bg_surface_hover).shadow(vec![]))
    }
}

impl<E: Styled + StatefulInteractiveElement + ParentElement> ButtonLook for E {}

fn button_shadow(color: Hsla, drop: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.0), px(drop)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// The one important action on a screen.
pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(if layout.phone { px(50.0) } else { px(40.0) })
        .px(px(22.0))
        .flex_shrink_0()
        .rounded(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(if layout.phone { px(18.0) } else { px(16.0) })
        .primary_look(theme)
        .child(label.into())
}

pub fn quiet_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    layout: Layout,
    theme: Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(if layout.phone { px(44.0) } else { px(34.0) })
        .px(px(14.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(layout.ui_text() + px(1.0))
        .quiet_look(theme)
        .child(label.into())
}

/// A row of mutually exclusive choices.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, SharedString)],
    selected: T,
    layout: Layout,
    theme: Theme,
    cx: &mut Context<BibleApp>,
    on_select: impl Fn(&mut BibleApp, T, &mut Context<BibleApp>) + Clone + 'static,
) -> Div {
    div()
        .w_full()
        .p(px(3.0))
        .rounded(px(10.0))
        .bg(theme.bg_accent_soft)
        .flex()
        .children(options.iter().enumerate().map(|(i, (value, label))| {
            let (value, active) = (*value, *value == selected);
            let on_select = on_select.clone();
            div()
                .id((id, i))
                .flex_1()
                .h(if layout.phone { px(44.0) } else { px(28.0) })
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(layout.small_text())
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if active { theme.text_primary } else { theme.text_secondary })
                .when(active, |d| d.bg(theme.bg_surface))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| on_select(app, value, cx)))
                .child(label.clone())
        }))
}

/// On/off switch. Attach the click handler to the row around it.
pub fn switch(on: bool, theme: Theme) -> impl IntoElement {
    div()
        .w(px(38.0))
        .h(px(22.0))
        .flex_shrink_0()
        .p(px(2.0))
        .rounded_full()
        .flex()
        .when(on, |d| d.justify_end().bg(theme.rubric))
        .when(!on, |d| d.bg(theme.text_muted.opacity(0.45)))
        .child(div().size(px(18.0)).rounded_full().bg(theme.bg_surface))
}

/// − value + for small numbers.
pub fn stepper(
    id: &'static str,
    value: SharedString,
    layout: Layout,
    theme: Theme,
    cx: &mut Context<BibleApp>,
    on_step: impl Fn(&mut BibleApp, i32, &mut Context<BibleApp>) + Clone + 'static,
) -> impl IntoElement {
    let button = |glyph, label, step: i32, cx: &mut Context<BibleApp>| {
        let on_step = on_step.clone();
        icon_button((id, (step + 1) as usize), glyph, label, false, layout, theme)
            .border_1()
            .border_color(theme.border)
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| on_step(app, step, cx)))
    };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(6.0))
        .child(button(Icon::Minus, "Less", -1, cx))
        .child(
            div()
                .min_w(px(52.0))
                .text_center()
                .text_size(layout.ui_text())
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_primary)
                .child(value),
        )
        .child(button(Icon::Plus, "More", 1, cx))
}

pub fn section_label(text: impl Into<SharedString>, layout: Layout, theme: Theme) -> Div {
    div()
        .text_size(layout.small_text())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .child(text.into())
}

pub fn heading(text: impl Into<SharedString>, size: f32, theme: Theme) -> Div {
    div()
        .font_family(DISPLAY_FONT)
        .text_size(px(size))
        .line_height(px(size * 1.25))
        .text_color(theme.text_primary)
        .child(text.into())
}

// ---------------------------------------------------------------------------
// Sheets
// ---------------------------------------------------------------------------

/// Something laid over the page: a card in the middle of a desktop window, a
/// sheet rising from the bottom edge on a phone. The caller scrolls `body`.
pub struct Sheet {
    pub id: &'static str,
    pub title: SharedString,
    pub width: f32,
    /// Fills the available height, for long lists.
    pub tall: bool,
    /// Shown at the left of the title bar, such as a back button.
    pub leading: Option<AnyElement>,
}

impl Sheet {
    pub fn render(
        self,
        body: impl IntoElement,
        layout: Layout,
        theme: Theme,
        cx: &mut Context<BibleApp>,
    ) -> AnyElement {
        let phone = layout.phone;
        let top_gap = f32::from(layout.insets.top) + if layout.short() { 5.0 } else if phone { 28.0 } else { 56.0 };
        let keyboard = f32::from(layout.insets.bottom);
        let room = layout.height - top_gap - if phone { 0.0 } else { 56.0 };

        let header = div()
            .w_full()
            .flex_shrink_0()
            .pl(px(if phone { 20.0 } else { 22.0 }))
            .pr(px(if phone { 10.0 } else { 12.0 }))
            .pt(px(if layout.short() { 4.0 } else if phone { 10.0 } else { 12.0 }))
            .pb(px(if layout.short() { 4.0 } else { 8.0 }))
            .flex()
            .items_center()
            .gap(px(8.0))
            .when_some(self.leading, |d, leading| d.child(leading))
            .child(heading(self.title, if phone { 22.0 } else { 20.0 }, theme).flex_1().min_w_0())
            .child(
                icon_button("sheet-close", Icon::Close, "Close", false, layout, theme)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.close_overlay(window, cx);
                    })),
            );

        let card = div()
            .id(self.id)
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.bg_surface)
            .border_color(theme.border)
            .text_color(theme.text_primary)
            .map(|d| {
                if phone {
                    d.w_full().rounded_t(px(18.0)).border_t_1().pb(px(keyboard))
                } else {
                    d.w(px(self.width)).rounded(px(14.0)).border_1().shadow_lg()
                }
            })
            .map(|d| if self.tall { d.h(px(room)) } else { d.max_h(px(room)) })
            .child(header)
            .child(body)
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(if phone { 240 } else { 160 }))
                    .with_easing(ease_out_quint()),
                move |card, t| {
                    let offset = (1.0 - t) * if phone { 90.0 } else { 10.0 };
                    if phone { card.mb(px(-offset)) } else { card.mt(px(offset)).opacity(t) }
                },
            );

        div()
            .id("sheet-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .map(|d| if phone { d.justify_end() } else { d.pt(px(top_gap)) })
            .bg(hsla(0.08, 0.3, 0.05, 0.42))
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.close_overlay(window, cx)))
            .child(card)
            .into_any_element()
    }
}

/// Wraps a click handler so the row it sits in does not react as well.
pub fn contained(
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        f(window, cx);
    }
}
