//! What Windows and Linux need beyond what macOS provides: Vesper's own
//! typefaces and, on Linux, an icon and at times a title bar.

use gpui::{App, Bounds, Pixels, Size, px, size};
use std::borrow::Cow;

macro_rules! fonts {
    ($($name:literal),* $(,)?) => {
        [$(include_bytes!(concat!("../web/fonts/", $name, ".ttf")).as_slice()),*]
    };
}

/// The faces of `theme::ReaderFont`, and the interface face of Linux.
const FONTS: [&[u8]; 12] = fonts![
    "EBGaramond-400",
    "EBGaramond-600",
    "EBGaramond-700",
    "IBMPlexSans-400",
    "IBMPlexSans-500",
    "IBMPlexSans-600",
    "LibreBaskerville-400",
    "LibreBaskerville-700",
    "CormorantGaramond-400",
    "CormorantGaramond-700",
    "Gelasio-400",
    "Gelasio-700",
];

/// Call once, before the first window opens.
pub fn prepare(cx: &mut App) {
    // Without a console the reader never sees this, but a terminal shows why
    // there is no window, for instance because no graphics driver is usable.
    if log::set_logger(&Stderr).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let fonts = FONTS.into_iter().map(Cow::Borrowed).collect();
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        log::error!("could not install fonts: {err:#}");
    }
}

/// Where a window of `wanted` size opens: centred, and small enough that its
/// title bar and edges stay on the screen and clear of the taskbar.
pub fn opening_bounds(wanted: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    let Some(display) = cx.primary_display() else {
        return Bounds::centered(None, wanted, cx);
    };
    fit(wanted, display.visible_bounds())
}

fn fit(wanted: Size<Pixels>, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    // The system's title bar comes on top of the size asked for.
    let (side, title_bar) = (px(16.0), px(40.0));
    let fitted = size(
        wanted.width.min(screen.size.width - side * 2.0),
        wanted.height.min(screen.size.height - title_bar * 2.0),
    );
    Bounds::centered_at(screen.center(), fitted)
}

struct Stderr;

