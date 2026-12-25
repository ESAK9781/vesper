//! Notifications while Vesper is closed. Only the Android app can send them:
//! a web page would need a server to wake it, and Vesper has none. The app puts
//! the functions used here into the page; see `bridge.js`.

use serde::Deserialize;

/// How this copy of Vesper can remind the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// On a computer, where nothing is said about it.
    None,
    /// In a browser, which cannot either, but may be on a phone.
    Browser,
    App,
}

/// What Android lets Vesper do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Access {
    pub allowed: bool,
    /// Kinds of reminder that were turned off in the phone's settings.
    pub blocked: Vec<String>,
    /// The phone shows 21:00 rather than 9:00 pm.
    pub clock24: bool,
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use super::{Access, Delivery};

    pub fn delivery() -> Delivery {
        Delivery::None
    }
    pub fn hand_over(_: &str) {}
    pub fn open_phone_settings() {}
    pub async fn access(_: bool) -> Option<Access> {
        None
    }
    pub async fn pick_time(_: u16) -> Option<u16> {
        None
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::{Access, Delivery};
    use js_sys::{Function, Promise, Reflect, Uint8Array};
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    pub(in crate::platform) fn host(name: &str) -> Option<Function> {
        Reflect::get(&web_sys::window()?.into(), &name.into()).ok()?.dyn_into().ok()
    }

    /// Asks the app something and waits for its answer.
    pub(in crate::platform) async fn ask(name: &str, what: JsValue) -> Option<Vec<u8>> {
        answered(host(name)?.call1(&JsValue::NULL, &what).ok()?).await
    }

    /// What a promise of the page's comes to.
    pub(in crate::platform) async fn answered(promise: JsValue) -> Option<Vec<u8>> {
        let promise: Promise = promise.dyn_into().ok()?;
        let answer = JsFuture::from(promise).await.ok()?;
        Some(Uint8Array::new(&Reflect::get(&answer, &"body".into()).ok()?).to_vec())
    }

    pub fn delivery() -> Delivery {
        if host("vesperReminders").is_some() { Delivery::App } else { Delivery::Browser }
    }

    /// Gives the app a new schedule, which replaces the one before.
    pub fn hand_over(json: &str) {
        if let Some(give) = host("vesperReminders") {
            let _ = give.call1(&JsValue::NULL, &json.into());
        }
    }

    pub fn open_phone_settings() {
        if let Some(open) = host("vesperNotificationSettings") {
            let _ = open.call0(&JsValue::NULL);
        }
    }

    /// Whether notifications may be sent, after asking the reader if `asking`.
    pub async fn access(asking: bool) -> Option<Access> {
        serde_json::from_slice(&ask("vesperNotifications", asking.into()).await?).ok()
    }

    /// Android's own clock to choose a time with. `None` if it was left as it is.
    pub async fn pick_time(minutes: u16) -> Option<u16> {
        String::from_utf8(ask("vesperPickTime", minutes.into()).await?).ok()?.parse().ok()
    }
}

#[cfg(target_family = "wasm")]
pub(super) use imp::{answered, ask, host};
pub use imp::{access, delivery, hand_over, open_phone_settings, pick_time};
