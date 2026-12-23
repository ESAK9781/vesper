//! Keeps the macOS app up to date by itself.
//!
//! At launch and every few hours Vesper reads `latest.json` from the newest
//! GitHub release. A newer build is downloaded, checked against the ed25519
//! key below, unpacked next to the app and exchanged with it in one atomic
//! step. The running process is not disturbed; the new version starts the next
//! time Vesper does, or right away through [`restart`].
//!
//! The UI reads [`state`] and hears about changes with
//! `cx.observe_global::<update::Updater>(..)`.
//!
//! Releases are signed by `examples/sign_update.rs`. Builds are not signed by
//! an Apple developer, so this key is the only thing that vouches for an
//! update: nothing is unpacked before the signature has been verified.

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use gpui::{App, AsyncApp, Global};
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

/// Verifies releases. The private half lives only with the maintainer and in
/// the repository's `UPDATE_SIGNING_KEY` secret. Changing this strands every
/// copy already installed, which only accept updates signed by the old key.
pub const PUBLIC_KEY: &str = "sXIog+1k85lhXBwTypne770JRzi1knoV5CFZuVqBQ6A=";

const MANIFEST_URL: &str =
    "https://github.com/ESAK9781/vesper/releases/latest/download/latest.json";
const BUNDLE_ID: &str = "io.github.esak9781.vesper";
const BUNDLE_NAME: &str = "Vesper.app";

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
    /// Running from the disk image or a quarantine mount. Updates begin once
    /// Vesper is moved to the Applications folder.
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
}

impl Global for Updater {}

/// `latest.json`.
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
/// old build cannot be offered again under a newer number.
pub fn signed_message(version: &str, archive: &[u8]) -> Vec<u8> {
    [b"vesper-update-v1\0", version.as_bytes(), b"\0", archive].concat()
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
/// of the key for `public_key` (base64) released it under that version.
pub fn verify(manifest: &Manifest, archive: &[u8], public_key: &str) -> Result<()> {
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
                .verify(&signed_message(&manifest.version, archive), &sig)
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
        let bundle = match background.spawn(async { locate() }).await {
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
            let state = update_once(&bundle, cx).await;
            show(cx, state);
            let checked = SystemTime::now();
            while checked.elapsed().is_ok_and(|age| age < CHECK_EVERY) {
                background.timer(TICK).await;
            }
        }
    })
    .detach();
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
            install(&path, &current, &manifest, &archive, PUBLIC_KEY)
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

// ---------------------------------------------------------------------------
// Where the app is

#[derive(Debug)]
enum Place {
    /// `cargo run`, tests, or a renamed fork: not ours to replace.
    Unbundled,
    NeedsMove,
    ReadOnly,
    Updatable(PathBuf),
}

fn locate() -> Place {
    std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .map_or(Place::Unbundled, |exe| place_of(&exe))
}

fn place_of(exe: &Path) -> Place {
    let Some(bundle) = exe
        .parent()
        .filter(|dir| dir.ends_with("Contents/MacOS"))
        .and_then(|dir| dir.ancestors().nth(2))
        .filter(|dir| dir.extension().is_some_and(|ext| ext == "app"))
    else {
        return Place::Unbundled;
    };
    if !plist(bundle, "CFBundleIdentifier").is_ok_and(|id| id == BUNDLE_ID) {
        return Place::Unbundled;
    }
    // Disk images are mounted read-only, and so are the randomized locations
    // where macOS runs downloaded apps that were never moved.
    if bundle.components().any(|c| c.as_os_str() == "AppTranslocation") || on_read_only_volume(bundle) {
        return Place::NeedsMove;
    }
    match bundle.parent() {
        Some(parent) if writable(parent) && writable(bundle) => Place::Updatable(bundle.into()),
        _ => Place::ReadOnly,
    }
}

fn c_path(path: &Path) -> Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

fn writable(path: &Path) -> bool {
    c_path(path).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
}

