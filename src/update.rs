//! Keeps the desktop app up to date by itself.
//!
//! At launch and every few hours Vesper reads its platform's manifest from the
//! newest GitHub release. A newer build is downloaded, checked against the
//! ed25519 key below, prepared next to the app and exchanged with it in one
//! step. The running process is not disturbed; the new version starts the next
//! time Vesper does, or right away through [`restart`].
//!
//! What gets replaced differs: `Vesper.app` on macOS (`update/macos.rs`), and
//! the one file that is the program on Windows and Linux
//! (`update/single_file.rs`).
//!
//! The UI reads [`state`] and hears about changes with
//! `cx.observe_global::<update::Updater>(..)`.
//!
//! Releases are signed by `examples/sign_update.rs`. Builds are not signed by
//! an Apple developer or with a Windows certificate, so this key is the only thing that vouches for an
//! update: nothing is unpacked before the signature has been verified.

use anyhow::{Context, Result, anyhow, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use gpui::{App, AsyncApp, Global};
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[cfg_attr(target_os = "macos", path = "update/macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "update/single_file.rs")]
mod imp;

/// Verifies releases. The private half lives only with the maintainer and in
/// the repository's `UPDATE_SIGNING_KEY` secret. Changing this strands every
/// copy already installed, which only accept updates signed by the old key.
pub const PUBLIC_KEY: &str = "sXIog+1k85lhXBwTypne770JRzi1knoV5CFZuVqBQ6A=";

const RELEASE_URL: &str = "https://github.com/ESAK9781/vesper/releases/latest/download";

/// Every kind of build that is released, as named in signatures and manifests.
pub const PLATFORMS: [&str; 4] = ["macos", "windows-x64", "linux-x86_64", "linux-aarch64"];

/// The kind of build this is. Updates signed for any other are refused.
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(all(windows, target_arch = "x86_64")) {
    "windows-x64"
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    "linux-x86_64"
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    "linux-aarch64"
} else {
    "unreleased"
};

/// What to tell the reader in [`UpdateState::NeedsMove`].
pub const MOVE_HINT: &str = if cfg!(target_os = "macos") {
    "Move Vesper to your Applications folder to receive updates."
} else if cfg!(windows) {
    "Vesper cannot replace itself in this folder. Run the installer again to receive updates."
} else {
    "Vesper cannot replace itself in this folder. Move it to one of your own, such as Applications in your home folder, to receive updates."
};

const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Timers stand still while the Mac sleeps, so the wall clock is consulted this often.
const TICK: Duration = Duration::from_secs(10 * 60);

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Up to date, offline, or not running from an app bundle.
    #[default]
    Idle,
    Checking,
    Downloading,
    /// `version` is installed and starts at the next launch or [`restart`].
    Ready { version: String },
    /// Running from the disk image, a quarantine mount or a folder that cannot
    /// be written to. Updates begin once Vesper is moved; see [`MOVE_HINT`].
    NeedsMove,
    /// An update exists but was not installed; the current app is untouched.
    /// The text is fit to show. Another attempt follows in a few hours.
    Failed(String),
}

/// Holds the current state. Observe this global to follow it.
#[derive(Default)]
pub struct Updater {
    state: UpdateState,
    bundle: Option<PathBuf>,
    busy: bool,
    /// Whether the last look, by itself or by hand, reached the releases.
    reached: Option<bool>,
}

impl Global for Updater {}

/// `latest.json` for macOS, `latest-<platform>.json` for the others.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    /// Lowercase hex, to tell a damaged download from a forged one.
    pub sha256: String,
    /// Base64 ed25519 signature over [`signed_message`].
    pub signature: String,
}

/// The bytes a release signature covers. The version is part of them, so an
/// old build cannot be offered again under a newer number, and so is the
/// platform, so a build cannot be offered to another system. macOS came first
/// and goes unnamed: copies already installed expect exactly that.
pub fn signed_message(platform: &str, version: &str, archive: &[u8]) -> Vec<u8> {
    let header = match platform {
        "macos" => format!("vesper-update-v1\0{version}\0"),
        other => format!("vesper-update-v1+{other}\0{version}\0"),
    };
    [header.as_bytes(), archive].concat()
}

/// Lowercase hex SHA-256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Checks that `archive` is the build `manifest` describes and that the holder
/// of the key for `public_key` (base64) released it for `platform` under that
/// version.
pub fn verify(platform: &str, manifest: &Manifest, archive: &[u8], public_key: &str) -> Result<()> {
    ensure!(
        sha256_hex(archive) == manifest.sha256.to_ascii_lowercase(),
        "The update was damaged on the way."
    );
    let key = BASE64_STANDARD.decode(public_key).context("public key")?;
    BASE64_STANDARD
        .decode(&manifest.signature)
        .ok()
        .and_then(|sig| {
            signature::UnparsedPublicKey::new(&signature::ED25519, key)
                .verify(&signed_message(platform, &manifest.version, archive), &sig)
                .ok()
        })
        .ok_or_else(|| anyhow!("The update's signature is not valid, so it was not installed."))
}

/// Begins checking for updates in the background. Later calls do nothing.
pub fn start(cx: &mut App) {
    if cx.has_global::<Updater>() {
        return;
    }
    cx.set_global(Updater::default());
    cx.spawn(async move |cx| {
        // Deliver launch-time effects first. GPUI merges a change with a
        // notification still pending from launch, which observers registered
        // in between do not hear.
        cx.update(|_| {});
        let background = cx.background_executor().clone();
        let bundle = match background.spawn(async { imp::locate() }).await {
            Place::Unbundled => return,
            Place::NeedsMove => return show(cx, UpdateState::NeedsMove),
            Place::ReadOnly => {
                let why = "Vesper does not have permission to update itself where it is installed.";
                return show(cx, UpdateState::Failed(why.into()));
            }
            Place::Updatable(bundle) => bundle,
        };
        cx.update(|cx| cx.global_mut::<Updater>().bundle = Some(bundle.clone()));
        loop {
            let state = one_at_a_time(&bundle, cx).await;
            #[cfg(debug_assertions)]
            let ready = matches!(state, Some(UpdateState::Ready { .. }));
            if let Some(state) = state {
                show(cx, state);
            }
            // For `scripts/test_update.py`, which has nobody to press the button.
            #[cfg(debug_assertions)]
            if ready && std::env::var_os("VESPER_UPDATE_RESTART").is_some() {
                return cx.update(restart);
            }
            let checked = SystemTime::now();
            while checked.elapsed().is_ok_and(|age| age < CHECK_EVERY) {
                background.timer(TICK).await;
            }
        }
    })
    .detach();
}

/// Whether there is anything for [`check_now`] to do.
pub fn can_check(cx: &App) -> bool {
    cx.try_global::<Updater>().is_some_and(|updater| updater.bundle.is_some())
}

/// Looks for an update because the reader asked.
pub fn check_now(cx: &mut App) {
    let Some(bundle) = cx.try_global::<Updater>().and_then(|u| u.bundle.clone()) else {
        return;
    };
    cx.spawn(async move |cx| {
        if let Some(state) = one_at_a_time(&bundle, cx).await {
            show(cx, state);
        }
    })
    .detach();
}

/// What came of the last look: `true` if the releases were reached.
pub fn reached(cx: &App) -> Option<bool> {
    cx.try_global::<Updater>().and_then(|updater| updater.reached)
}

/// `None` if a look is under way already.
async fn one_at_a_time(bundle: &Path, cx: &mut AsyncApp) -> Option<UpdateState> {
    if cx.update(|cx| std::mem::replace(&mut cx.global_mut::<Updater>().busy, true)) {
        return None;
    }
    let state = update_once(bundle, cx).await;
    cx.update(|cx| cx.global_mut::<Updater>().busy = false);
    Some(state)
}

pub fn state(cx: &App) -> UpdateState {
    cx.try_global::<Updater>()
        .map(|updater| updater.state.clone())
        .unwrap_or_default()
}

/// Quits and opens Vesper again, on the new version when one is ready.
pub fn restart(cx: &mut App) {
    if let Some(bundle) = cx.try_global::<Updater>().and_then(|u| u.bundle.clone()) {
        cx.set_restart_path(bundle);
    }
    cx.restart();
}

/// Publishes `state`, except that an installed update stays on show while
/// later checks run or fail.
fn show(cx: &mut AsyncApp, state: UpdateState) {
    if cfg!(debug_assertions) {
        eprintln!("update: {state:?}");
    }
    cx.update(|cx| {
        let current = &cx.global::<Updater>().state;
        let ready = |s: &UpdateState| matches!(s, UpdateState::Ready { .. });
        if *current != state && (!ready(current) || ready(&state)) {
            cx.global_mut::<Updater>().state = state;
        }
    });
}

async fn update_once(bundle: &Path, cx: &mut AsyncApp) -> UpdateState {
    let background = cx.background_executor().clone();
    show(cx, UpdateState::Checking);

    let path = bundle.to_path_buf();
    let found = background.spawn(async move { check(&path) }).await;
    let reached = found.is_ok();
    cx.update(|cx| cx.global_mut::<Updater>().reached = Some(reached));
    let (manifest, current) = match found {
        Ok(Check::Newer { manifest, current }) => (manifest, current),
        Ok(Check::Installed(version)) => {
            return UpdateState::Ready {
                version: version.to_string(),
            };
        }
        Ok(Check::UpToDate) => return UpdateState::Idle,
        // Being offline is ordinary for a reader and not worth a warning.
        Err(err) => {
            log::warn!("could not check for updates: {err:#}");
            if cfg!(debug_assertions) {
                eprintln!("update: could not check: {err:#}");
            }
            return UpdateState::Idle;
        }
    };

    show(cx, UpdateState::Downloading);
    let path = bundle.to_path_buf();
    let version = manifest.version.clone();
    let installed = background
        .spawn(async move {
            let archive = get(&manifest.url, MAX_ARCHIVE_BYTES)
                .context("The update could not be downloaded.")?;
            imp::install(&path, &current, &manifest, &archive, &public_key())
        })
        .await;
    match installed {
        Ok(()) => UpdateState::Ready { version },
        Err(err) => {
            log::error!("update to {version} failed: {err:#}");
            if cfg!(debug_assertions) {
                eprintln!("update: {err:#}");
            }
            UpdateState::Failed(err.to_string())
        }
    }
}

/// Where the running app lives, and whether it can be replaced there.
#[derive(Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Place {
    /// `cargo run`, tests, or a renamed fork: not ours to replace.
    Unbundled,
    NeedsMove,
    ReadOnly,
    Updatable(PathBuf),
}

