//! Browser entry point.

use crate::platform::http::fetch_bytes;
use futures::future::join_all;
use std::borrow::Cow;
use wasm_bindgen::prelude::*;

/// Faces needed for the first frame.
const FIRST_FONTS: &[&str] = &[
    "EBGaramond-400",
    "EBGaramond-600",
    "EBGaramond-700",
    "IBMPlexSans-400",
    "IBMPlexSans-500",
    "IBMPlexSans-600",
];

/// Alternative reading faces, loaded once the page is up.
const LATER_FONTS: &[&str] = &[
    "LibreBaskerville-400",
    "LibreBaskerville-700",
    "CormorantGaramond-400",
    "CormorantGaramond-700",
    "Gelasio-400",
    "Gelasio-700",
];

async fn load_fonts(names: &[&str]) -> Vec<Cow<'static, [u8]>> {
    join_all(names.iter().map(|name| async move {
        fetch_bytes(&format!("fonts/{name}.ttf")).await
    }))
    .await
    .into_iter()
    .filter_map(|font| match font {
        Ok(bytes) => Some(Cow::Owned(bytes)),
        Err(err) => {
            log::warn!("{err}");
            None
        }
    })
    .collect()
}

#[wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    wasm_bindgen_futures::spawn_local(async {
        let first = load_fonts(FIRST_FONTS).await;
        gpui_platform::single_threaded_web().run(move |cx| {
            if let Err(err) = cx.text_system().add_fonts(first) {
                log::error!("could not install fonts: {err:#}");
            }
            crate::script_fonts::install(cx);
            crate::window::open(cx);
            announce_ready();

            cx.spawn(async move |cx| {
                let later = load_fonts(LATER_FONTS).await;
                cx.update(|cx| {
                    if cx.text_system().add_fonts(later).is_ok() {
                        cx.refresh_windows();
                    }
                });
            })
            .detach();
        });
    });
}

/// Lets the page fade out its loading screen.
fn announce_ready() {
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute("data-ready", "");
    }
}

/// Tells the next visit's loading screen which paper colour to start with.
pub fn remember_paper(dark: bool) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item("vesper-paper", if dark { "dark" } else { "light" });
    }
}
