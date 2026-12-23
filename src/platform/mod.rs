//! Thin seam between Vesper and the machine it runs on.
//!
//! Native builds talk to the real file system and use blocking HTTP on a
//! background thread. The web build has neither, so it gets an in-memory file
//! tree (user data mirrored to `localStorage`) and async `fetch`. Everything
//! above this module is identical on every platform.

pub mod fs;
pub mod http;

use std::path::PathBuf;

pub use web_time as time;

/// Whether this build runs in a browser.
pub const IS_WEB: bool = cfg!(target_family = "wasm");

/// Per-user data directory (virtual on the web).
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(not(target_family = "wasm"))]
    {
        dirs::data_dir()
    }
    #[cfg(target_family = "wasm")]
    {
        Some(PathBuf::from("/data"))
    }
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
