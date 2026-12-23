pub mod bible_api;
pub mod commentary;
pub mod data;
pub mod memorize;
pub mod models;
pub mod parallel;
pub mod platform;
pub mod prefs;
pub mod state;
pub mod study;
pub mod theme;
pub mod ui;
pub mod vespers;
#[cfg(target_os = "macos")]
pub mod update;
#[cfg(target_family = "wasm")]
mod web;
pub mod window;
