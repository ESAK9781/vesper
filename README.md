<img src="assets/logo.svg" width="64" height="64" alt="Vesper">

# Vesper

Practice with the sword of the Spirit. Vesper helps you make a habit of studying the Bible: it sets out a few minutes each day: a verse, a psalm, a reading from your plan, a passage to learn by heart and a prayer. Read in over 1,500 translations, or in two languages at once, on pages set like an illuminated manuscript.

**[Open Vesper in your browser](https://vesper.elislab.dev/)** or [read about it](https://vesper.elislab.dev/about/).

## Install

| | |
| --- | --- |
| Mac (12 or later, Apple silicon and Intel) | [Vesper.dmg](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper.dmg) |
| Windows | [Vesper-windows-x64-setup.exe](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper-windows-x64-setup.exe) |
| Linux | [Vesper-linux-x86_64.AppImage](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper-linux-x86_64.AppImage) |
| iPhone and iPad | Open the web version in Safari, tap Share, then Add to Home Screen |
| Android | Open the web version in Chrome, then Install app from the menu |

Installed apps keep themselves up to date.

Vesper is not notarized by Apple, so macOS blocks it the first time. Try to open it once, then go to System Settings, Privacy & Security, and choose Open Anyway. The Windows installer is not signed with a paid certificate either: if SmartScreen stops it, choose More info, then Run anyway.

## Build it

It is one Rust program, drawn with [GPUI](https://crates.io/crates/gpui) on every platform.

```sh
cargo run --release        # the desktop app
cargo test
scripts/build_web.sh dist  # the web app at dist/, the website at dist/about/
VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- pictures
```

The web build needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` at the version in `Cargo.lock`. The last command draws every main screen in a hidden window, at desktop and phone size.

Pushing to `main` publishes the web app and the website.

## Credits

Scripture comes from the [Free Use Bible API](https://bible.helloao.org/). The paintings behind the daily verse are [CC0 images from the Cleveland Museum of Art](assets/paintings/README.md).

## Release a new version

1. Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and commit.
2. Push a matching tag: `git tag v0.3.0 && git push origin v0.3.0`.

`.github/workflows/release.yml` tests, builds, signs and publishes it, and installed copies update themselves. The signing key is the `UPDATE_SIGNING_KEY` secret. Keep a backup: without it, no installed copy can be updated again.
