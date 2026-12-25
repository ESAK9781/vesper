//! HTTP GET for text documents.
//!
//! Loading code is written as blocking calls. On native those run on a
//! background thread. A browser cannot block, so web callers first `await`
//! [`fetch_text`] to put the document in the cache, after which the same
//! blocking code finds it locally.
//!
//! A page may only read another site that allows it. The Android app therefore
//! gives the page a `vesperFetch`, which fetches natively and keeps the texts
//! on the device; see `android/app/src/main/assets/bridge.js`.

use anyhow::Result;

/// Why a document could not be had. Found with `err.downcast_ref()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered that there is no such document.
    NotFound,
    /// No connection, or a server that does not answer properly.
    Unreachable,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotFound => "there is no such document",
            Self::Unreachable => "it could not be reached",
        })
    }
}

impl std::error::Error for FetchError {}

fn error_for_status(status: u16) -> FetchError {
    if matches!(status, 404 | 410) { FetchError::NotFound } else { FetchError::Unreachable }
}

/// Whether every site can be read. In a browser only those that allow it can.
pub fn reads_any_site() -> bool {
    #[cfg(target_family = "wasm")]
    {
        web::native_fetch().is_some()
    }
    #[cfg(not(target_family = "wasm"))]
    {
        true
    }
}

/// Blocking client (native only; on the web it reports why [`fetch_text`] failed).
#[derive(Clone, Debug)]
pub struct Agent {
    #[cfg(not(target_family = "wasm"))]
    inner: ureq::Agent,
}

impl Agent {
    #[cfg(not(target_family = "wasm"))]
    pub fn new() -> Self {
        Self {
            inner: ureq::AgentBuilder::new()
                .timeout_connect(std::time::Duration::from_secs(8))
                .timeout(std::time::Duration::from_secs(30))
                .user_agent(concat!("Vesper/", env!("CARGO_PKG_VERSION")))
                .build(),
        }
    }

    #[cfg(target_family = "wasm")]
    pub fn new() -> Self {
        Self {}
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn get_text(&self, url: &str) -> Result<String> {
        use anyhow::Context;
        String::from_utf8(self.get_bytes(url)?).with_context(|| format!("{url} is not text"))
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        use anyhow::Context;
        use std::io::Read;
        /// Well above the largest whole translation.
        const LIMIT: u64 = 64 * 1024 * 1024;
        let mut body = Vec::new();
        self.inner
            .get(url)
            .call()
            .map_err(|err| {
                let kind = match &err {
                    ureq::Error::Status(status, _) => error_for_status(*status),
                    ureq::Error::Transport(_) => FetchError::Unreachable,
                };
                anyhow::Error::new(kind).context(format!("GET {url} failed: {err}"))
            })?
            .into_reader()
            .take(LIMIT)
            .read_to_end(&mut body)
            .map_err(|err| anyhow::Error::new(FetchError::Unreachable).context(err))
            .with_context(|| format!("reading body of {url}"))?;
        Ok(body)
    }

    #[cfg(target_family = "wasm")]
    pub fn get_text(&self, url: &str) -> Result<String> {
        Err(web::last_failure(url).into())
    }
}

impl Default for Agent {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_family = "wasm")]
pub use web::{fetch_bytes, fetch_text, forget_downloads};

#[cfg(target_family = "wasm")]
mod web {
    use super::{FetchError, error_for_status};
    use anyhow::{Result, anyhow};
    use js_sys::{Function, Promise, Reflect, Uint8Array};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    const RETRY_AFTER_MS: i32 = 800;

    thread_local! {
        static FAILURES: RefCell<HashMap<String, FetchError>> = RefCell::default();
    }

    pub(super) fn last_failure(url: &str) -> FetchError {
        FAILURES.with_borrow(|f| f.get(url).copied()).unwrap_or(FetchError::Unreachable)
    }

    /// A function that the app around the page has put there.
    fn host_function(name: &str) -> Option<Function> {
        Reflect::get(&web_sys::window()?.into(), &name.into()).ok()?.dyn_into().ok()
    }

    pub(super) fn native_fetch() -> Option<Function> {
        host_function("vesperFetch")
    }

    fn unreachable(url: &str) -> anyhow::Error {
        anyhow::Error::new(FetchError::Unreachable).context(format!("could not read {url}"))
    }

    /// Fetches raw bytes. Relative addresses are files of the app itself.
    pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
        let native = native_fetch().filter(|_| url.contains("://"));
        let (status, body) = match native {
            Some(fetch) => native_get(&fetch, url).await,
            None => browser_get(url).await,
        }
        .map_err(|err| {
            log::warn!("GET {url}: {err:?}");
            unreachable(url)
        })?;
        if !(200..300).contains(&status) {
            return Err(anyhow::Error::new(error_for_status(status))
                .context(format!("GET {url} returned {status}")));
        }
        Ok(Uint8Array::new(&body).to_vec())
    }

    async fn browser_get(url: &str) -> Result<(u16, JsValue), JsValue> {
        let window = web_sys::window().ok_or("no browser window")?;
        let response: web_sys::Response =
            JsFuture::from(window.fetch_with_str(url)).await?.dyn_into()?;
        let body = JsFuture::from(response.array_buffer()?).await?;
        Ok((response.status(), body))
    }

    async fn native_get(fetch: &Function, url: &str) -> Result<(u16, JsValue), JsValue> {
        let promise: Promise = fetch.call1(&JsValue::NULL, &url.into())?.dyn_into()?;
        let answer = JsFuture::from(promise).await?;
        let status = Reflect::get(&answer, &"status".into())?.as_f64().unwrap_or(0.0) as u16;
        Ok((status, Reflect::get(&answer, &"body".into())?))
    }

    /// Fetches a document, trying once more if the connection falters.
    pub async fn fetch_text(url: &str) -> Result<String> {
        let mut result = fetch_bytes(url).await;
        if matches!(&result, Err(err) if err.downcast_ref() == Some(&FetchError::Unreachable)) {
            pause(RETRY_AFTER_MS).await;
            result = fetch_bytes(url).await;
        }
        match &result {
            Ok(_) => FAILURES.with_borrow_mut(|f| f.remove(url)),
            Err(err) => {
                let kind = err.downcast_ref().copied().unwrap_or(FetchError::Unreachable);
                FAILURES.with_borrow_mut(|f| f.insert(url.to_string(), kind))
            }
        };
        String::from_utf8(result?).map_err(|err| anyhow!("{url} is not text: {err}"))
    }

    async fn pause(ms: i32) {
        let promise = Promise::new(&mut |done, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
            }
        });
        let _ = JsFuture::from(promise).await;
    }

    /// Deletes the texts that the Android app keeps in files. Browsers have
    /// theirs in the service worker's cache instead.
    pub async fn forget_downloads() {
        if let Some(Ok(answer)) = host_function("vesperForget").map(|f| f.call0(&JsValue::NULL))
            && let Ok(promise) = answer.dyn_into::<Promise>()
        {
            let _ = JsFuture::from(promise).await;
        }
    }
}
