<img src="assets/logo.svg" width="64" height="64" alt="Vesper">

# Vesper

A serene, classical-manuscript desktop Bible reading, study, commentary, and spaced-repetition memorization application built with Rust and GPUI.

## Install on a Mac

Download [Vesper.dmg](https://github.com/ESAK9781/vesper/releases/latest/download/Vesper.dmg), open it and drag Vesper to Applications. It needs macOS 12 or later and runs on Apple silicon and Intel.

Vesper is not notarized by Apple, so macOS blocks it the first time. Try to open it once, then go to System Settings, Privacy & Security, and choose Open Anyway. After that it keeps itself up to date.

There is also a [web version](https://esak9781.github.io/vesper/).

## Release a new version

1. Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and commit.
2. Push a matching tag: `git tag v0.2.0 && git push origin v0.2.0`.

`.github/workflows/release.yml` tests, builds, signs and publishes it, and installed copies update themselves. The signing key is the `UPDATE_SIGNING_KEY` secret. Keep a backup: without it, no installed copy can be updated again.
