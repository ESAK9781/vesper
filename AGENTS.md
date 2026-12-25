# Working on Vesper

Vesper is a Bible app for reading, study, memorizing and daily prayer. It is one Rust program drawn with GPUI. It runs on Mac, Windows, Linux and the web, and Android wraps the web build. The crate is called `bible-app`.

Read [DESIGN.md](DESIGN.md) before changing anything a user sees. It also says where things are. [README.md](README.md) has the build commands.

Keep this file current. When a rule here turns out wrong, or you learn something the next agent would otherwise find out the hard way, change it in the same commit.

## Rules

- **Never publish anything broken.** A push to `main` puts the web app and the website live, and a `v*` tag updates every installed copy. Check first.
- **Never wait for a GitHub Mac.** They can stay queued for a long time. No job in CI or a release may use a `macos` runner; the Mac app is built on Linux.
- **Never build a release on someone's own computer.** GitHub builds releases. A build from a personal machine also carries its folder names, and so its user name, inside the program.
- **Never build the same release twice.** Rehearse it, then tag the same commit: the tag publishes the files the rehearsal made.
- **Never sit waiting on something slow** (CI, a long build) while other work is left. Run it in the background and carry on.
- **Never open windows on the user's screen** to test. Draw into a hidden window with `visual_verify`.
- **Never commit or print a signing key.** Losing or leaking one breaks updates for everybody.
- Vesper is public. Keep personal details out of code, commits and release notes.

## What Vesper is like

- Text comes first and tools stay out of sight. Clean, never busy.
- Rubric red is the only accent. The Jerusalem cross is plain red, without gold. Ornament is organic and dense, not geometric.
- Copy is short, plain English.
- Defaults: dark paper, the King James Version as the only translation, English prayers. Nothing is in the memorize deck, and no other translation or commentary is listed, until the user adds it.
- Look for typesetting faults whenever you touch the reader: stray line breaks, wrong indents, a verse number left at the end of a line.

## Checking a change

```sh
cargo test
VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- /tmp/pictures
scripts/build_web.sh dist && node scripts/test_web.mjs dist
```

- Always set `VESPER_DATA_DIR`, or you will be working in the user's own notes and progress.
- Look at the pictures, at desktop and at phone size. `VESPER_STEPS=vespers,office` draws only some of them (`share` has the ways to export); `VESPER_PAPER=light|sepia|dark` picks the paper.
- The browser test covers downloads and reading offline. It needs `playwright-core`. Set `CHROME_CHANNEL=chrome` to use an installed Chrome.
- When several worktrees need to run their own compiled binary simultaneously, isolate `CARGO_TARGET_DIR` (e.g., `/tmp/vesper-wt-<name>`) so binaries don't collide, but **never unset `RUSTC_WRAPPER` (`sccache`)**, which shares compiled GPUI dependencies across worktrees. Where cargo is set to one shared `build-dir`, that is not enough: two worktrees' `bible-app` libraries overwrite each other, and a test or example runs the other one's code. Set `CARGO_BUILD_BUILD_DIR` too then (such as `/tmp/vesper-wt-<name>/build`). Run `cargo check` before `cargo test` or `cargo run`.
- To imitate a phone in Chromium at a device scale factor above 1, delete `ResizeObserverEntry.prototype.devicePixelContentBoxSize` before the page loads. Otherwise everything is drawn too large and taps miss.

## Things that bite