fn on_read_only_volume(path: &Path) -> bool {
    let Ok(path) = c_path(path) else { return false };
    // SAFETY: `statfs` is plain data and `path` is a valid C string.
    unsafe {
        let mut info: libc::statfs = std::mem::zeroed();
        libc::statfs(path.as_ptr(), &mut info) == 0
            && info.f_flags & libc::MNT_RDONLY as u32 != 0
    }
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
    let installed = bundle_version(bundle)?;
    let current = running.clone().max(installed.clone());

    let newer = get(&manifest_url(), MAX_MANIFEST_BYTES).and_then(|body| {
        let manifest: Manifest = serde_json::from_slice(&body).context("reading latest.json")?;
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
    MANIFEST_URL.into()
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

// ---------------------------------------------------------------------------
// Installing it

/// Replaces `bundle` with the build in `archive`, or leaves it exactly as it was.
fn install(
    bundle: &Path,
    current: &Version,
    manifest: &Manifest,
    archive: &[u8],
    public_key: &str,
) -> Result<()> {
    ensure!(
        is_newer(manifest, current)?,
        "The update is not newer than this version."
    );
    verify(manifest, archive, public_key)?;

    let staging = Staging::beside(bundle).context("There was no room to prepare the update.")?;
    let staged = staging
        .unpack(archive)
        .context("The update could not be unpacked.")?;
    inspect(&staged, &manifest.version).context("The update did not pass its checks.")?;

    exchange(&staged, bundle).context(
        "macOS did not let Vesper replace itself. Allow it in System Settings, Privacy & Security, App Management.",
    )?;
    // From here on `staged` is the previous version.
    if let Err(err) = check_bundle(bundle, &manifest.version) {
        exchange(&staged, bundle).context("The previous version could not be put back.")?;
        return Err(err.context("The update did not pass its checks."));
    }
    Ok(())
}

/// A private directory on the app's own volume, emptied before and after use
/// and held by one process at a time.
struct Staging {
    dir: PathBuf,
    _lock: File,
}

impl Staging {
    fn beside(bundle: &Path) -> Result<Self> {
        let name = bundle.file_name().context("bundle name")?;
        let dir = bundle.with_file_name(format!(".{}.update", name.to_string_lossy()));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(err.into()),
            _ => ensure!(fs::symlink_metadata(&dir)?.is_dir(), "{dir:?} is not a directory"),
        }
        let lock = File::open(&dir)?;
        lock.try_lock().context("another copy of Vesper is updating")?;
        // Left behind if the last attempt was cut short.
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        Ok(Self { dir, _lock: lock })
    }

    fn unpack(&self, archive: &[u8]) -> Result<PathBuf> {
        let mut tar = Command::new("/usr/bin/tar")
            .args(["-xzf", "-", "-C"])
            .arg(&self.dir)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let written = tar.stdin.take().context("tar input")?.write_all(archive);
        ensure!(tar.wait()?.success(), "tar failed");
        written?;
        let app = self.dir.join(BUNDLE_NAME);
        ensure!(
            fs::symlink_metadata(&app).is_ok_and(|m| m.is_dir()),
            "no {BUNDLE_NAME} in the archive"
        );
        Ok(app)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.dir) {
            log::warn!("could not clear {:?}: {err}", self.dir);
        }
    }
}

/// Everything worth knowing about a new build before trusting it with the job.
fn inspect(app: &Path, version: &str) -> Result<()> {
    check_bundle(app, version)?;

    let needs = plist(app, "LSMinimumSystemVersion")?;
    let has = run(Command::new("/usr/bin/sw_vers").arg("-productVersion"))?;
    ensure!(
        release_number(&has) >= release_number(&needs),
        "it needs macOS {needs} and this is {has}"
    );

    let exe = app
        .join("Contents/MacOS")
        .join(plist(app, "CFBundleExecutable")?);
    let reported = run(Command::new(exe).arg("--version")).context("it does not start")?;
    ensure!(reported == version, "it starts as version {reported}");
    Ok(())
}

fn check_bundle(app: &Path, version: &str) -> Result<()> {
    let id = plist(app, "CFBundleIdentifier")?;
    ensure!(id == BUNDLE_ID, "it is a different app, {id}");
    let found = plist(app, "CFBundleShortVersionString")?;
    ensure!(found == version, "it is version {found}, not {version}");
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app))?;
    Ok(())
}

