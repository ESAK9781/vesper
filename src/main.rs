// Release builds on Windows are not console programs. Debug builds stay ones,
// so that their messages can be read.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_family = "wasm"))]
fn main() {
    // The updater runs this to prove a downloaded build starts here.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx| {
            #[cfg(not(target_os = "macos"))]
            bible_app::desktop::prepare(cx);
            bible_app::update::start(cx);
            bible_app::window::open(cx);
        });
}

// The browser starts the library directly; see `src/web.rs`.
#[cfg(target_family = "wasm")]
fn main() {}
