pub mod bible_api;
pub mod commentary;
pub mod data;
#[cfg(not(any(target_os = "macos", target_family = "wasm")))]
pub mod desktop;
pub mod memorize;
pub mod models;
pub mod pace;
pub mod parallel;
pub mod platform;
pub mod prefs;
pub mod reminders;
pub mod state;
pub mod study;
pub mod theme;
pub mod ui;
pub mod usage;
pub mod vespers;
#[cfg(not(target_family = "wasm"))]
pub mod update;
#[cfg(any(target_family = "wasm", test))]
#[cfg_attr(test, allow(dead_code))]
mod script_fonts;
#[cfg(target_family = "wasm")]
mod web;
pub mod window;
