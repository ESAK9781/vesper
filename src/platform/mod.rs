//! Thin seam between Vesper and the machine it runs on.
//!
//! Native builds talk to the real file system and use blocking HTTP on a
//! background thread. The web build has neither, so it gets an in-memory file
//! tree (user data mirrored to `localStorage`) and async `fetch`. Everything
//! above this module is identical on every platform.

pub mod fs;
pub mod http;
pub mod reminders;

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