- To try reminders in an emulator, take the clock to just before the time with `adb shell cmd alarm set-time <milliseconds>` (as root) and look at `adb shell dumpsys notification --noredact`. `cmd alarm set-timezone` changes the time zone.
- The web build is single threaded and cannot block. Await `BibleSource::ensure_*` first, then run the same code as the desktop.
- GPUI sets the cursor on the web page's body. Whatever a browser does to a "button" (a tap highlight, a long-press menu) it then does to the whole screen; `web/index.html` turns that off.
- A key that Vesper handles never reaches the browser. On the web, leave Ctrl+V alone: the text arrives in `paste`, and reading the clipboard gives nothing.
- Browsers may not read the Enduring Word commentary from its site, because the site does not allow it. The apps can. It is copyrighted: fetch it when asked for, never bundle it.
- An installed page on an iPhone with a home button lies under the status bar, and iOS may still report no room for it. `web/index.html` sets 20px there, through the element with which GPUI measures the safe area. After a new GPUI version, check that the rule still finds it.
- A browser shares only within a tap. The files have to be finished before it, and `navigator.share` called straight from the click handler, before any `await`.
- An exported text is drawn with Vesper's own fonts, not those of the system. A script that is not built in is fetched from the website, so a new one has to be in `web/fonts` and `script_fonts.rs`, and live, before the apps can export it. `cargo run --example export_samples -- /tmp/samples` makes some of every kind.
- On Linux a key counts as held until it is let go, because X11 does not say that it repeats. A test that presses the same key twice has to send a `KeyUpEvent` between, or it hangs there and nowhere else.
- A phone's browser may say that a page being read has no focus, and then `Window::is_window_active` is false. On the web, ask `is_visible` instead. Playwright always claims the focus, so a browser test does not notice unless it replaces `document.hasFocus`.
- Anything opened over the page has to `occlude()` it, or the page scrolls along.
- Hebrew, Arabic and Syriac are broken into lines by `flow.rs`, because GPUI wraps from the left.
- Saved files outlive versions. A renamed `LearningStage` keeps its old name as a serde alias, and `src/memorize/testdata` holds a file written by an older version. Add one when a saved format changes.
- Everything called through the web page has to be checked for first: a missing function, such as `navigator.vibrate` on an iPhone, stops the whole app.
- `data/vespers/verses.json` and the list of paintings decide who sees what on which day. Replace an entry, never add or remove one or change the order, or every day moves and copies of different versions disagree.
- `vespers::today()` changes at four in the morning. Use it for anything counted by day, and never the UTC date.
- A prayer in `data/prayers/library.txt` is copied from a public-domain source, never written from memory. Its id is stored in people's settings and decks, so it never changes. See `data/LICENSES.md`.
- An Android update ends the app at once, and the web page may take seconds to save. `Updates.kt` therefore installs only two minutes after the reader has left.
- Copies of 0.1.0 still read `latest.json`. Its name and form have to stay.

## Releasing

1. Raise `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and commit on a branch.
2. Push the branch and rehearse: `gh workflow run release.yml --ref <branch>`. It builds and tests every platform and publishes nothing.
3. Try what it made: `gh run download <run> -p 'release-*'`. No CI job can start the Mac app or the Android app, so start those two yourself. The Android file is not signed yet; `scripts/sign_android.sh` signs it.
4. Fast-forward `main` to that commit, tag it `vX.Y.Z` and push both. The commit has to be the rehearsed one; any other is built from scratch. The files of a rehearsal are kept for a week.
5. Write the release notes in plain English: `gh release edit vX.Y.Z --notes-file <file>`.
6. Check the live site and the download links, and that an older copy updates itself.

| File | What it does |
| --- | --- |
| `.github/workflows/release.yml` | rehearsals and releases; signs and publishes |
| `.github/workflows/mac.yml`, `desktop.yml`, `android.yml` | build and try each platform |
| `.github/workflows/ci.yml` | the same builds and tests for `main` and pull requests |
| `.github/workflows/pages.yml` | the web app and the website |

### The Mac app on Linux

`scripts/mac_tools.sh` fetches Apple's SDK, a signing tool and a disk image tool, all pinned by checksum or commit. `scripts/package_macos.sh` uses them. GPUI prepares its Mac shaders only when built on a Mac, so the script builds a corrected copy of `gpui_platform_apple`. It stops with a message if a new GPUI version no longer fits.

The app is ad-hoc signed and not notarized, so macOS blocks it the first time it is opened. The README tells people what to do.
