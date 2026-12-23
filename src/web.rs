//! Browser entry point.

use crate::platform::http::fetch_bytes;
use futures::future::join_all;
use std::borrow::Cow;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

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
            answer_back_button(cx);
            answer_reminders(cx);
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

/// Lets the Android app open what a notification is about, and say when it
/// comes to the front or leaves it.
fn answer_reminders(cx: &gpui::App) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let with_app = |cx: &gpui::App, act: fn(&mut crate::ui::BibleApp, JsValue, &mut gpui::Window, &mut gpui::Context<crate::ui::BibleApp>)| {
        let cx = cx.to_async();
        Closure::<dyn Fn(JsValue)>::new(move |what: JsValue| {
            cx.update(|cx| {
                let vesper = cx.windows().iter().find_map(|w| w.downcast::<crate::ui::BibleApp>());
                if let Some(vesper) = vesper {
                    let _ = vesper.update(cx, |app, window, cx| act(app, what, window, cx));
                }
            });
        })
    };
    let open = with_app(cx, |app, target, window, cx| {
        app.open_reminder(&target.as_string().unwrap_or_default(), window, cx);
    });
    let attend = with_app(cx, |app, in_front, _, cx| app.attend(in_front.is_truthy(), cx));
    for (name, answer) in [("vesperOpen", open), ("vesperAttend", attend)] {
        let _ = js_sys::Reflect::set(&window, &name.into(), answer.as_ref());
        answer.forget();
    }
    // What was tapped to start Vesper is waiting until now.
    if let Ok(ready) = js_sys::Reflect::get(&window, &"vesperReady".into())
        && let Some(ready) = ready.dyn_ref::<js_sys::Function>()
    {
        let _ = ready.call0(&JsValue::NULL);
    }
}

/// Lets the Android app ask Vesper to close or leave something. The answer is
/// whether there was anything.
fn answer_back_button(cx: &gpui::App) {
    let cx = cx.to_async();
    let back = Closure::<dyn Fn() -> bool>::new(move || {
        cx.update(|cx| {
            cx.windows()
                .iter()
                .find_map(|window| window.downcast::<crate::ui::BibleApp>())
                .and_then(|window| window.update(cx, |app, window, cx| app.go_back(window, cx)).ok())
                .unwrap_or(false)
        })
    });
    if let Some(window) = web_sys::window() {
        let _ = js_sys::Reflect::set(&window, &"vesperBack".into(), back.as_ref());
    }
    back.forget();
}

/// Tells the next visit's loading screen which paper colour to start with, and
/// the Android app what to draw around the page.
pub fn remember_paper(dark: bool) {
    let name = if dark { "dark" } else { "light" };
    if let Some(window) = web_sys::window()
        && let Ok(paper) = js_sys::Reflect::get(&window, &"vesperPaper".into())
        && let Some(paper) = paper.dyn_ref::<js_sys::Function>()
    {
        let _ = paper.call1(&JsValue::NULL, &name.into());
    }
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item("vesper-paper", name);
    }
}

/// Removes what is kept outside the file tree, which is the paper colour and
/// the texts saved by `sw.js`, then loads the page afresh. The app itself stays
/// saved, so this works offline as well.
pub async fn start_over() {
    let Some(window) = web_sys::window() else {
        return;
    };
    crate::platform::http::forget_downloads().await;
    if let Ok(caches) = window.caches()
        && let Ok(names) = JsFuture::from(caches.keys()).await
    {
        for name in js_sys::Array::from(&names).iter().filter_map(|n| n.as_string()) {
            if name.starts_with("vesper-texts-") {
                let _ = JsFuture::from(caches.delete(&name)).await;
            }
        }
    }
    if let Ok(Some(storage)) = window.local_storage() {
        let _ = storage.remove_item("vesper-paper");
        // Other open tabs hear of this change and reload; see `index.html`.
        let _ = storage.set_item("vesper-erased", "");
        let _ = storage.remove_item("vesper-erased");
    }
    let _ = window.location().reload();
}
