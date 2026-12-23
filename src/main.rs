#[cfg(not(target_family = "wasm"))]
fn main() {
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(bible_app::window::open);
}

// The browser starts the library directly; see `src/web.rs`.
#[cfg(target_family = "wasm")]
fn main() {}