impl log::Log for Stderr {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        use std::io::Write;
        if self.enabled(record.metadata()) {
            // `eprintln!` would panic where there is no stderr.
            let _ = writeln!(std::io::stderr(), "{}: {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

#[cfg(target_os = "linux")]
pub use linux::{APP_ID, Frame, icon};

#[cfg(target_os = "linux")]
mod linux {
    use crate::ui::BibleApp;
    use gpui::{
        Context, CursorStyle, Decorations, Entity, Hsla, MouseButton, ResizeEdge, Window, div,
        prelude::*, px,
    };
    use std::sync::Arc;

    /// Also the name of the .desktop file, which is how a desktop finds the
    /// icon and title of a window.
    pub const APP_ID: &str = "io.github.esak9781.vesper";

    /// The window icon under X11. Wayland goes by [`APP_ID`].
    pub fn icon() -> Option<Arc<image::RgbaImage>> {
        let png = include_bytes!("../packaging/linux/vesper.png");
        Some(Arc::new(image::load_from_memory(png).ok()?.into_rgba8()))
    }

    /// Vesper inside a plain title bar and resizable edges, on desktops that
    /// expect apps to draw their own (GNOME on Wayland). Elsewhere it adds
    /// nothing.
    pub struct Frame {
        app: Entity<BibleApp>,
    }

    impl Frame {
        pub fn new(app: Entity<BibleApp>, cx: &mut Context<Self>) -> Self {
            // The bar follows the colours of the page.
            cx.observe(&app, |_, _, cx| cx.notify()).detach();
            Self { app }
        }
    }

    impl Render for Frame {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let frame = div().size_full().flex().flex_col();
            let Decorations::Client { tiling } = window.window_decorations() else {
                return frame.child(self.app.clone());
            };
            if window.is_fullscreen() {
                return frame.child(self.app.clone());
            }
            let theme = self.app.read(cx).state.theme;
            let controls = window.window_controls();
            let mark = theme.text_secondary;

            frame
                .relative()
                .bg(theme.bg_header)
                .when(!tiling.is_tiled(), |d| d.border_1().border_color(theme.border))
                .child(
                    div()
                        .h(px(34.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .bg(theme.bg_header)
                        .border_b_1()
                        .border_color(theme.border)
                        .on_mouse_down(MouseButton::Left, |event, window, _| {
                            if event.click_count == 2 {
                                window.zoom_window();
                            } else {
                                window.start_window_move();
                            }
                        })
                        .on_mouse_down(MouseButton::Right, |event, window, _| {
                            window.show_window_menu(event.position)
                        })
                        // As wide as the buttons, so the title is centred.
                        .child(div().w(px(108.0)))
                        .child(
                            div()
                                .flex_1()
                                .text_center()
                                .text_sm()
                                .text_color(mark)
                                .child("Vesper"),
                        )
                        .child(
                            div()
                                .w(px(108.0))
                                .flex()
                                .justify_end()
                                .when(controls.minimize, |d| {
                                    d.child(
                                        button("minimize", theme.bg_surface_hover)
                                            .child(div().w(px(10.0)).h(px(1.0)).bg(mark))
                                            .on_click(|_, window, _| window.minimize_window()),
                                    )
                                })
                                .when(controls.maximize, |d| {
                                    d.child(
                                        button("maximize", theme.bg_surface_hover)
                                            .child(
                                                div().size(px(10.0)).border_1().border_color(mark),
                                            )
                                            .on_click(|_, window, _| window.zoom_window()),
                                    )
                                })
                                .child(
                                    button("close", theme.bg_surface_hover)
                                        .text_color(mark)
                                        .child("×")
                                        .on_click(|_, window, _| window.remove_window()),
                                ),
                        ),
                )
                .child(div().flex_1().min_h_0().w_full().child(self.app.clone()))
                .when(!tiling.is_tiled(), |d| d.children(edges()))
        }
    }

    fn button(id: &'static str, hover: Hsla) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .size(px(28.0))
            .mr(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            // Not the start of moving the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// Invisible handles along the sides, then the corners on top of them.
    fn edges() -> impl Iterator<Item = gpui::Div> {
        let side = px(5.0);
        let corner = px(12.0);
        let handle = |edge, cursor| {
            div()
                .absolute()
                .occlude()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                })
        };
        use CursorStyle::*;
        [
            handle(ResizeEdge::Top, ResizeUpDown).top_0().left_0().w_full().h(side),
            handle(ResizeEdge::Bottom, ResizeUpDown).bottom_0().left_0().w_full().h(side),
            handle(ResizeEdge::Left, ResizeLeftRight).top_0().left_0().h_full().w(side),
            handle(ResizeEdge::Right, ResizeLeftRight).top_0().right_0().h_full().w(side),
            handle(ResizeEdge::TopLeft, ResizeUpLeftDownRight).top_0().left_0().size(corner),
            handle(ResizeEdge::TopRight, ResizeUpRightDownLeft).top_0().right_0().size(corner),
            handle(ResizeEdge::BottomLeft, ResizeUpRightDownLeft).bottom_0().left_0().size(corner),
            handle(ResizeEdge::BottomRight, ResizeUpLeftDownRight).bottom_0().right_0().size(corner),
        ]
        .into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn opens_on_the_screen_with_its_title_bar() {
        let wanted = size(px(1120.0), px(760.0));
        // 1080p at 150 %, with a taskbar.
        let small = Bounds::new(point(px(0.0), px(0.0)), size(px(1280.0), px(672.0)));
        let bounds = fit(wanted, small);
        assert_eq!(bounds.size, size(px(1120.0), px(592.0)));
        assert_eq!(bounds.origin, point(px(80.0), px(40.0)));

        let large = Bounds::new(point(px(0.0), px(0.0)), size(px(2560.0), px(1400.0)));
        assert_eq!(fit(wanted, large).size, wanted);
    }
}
