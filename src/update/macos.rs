//! Replaces `Vesper.app` as a whole, with an atomic exchange of directories.

use super::{Manifest, PLATFORM, Place, is_newer, verify};
use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use std::ffi::CString;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BUNDLE_ID: &str = "io.github.esak9781.vesper";
const BUNDLE_NAME: &str = "Vesper.app";

// ---------------------------------------------------------------------------
// Where the app is

pub fn locate() -> Place {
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
// Installing it

/// Replaces `bundle` with the build in `archive`, or leaves it exactly as it was.
pub fn install(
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
    verify(PLATFORM, manifest, archive, public_key)?;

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

pub fn installed_version(app: &Path) -> Result<Version> {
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
    use super::super::{sha256_hex, signed_message};
    use super::*;
    use base64::{Engine, prelude::BASE64_STANDARD};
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
                signature: BASE64_STANDARD.encode(self.key.sign(&signed_message(PLATFORM, claimed, archive))),
            }
        }

        fn install(&self, manifest: &Manifest, archive: &[u8]) -> Result<()> {
            let current = installed_version(&self.app())?;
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
}
