#[cfg(not(target_family = "wasm"))]
fn main() {
    // The updater runs this to prove a downloaded build starts on this Mac.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx| {
            #[cfg(target_os = "macos")]
            bible_app::update::start(cx);
            bible_app::window::open(cx);
        });
}

// The browser starts the library directly; see `src/web.rs`.
#[cfg(target_family = "wasm")]
fn main() {}
