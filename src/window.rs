//! Opens Vesper's single window, on the desktop or on a browser canvas.

use crate::ui::BibleApp;
use gpui::{App, AppContext, TitlebarOptions, WindowBounds, WindowOptions, px, size};

pub fn open(cx: &mut App) {
    cx.set_reduce_motion(crate::platform::reduced_motion());
    let wanted = size(px(1120.0), px(760.0));
    #[cfg(any(target_os = "macos", target_family = "wasm"))]
    let bounds = gpui::Bounds::centered(None, wanted, cx);
    #[cfg(not(any(target_os = "macos", target_family = "wasm")))]
    let bounds = crate::desktop::opening_bounds(wanted, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(360.0), px(480.0))),
        titlebar: Some(TitlebarOptions {
            title: Some("Vesper".into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        #[cfg(target_os = "linux")]
        app_id: Some(crate::desktop::APP_ID.into()),
        #[cfg(target_os = "linux")]
        icon: crate::desktop::icon(),
        ..Default::default()
    };

    let opening = cx.open_window(options, |window, cx| {
        let app = cx.new(|cx| BibleApp::new(window, cx));
        let fh = app.read(cx).focus_handle();
        window.focus(&fh, cx);
        // Some Wayland desktops leave the title bar to the app.
        #[cfg(target_os = "linux")]
        let app = cx.new(|cx| crate::desktop::Frame::new(app, cx));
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
