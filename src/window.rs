//! Opens Vesper's single window, on the desktop or on a browser canvas.

use crate::ui::BibleApp;
use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

pub fn open(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1120.0), px(760.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.0), px(480.0))),
        titlebar: Some(TitlebarOptions {
            title: Some("Vesper".into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        ..Default::default()
    };

    let opening = cx.open_window(options, |window, cx| {
        let app = cx.new(|cx| BibleApp::new(window, cx));
        let fh = app.read(cx).focus_handle();
        window.focus(&fh, cx);
        app
    });
    cx.spawn(async move |cx| {
        if let Err(err) = opening.await {
            log::error!("failed to open main window: {err:?}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    cx.activate(true);
}
