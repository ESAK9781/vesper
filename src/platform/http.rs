//! HTTP GET for text documents.
//!
//! Loading code is written as blocking calls. On native those run on a
//! background thread. A browser cannot block, so web callers first `await`
//! [`fetch_text`] to put the document in the cache, after which the same
//! blocking code finds it locally.

use anyhow::Result;

/// Blocking client (native only; always fails on the web).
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
        use anyhow::{Context, anyhow};
        use std::io::Read;
        /// Well above the largest whole translation.
        const LIMIT: u64 = 64 * 1024 * 1024;
        let mut body = String::new();
        self.inner
            .get(url)
            .call()
            .map_err(|e| anyhow!("GET {url} failed: {e}"))?
            .into_reader()
            .take(LIMIT)
            .read_to_string(&mut body)
            .with_context(|| format!("reading body of {url}"))?;
        Ok(body)
    }

    #[cfg(target_family = "wasm")]
    pub fn get_text(&self, _url: &str) -> Result<String> {
        Err(anyhow::anyhow!("not available offline yet"))
    }
}

impl Default for Agent {
    fn default() -> Self {
        Self::new()
    }
}

/// Fetches raw bytes in the browser.
#[cfg(target_family = "wasm")]
pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
    use anyhow::anyhow;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or_else(|| anyhow!("no browser window"))?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|_| anyhow!("no connection"))?
        .dyn_into()
        .map_err(|_| anyhow!("unexpected response from {url}"))?;
    if !response.ok() {
        return Err(anyhow!("GET {url} returned {}", response.status()));
    }
    let buffer = response
        .array_buffer()
        .map_err(|_| anyhow!("unreadable response from {url}"))?;
    let buffer = JsFuture::from(buffer)
        .await
        .map_err(|_| anyhow!("connection dropped while reading {url}"))?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

#[cfg(target_family = "wasm")]
pub async fn fetch_text(url: &str) -> Result<String> {
    Ok(String::from_utf8(fetch_bytes(url).await?)?)
}