// ---------------------------------------------------------------------------
// Looking for a newer version

enum Check {
    UpToDate,
    /// Already swapped in, by this process or another copy of it.
    Installed(Version),
    Newer {
        manifest: Manifest,
        current: Version,
    },
}

fn check(bundle: &Path) -> Result<Check> {
    let running = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let installed = imp::installed_version(bundle)?;
    let current = running.clone().max(installed.clone());

    let newer = get(&manifest_url(), MAX_MANIFEST_BYTES).and_then(|body| {
        let manifest: Manifest = serde_json::from_slice(&body).context("reading the manifest")?;
        Ok(is_newer(&manifest, &current)?.then_some(manifest))
    });
    match newer {
        Ok(Some(manifest)) => Ok(Check::Newer { manifest, current }),
        _ if installed > running => Ok(Check::Installed(installed)),
        Ok(None) => Ok(Check::UpToDate),
        Err(err) => Err(err),
    }
}

fn is_newer(manifest: &Manifest, current: &Version) -> Result<bool> {
    let offered = Version::parse(&manifest.version)
        .with_context(|| format!("version {:?}", manifest.version))?;
    Ok(offered.cmp_precedence(current).is_gt())
}

fn manifest_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("VESPER_UPDATE_MANIFEST_URL") {
        return url;
    }
    match PLATFORM {
        "macos" => format!("{RELEASE_URL}/latest.json"),
        other => format!("{RELEASE_URL}/latest-{other}.json"),
    }
}

