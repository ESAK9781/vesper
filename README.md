<img src="assets/logo.svg" width="64" height="64" alt="Vesper">

# Vesper

Practice with the sword of the Spirit. Vesper helps you make a habit of studying the Bible. It sets out a few minutes for each day: a verse, a psalm, a reading from your plan, a passage to learn by heart and a prayer. Read in over 1,500 translations, or in two languages at once, on pages set like an illuminated manuscript.

**[Open Vesper in your browser](https://vesper.elislab.dev/)** or [read about it](https://vesper.elislab.dev/about/).

## Install

| | |
| --- | --- |
| Mac (12 or later, Apple silicon and Intel) | [Vesper.dmg](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper.dmg) |
| Windows | [Vesper-windows-x64-setup.exe](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper-windows-x64-setup.exe) |
| Linux | [Vesper-linux-x86_64.AppImage](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper-linux-x86_64.AppImage) |
| iPhone and iPad | Open the web version in Safari, tap Share, then Add to Home Screen |
| Android (8 or later) | [Vesper.apk](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper.apk) |

Installed apps keep themselves up to date. On Android, Vesper offers the update and Android asks before installing it. Once you have allowed that, Android 12 and later let Vesper install updates by itself, a little after you leave it. You can also look for one in the settings, under Your data.

Everything is in every version, except that browsers may not read the Enduring Word commentary from its site; the apps can.

Vesper is not notarized by Apple, so macOS blocks it the first time. Try to open it once, then go to System Settings, Privacy & Security, and choose Open Anyway. The Windows installer is not signed with a paid certificate either: if SmartScreen stops it, choose More info, then Run anyway.

## Build it

It is one Rust program, drawn with [GPUI](https://crates.io/crates/gpui) on every platform.

```sh
cargo run --release        # the desktop app
scripts/dev.sh             # a debug build with notes of its own; --fresh starts them over
cargo test
scripts/build_web.sh dist  # the web app at dist/, the website at dist/about/
VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- pictures
```

The web build needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` at the version in `Cargo.lock`. The last command draws every main screen in a hidden window, at desktop and phone size.

Pushing to `main` publishes the web app and the website.

`node scripts/test_web.mjs dist` tries the web build in Chromium and WebKit; it needs `playwright-core`.

### Android

The Android app in `android/` is the web build in a WebView, with a small bridge (`bridge.js`, `MainActivity.kt`) for downloads, which it keeps in files, and for reminders. `scripts/build_android.sh` builds `dist-android/Vesper-unsigned.apk`. It needs what the web build needs, a JDK (17 or later) and `ANDROID_HOME`. To get an installable `Vesper.apk`, also set `ANDROID_KEYSTORE` and `ANDROID_KEYSTORE_PASSWORD_FILE`. For a test build with a throwaway key, run `android/gradlew -p android installDebug` afterwards.

## Credits

Scripture comes from the [Free Use Bible API](https://bible.helloao.org/). The paintings behind the daily verse are [CC0 images from the Cleveland Museum of Art](assets/paintings/README.md).

## Release a new version

[AGENTS.md](AGENTS.md) has the steps. In short: raise the version, rehearse the release on a branch, then tag the same commit, and `.github/workflows/release.yml` signs and publishes what the rehearsal built. Installed copies update themselves.

Updates are signed with the `UPDATE_SIGNING_KEY` secret. The Android app is signed with its own key, the `ANDROID_KEYSTORE_BASE64` and `ANDROID_KEYSTORE_PASSWORD` secrets. Keep backups of both keys: without them, no installed copy can be updated again.
