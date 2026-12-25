pub mod activity;
pub mod animation;
pub mod app;
pub mod chrome;
pub mod commentary_panel;
pub mod flow;
pub mod kit;
pub mod memorize_session;
pub mod memorize_view;
pub mod ornaments;
pub mod pager;
pub mod paintings;
pub mod panels;
pub mod places;
pub mod prayer_library;
pub mod reader;
pub mod reminders;
pub mod settings;
pub mod search;
pub mod share;
pub mod sheets;
pub mod sidebar;
pub mod study_panels;
pub mod text_input;
pub mod verse_card;
#[cfg(test)]
mod places_tests;
#[cfg(test)]
mod vespers_tests;
pub mod vespers_view;

pub use app::BibleApp;