/// [`PUBLIC_KEY`], which only debug builds let a test replace.
pub fn public_key() -> String {
    #[cfg(debug_assertions)]
    if let Ok(key) = std::env::var("VESPER_UPDATE_PUBLIC_KEY") {
        return key;
    }
    PUBLIC_KEY.into()
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let response = ureq::AgentBuilder::new()
        .https_only(!cfg!(debug_assertions))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(concat!("Vesper/", env!("CARGO_PKG_VERSION")))
        .build()
        .get(url)
        .call()?;
    let mut body = Vec::new();
    response.into_reader().take(limit + 1).read_to_end(&mut body)?;
    ensure!(body.len() as u64 <= limit, "{url} is larger than {limit} bytes");
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn embedded_key_is_well_formed() {
        assert_eq!(BASE64_STANDARD.decode(PUBLIC_KEY).unwrap().len(), 32);
    }

    /// Copies of 0.1.0 are out there and check exactly these bytes.
    #[test]
    fn macos_signatures_never_change() {
        assert_eq!(
            signed_message("macos", "0.2.0", b"app"),
            b"vesper-update-v1\x000.2.0\x00app"
        );
    }

    #[test]
    fn a_signature_holds_for_one_platform() {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let public = BASE64_STANDARD.encode(key.public_key());
        for signed_for in PLATFORMS {
            let signature = key.sign(&signed_message(signed_for, "0.2.0", b"app"));
            let manifest = Manifest {
                version: "0.2.0".into(),
                url: String::new(),
                sha256: sha256_hex(b"app"),
                signature: BASE64_STANDARD.encode(signature),
            };
            for platform in PLATFORMS {
                let accepted = verify(platform, &manifest, b"app", &public).is_ok();
                assert_eq!(accepted, platform == signed_for, "{signed_for} on {platform}");
            }
        }
    }
}