/// Swaps two directories on one volume in a single step, so that there is a
/// complete app at `bundle` at every moment, even through a power cut.
fn exchange(staged: &Path, bundle: &Path) -> Result<()> {
    let (from, to) = (c_path(staged)?, c_path(bundle)?);
    // SAFETY: both are valid C strings for the length of the call.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn bundle_version(app: &Path) -> Result<Version> {
    ensure!(
        plist(app, "CFBundleIdentifier")? == BUNDLE_ID,
        "{app:?} is no longer Vesper"
    );
    Ok(Version::parse(&plist(app, "CFBundleShortVersionString")?)?)
}

fn plist(app: &Path, key: &str) -> Result<String> {
    run(Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist")))
    .with_context(|| format!("reading {key}"))
}

fn release_number(text: &str) -> Vec<u32> {
    text.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.stdin(Stdio::null()).output()?;
    if !output.status.success() {
        bail!(
            "{:?}: {} {}",
            command.get_program(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::os::unix::fs::PermissionsExt;

    struct Bench {
        dir: PathBuf,
        key: Ed25519KeyPair,
    }

    impl Bench {
        /// A scratch folder with version 0.1.0 installed.
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("vesper-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let dir = dir.canonicalize().unwrap();
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
            make_app(&dir, "0.1.0", BUNDLE_ID, "12.0");
            Self { dir, key }
        }

        fn app(&self) -> PathBuf {
            self.dir.join(BUNDLE_NAME)
        }

        fn public_key(&self) -> String {
            BASE64_STANDARD.encode(self.key.public_key())
        }

        fn release(&self, claimed: &str, archive: &[u8]) -> Manifest {
            Manifest {
                version: claimed.into(),
                url: String::new(),
                sha256: sha256_hex(archive),
                signature: BASE64_STANDARD.encode(self.key.sign(&signed_message(claimed, archive))),
            }
        }

        fn install(&self, manifest: &Manifest, archive: &[u8]) -> Result<()> {
            let current = bundle_version(&self.app())?;
            install(&self.app(), &current, manifest, archive, &self.public_key())
        }

        /// The install must fail for the expected reason and change nothing.
        fn refuses(&self, manifest: &Manifest, archive: &[u8], why: &str) {
            let err = format!("{:#}", self.install(manifest, archive).unwrap_err());
            assert!(err.contains(why), "expected {why:?} in {err:?}");
            check_bundle(&self.app(), "0.1.0").unwrap();
            assert_eq!(fs::read_dir(&self.dir).unwrap().count(), 1, "leftovers");
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn make_app(dir: &Path, version: &str, id: &str, min_os: &str) -> PathBuf {
        let app = dir.join(BUNDLE_NAME);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let exe = app.join("Contents/MacOS/Vesper");
        fs::write(&exe, format!("#!/bin/sh\necho {version}\n")).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<plist version=\"1.0\"><dict>\
                 <key>CFBundleExecutable</key><string>Vesper</string>\
                 <key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundlePackageType</key><string>APPL</string>\
                 <key>CFBundleShortVersionString</key><string>{version}</string>\
                 <key>LSMinimumSystemVersion</key><string>{min_os}</string>\
                 </dict></plist>"
            ),
        )
        .unwrap();
        run(Command::new("/usr/bin/codesign").args(["--force", "-s", "-"]).arg(&app)).unwrap();
        app
    }

    fn pack(version: &str, id: &str, min_os: &str, tamper: bool) -> Vec<u8> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vesper-pack-{n}-{}", std::process::id()));
        let app = make_app(&dir, version, id, min_os);
        if tamper {
            fs::write(app.join("Contents/extra"), "x").unwrap();
        }
        let out = Command::new("/usr/bin/tar")
            .args(["-czf", "-", "-C"])
            .arg(&dir)
            .arg(BUNDLE_NAME)
            .output()
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
        out.stdout
    }

    fn build(version: &str) -> Vec<u8> {
        pack(version, BUNDLE_ID, "12.0", false)
    }

    #[test]
    fn installs_a_signed_newer_build() {
        let bench = Bench::new("good");
        // Debris from an interrupted attempt must not get in the way.
        fs::create_dir_all(bench.dir.join(".Vesper.app.update/Vesper.app/junk")).unwrap();
        let archive = build("0.2.0");
        bench.install(&bench.release("0.2.0", &archive), &archive).unwrap();
        check_bundle(&bench.app(), "0.2.0").unwrap();
        assert_eq!(fs::read_dir(&bench.dir).unwrap().count(), 1, "leftovers");
    }

    #[test]
    fn refuses_what_the_key_did_not_sign() {
        let bench = Bench::new("forged");
        let archive = build("0.2.0");
        let good = bench.release("0.2.0", &archive);

        let mut damaged = archive.clone();
        damaged[archive.len() / 2] ^= 1;
        bench.refuses(&good, &damaged, "damaged");

        let mut rehashed = good.clone();
        rehashed.sha256 = sha256_hex(&damaged);
        bench.refuses(&rehashed, &damaged, "signature");

        let other = Bench::new("other-key");
        bench.refuses(&other.release("0.2.0", &archive), &archive, "signature");

        let mut garbled = good.clone();
        garbled.signature = "not base64".into();
        bench.refuses(&garbled, &archive, "signature");
    }

    #[test]
    fn refuses_older_and_relabelled_builds() {
        let bench = Bench::new("replay");
        for version in ["0.0.9", "0.1.0", "0.1.0-rc.1", "0.1.0+again"] {
            let archive = build(version);
            bench.refuses(&bench.release(version, &archive), &archive, "not newer");
        }
        // A genuine old release, offered under a newer number.
        let archive = build("0.0.9");
        let mut relabelled = bench.release("0.0.9", &archive);
        relabelled.version = "0.9.0".into();
        bench.refuses(&relabelled, &archive, "signature");
        // Even a signing mistake is caught by the bundle's own version.
        bench.refuses(&bench.release("0.9.0", &archive), &archive, "it is version 0.0.9");
    }

    #[test]
    fn refuses_signed_builds_that_would_not_work() {
        let bench = Bench::new("broken");
        let refuses = |archive: Vec<u8>, why| {
            bench.refuses(&bench.release("0.2.0", &archive), &archive, why)
        };
        refuses(pack("0.2.0", "com.example.other", "12.0", false), "different app");
        refuses(pack("0.2.0", BUNDLE_ID, "99.0", false), "needs macOS 99.0");
        refuses(pack("0.2.0", BUNDLE_ID, "12.0", true), "codesign");
        refuses(b"not an archive".to_vec(), "unpacked");
    }

    #[test]
    fn only_a_real_writable_bundle_is_updatable() {
        let bench = Bench::new("place");
        let exe = bench.app().join("Contents/MacOS/Vesper");
        assert!(matches!(place_of(&exe), Place::Updatable(b) if b == bench.app()));
        assert!(matches!(place_of(Path::new("/usr/bin/true")), Place::Unbundled));
        assert!(matches!(locate(), Place::Unbundled));

        let hidden = bench.dir.join("AppTranslocation/d");
        let app = make_app(&hidden, "0.1.0", BUNDLE_ID, "12.0");
        assert!(matches!(place_of(&app.join("Contents/MacOS/Vesper")), Place::NeedsMove));

        let mode = |m| fs::set_permissions(&bench.dir, fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        let place = place_of(&exe);
        mode(0o755);
        assert!(matches!(place, Place::ReadOnly));
    }

    #[test]
    fn embedded_key_is_well_formed() {
        assert_eq!(BASE64_STANDARD.decode(PUBLIC_KEY).unwrap().len(), 32);
    }
}
