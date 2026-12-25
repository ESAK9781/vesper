//! Thin seam between Vesper and the machine it runs on.
//!
//! Native builds talk to the real file system and use blocking HTTP on a
//! background thread. The web build has neither, so it gets an in-memory file
//! tree (user data mirrored to `localStorage`) and async `fetch`. Everything
//! above this module is identical on every platform.

pub mod fs;
pub mod http;
pub mod reminders;
pub mod share;
pub mod updates;

use std::path::PathBuf;

pub use web_time as time;

/// Whether this build runs in a browser.
pub const IS_WEB: bool = cfg!(target_family = "wasm");

/// Per-user data directory (virtual on the web): Application Support on macOS,
/// `%LOCALAPPDATA%` on Windows (downloaded texts should not roam), and
/// `$XDG_DATA_HOME` on Linux. `VESPER_DATA_DIR` points it
/// elsewhere, so that tests and screenshots never touch the reader's own data.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        // One for each test, as one of them erases it.
        let test = std::thread::current().id();
        Some(std::env::temp_dir().join(format!("vesper-test-{}-{test:?}", process_id())))
    }
    #[cfg(not(any(test, target_family = "wasm")))]
    {
        std::env::var_os("VESPER_DATA_DIR")
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir)
    }
    #[cfg(target_family = "wasm")]
    {
        Some(PathBuf::from("/data"))
    }
}

/// Where Vesper keeps everything it saves, and nothing else is.
pub fn own_dir() -> PathBuf {
    data_dir().unwrap_or_else(temp_dir).join("bible-app")
}

/// Scratch directory used when no data directory exists.
pub fn temp_dir() -> PathBuf {
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::temp_dir()
    }
    #[cfg(target_family = "wasm")]
    {
        PathBuf::from("/tmp")
    }
}

/// Distinguishes temporary files written by concurrent instances.
pub fn process_id() -> u32 {
    #[cfg(not(target_family = "wasm"))]
    {
        std::process::id()
    }
    #[cfg(target_family = "wasm")]
    {
        0
    }
}

/// A short buzz, on devices that can: phones, through the browser.
pub fn vibrate(_time: std::time::Duration) {
    #[cfg(target_family = "wasm")]
    if let Some(window) = web_sys::window() {
        use wasm_bindgen::{JsCast, JsValue};
        let navigator = window.navigator();
        // Not every browser has it.
        if let Ok(vibrate) = js_sys::Reflect::get(&navigator, &"vibrate".into())
            && let Some(vibrate) = vibrate.dyn_ref::<js_sys::Function>()
        {
            let _ = vibrate.call1(&navigator, &JsValue::from(_time.as_millis() as u32));
        }
    }
}

/// Whether the reader has asked the system for less movement. Linux has no
/// common setting for it.
pub fn reduced_motion() -> bool {
    #[cfg(target_family = "wasm")]
    {
        web_sys::window()
            .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten())
            .is_some_and(|query| query.matches())
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CStr, c_char, c_void};
        #[link(name = "objc")]
        unsafe extern "C" {
            fn objc_getClass(name: *const c_char) -> *mut c_void;
            fn sel_registerName(name: *const c_char) -> *mut c_void;
            fn objc_msgSend();
        }
        type Get = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
        type Ask = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;
        let selector = |name: &CStr| unsafe { sel_registerName(name.as_ptr()) };
        // [[NSWorkspace sharedWorkspace] accessibilityDisplayShouldReduceMotion]
        unsafe {
            let send = objc_msgSend as unsafe extern "C" fn();
            let get = std::mem::transmute::<unsafe extern "C" fn(), Get>(send);
            let ask = std::mem::transmute::<unsafe extern "C" fn(), Ask>(send);
            let class = objc_getClass(c"NSWorkspace".as_ptr());
            if class.is_null() {
                return false;
            }
            let workspace = get(class, selector(c"sharedWorkspace"));
            !workspace.is_null()
                && ask(workspace, selector(c"accessibilityDisplayShouldReduceMotion"))
        }
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, notify: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut animated: i32 = 1;
        let known = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0)
        };
        known != 0 && animated == 0
    }
    #[cfg(not(any(target_family = "wasm", target_os = "macos", windows)))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_can_be_asked_about_motion() {
        // Whatever the answer, it is the same twice.
        assert_eq!(super::reduced_motion(), super::reduced_motion());
    }
}
