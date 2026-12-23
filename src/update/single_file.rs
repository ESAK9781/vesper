//! Replaces the one file Vesper consists of: `Vesper.exe`, or the AppImage.
//!
//! The new file is written to a private folder beside the old one, checked,
//! started once to report its version, and only then takes the old one's name.
//! Linux keeps the replaced file for as long as it is running. Windows does so
//! too, but under another name, and it is deleted at the next launch.

use super::{Manifest, PLATFORM, Place, is_newer, verify};
use anyhow::{Context, Result, anyhow, bail, ensure};
use semver::Version;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a build may take to say its version. Virus scanners add to it.
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// Where the app is

pub fn locate() -> Place {
    let Ok(exe) = std::env::current_exe() else {
        return Place::Unbundled;
    };
    #[cfg(windows)]
    {
        // The name the installer gives it. `cargo run` and others have theirs.
        if !exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Vesper.exe")) {
            return Place::Unbundled;
        }
        remove_replaced(&exe);
        place_of(&exe)
    }
    #[cfg(not(windows))]
    {
        exe.canonicalize()
            .ok()
            .and_then(|exe| appimage_of(&exe, std::env::var_os("APPDIR"), std::env::var_os("APPIMAGE")))
            .map_or(Place::Unbundled, |file| place_of(&file))
    }
}

/// The AppImage that `exe` was started from. The variables alone prove little:
/// everything started from another AppImage, such as a terminal, inherits them.
#[cfg(not(windows))]
fn appimage_of(
    exe: &Path,
    mount: Option<std::ffi::OsString>,
    file: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let mount = Path::new(&mount?).canonicalize().ok()?;
    let file = Path::new(&file?).canonicalize().ok()?;
    (exe.starts_with(&mount) && mount != Path::new("/") && file.is_file()).then_some(file)
}

fn place_of(file: &Path) -> Place {
    // Permissions, read-only volumes and Windows' protected folders all come
    // down to whether a file can be made here.
    let trial = file.with_file_name(format!(".vesper-{}.tmp", std::process::id()));
    match File::create_new(&trial) {
        Ok(_) => {
            let _ = fs::remove_file(&trial);
            Place::Updatable(file.into())
        }
        Err(_) => Place::NeedsMove,
    }
}

pub fn installed_version(file: &Path) -> Result<Version> {
    Ok(Version::parse(&reported_version(file)?)?)
}

// ---------------------------------------------------------------------------
// Installing

/// Replaces `file` with `build`, or leaves it exactly as it was.
pub fn install(
    file: &Path,
    current: &Version,
    manifest: &Manifest,
    build: &[u8],
    public_key: &str,
) -> Result<()> {
    ensure!(
        is_newer(manifest, current)?,
        "The update is not newer than this version."
    );
    verify(PLATFORM, manifest, build, public_key)?;

    let staging = Staging::beside(file).context("There was no room to prepare the update.")?;
    let staged = staging
        .write(file, build)
        .context("There was no room to prepare the update.")?;
    let reported = reported_version(&staged)
        .context("it does not start")
        .context("The update did not pass its checks.")?;
    ensure!(
        reported == manifest.version,
        anyhow!("it starts as version {reported}").context("The update did not pass its checks.")
    );
    replace(&staged, file).context("Vesper could not be replaced where it is installed.")?;
    #[cfg(windows)]
    note_version(&manifest.version);
    Ok(())
}

/// A private folder on the app's own volume, emptied before and after use and
/// held by one process at a time.
struct Staging {
    dir: PathBuf,
    _lock: File,
}

impl Staging {
    fn beside(file: &Path) -> Result<Self> {
        let name = file.file_name().context("file name")?.to_string_lossy();
        let dir = file.with_file_name(format!(".{name}.update"));
        #[allow(unused_mut)]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&dir) {
            Err(err) if err.kind() != ErrorKind::AlreadyExists => return Err(err.into()),
            _ => ensure!(fs::symlink_metadata(&dir)?.is_dir(), "{dir:?} is not a directory"),
        }
        let lock = File::create(dir.join("lock"))?;
        lock.try_lock().context("another copy of Vesper is updating")?;
        Ok(Self { dir, _lock: lock })
    }

    fn write(&self, installed: &Path, build: &[u8]) -> Result<PathBuf> {
        let path = self.dir.join(installed.file_name().context("file name")?);
        // Left behind if the last attempt was cut short.
        match fs::remove_file(&path) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
        let mut file = File::create_new(&path)?;
        file.write_all(build)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(installed)?.permissions().mode() | 0o500;
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        file.sync_all()?;
        Ok(path)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.dir) {
            log::warn!("could not clear {:?}: {err}", self.dir);
        }
    }
}

/// `rename` over the old file: there is a complete app at every moment, even
/// through a power cut.
#[cfg(not(windows))]
fn replace(staged: &Path, installed: &Path) -> Result<()> {
    fs::rename(staged, installed)?;
    if let Some(dir) = installed.parent().and_then(|dir| File::open(dir).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Windows does not let go of the name of a running program, unless the file
/// has a second one. So the old build gets that first and the new one then
/// takes over the original name in one step.
#[cfg(windows)]
fn replace(staged: &Path, installed: &Path) -> Result<()> {
    let old = set_aside_name(installed)?;
    // Virus scanners may hold a new file for a moment.
    let mut attempts = 0;
    loop {
        let result = replace_by_link(staged, installed, &old)
            .or_else(|_| replace_by_moving(staged, installed, &old));
        match result {
            Ok(()) => break,
            Err(_) if attempts < 10 => attempts += 1,
            Err(err) => return Err(err.into()),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    // Refused while it is running, then done by the next launch.
    let _ = fs::remove_file(&old);
    Ok(())
}

#[cfg(windows)]
fn replace_by_link(staged: &Path, installed: &Path, old: &Path) -> std::io::Result<()> {
    fs::hard_link(installed, old)?;
    fs::rename(staged, installed).inspect_err(|_| {
        let _ = fs::remove_file(old);
    })
}

/// For volumes without hard links. Not one step, but undone if the second fails.
#[cfg(windows)]
fn replace_by_moving(staged: &Path, installed: &Path, old: &Path) -> std::io::Result<()> {
    fs::rename(installed, old)?;
    fs::rename(staged, installed).inspect_err(|_| {
        if let Err(err) = fs::rename(old, installed) {
            log::error!("the previous version is still at {old:?}: {err}");
        }
    })
}

#[cfg(windows)]
fn set_aside_name(installed: &Path) -> Result<PathBuf> {
    (0..1000)
        .map(|n| installed.with_file_name(format!("Vesper.exe.{n}.old")))
        .find(|path| !path.exists())
        .context("too many old copies")
}

/// Deletes the builds that earlier updates replaced, other than running ones.
#[cfg(windows)]
fn remove_replaced(installed: &Path) {
    let Some(entries) = installed.parent().and_then(|dir| fs::read_dir(dir).ok()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("Vesper.exe.") && name.ends_with(".old") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Keeps the version in Windows' list of installed apps true.
#[cfg(windows)]
fn note_version(version: &str) {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{0F3B8C52-6E0B-4C7E-9D39-6B7C1C2A5E84}_is1";
    let installed = output(Command::new("reg").args(["query", KEY, "/v", "DisplayVersion"]));
    if installed.is_ok() {
        let args = ["add", KEY, "/v", "DisplayVersion", "/d", version, "/f"];
        if let Err(err) = output(Command::new("reg").args(args)) {
            log::warn!("could not note the new version: {err:#}");
        }
    }
}

/// Starts `file` just to ask its version, which proves that it runs here.
fn reported_version(file: &Path) -> Result<String> {
    let mut command = Command::new(file);
    command
        .arg("--version")
        .env_remove("APPDIR")
        .env_remove("APPIMAGE")
        .env_remove("ARGV0");
    output(&mut command)
}

fn output(command: &mut Command) -> Result<String> {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let started = Instant::now();
    let mut child = loop {
        match command.spawn() {
            // Another thread was starting a program while this file was being
            // written, and that program has not let go of it yet.
            Err(err)
                if err.kind() == ErrorKind::ExecutableFileBusy
                    && started.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(20))
            }
            other => break other?,
        }
    };
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None if started.elapsed() > PROBE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("{:?} did not finish", command.get_program());
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    ensure!(status.success(), "{:?}: {status}", command.get_program());
    let mut text = String::new();
    child
        .stdout
        .take()
        .context("output")?
        .take(4096)
        .read_to_string(&mut text)?;
    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::super::{PLATFORMS, sha256_hex, signed_message};
    use super::*;
    use base64::{Engine, prelude::BASE64_STANDARD};
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    const FILE: &str = if cfg!(windows) { "Vesper.exe" } else { "Vesper.AppImage" };

    /// A program that prints `says`, or with "wait" sleeps for a minute.
    fn program(says: &str) -> Vec<u8> {
        static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one_at_a_time = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("vesper-programs-{}", std::process::id()));
        let exe = dir.join(format!("p{}{}", sha256_hex(says.as_bytes()), std::env::consts::EXE_SUFFIX));
        if !exe.exists() {
            fs::create_dir_all(&dir).unwrap();
            let source = dir.join("program.rs");
            fs::write(
                &source,
                format!(
                    "fn main() {{ if std::env::args().nth(1).as_deref() == Some(\"wait\") {{ \
                     std::thread::sleep(std::time::Duration::from_secs(60)); }} println!({says:?}); }}"
                ),
            )
            .unwrap();
            let built = Command::new("rustc").arg(&source).arg("-o").arg(&exe).status().unwrap();
            assert!(built.success());
        }
        fs::read(exe).unwrap()
    }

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
            fs::write(dir.join(FILE), program("0.1.0")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dir.join(FILE), fs::Permissions::from_mode(0o755)).unwrap();
            }
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
            Self { dir, key }
        }

        fn app(&self) -> PathBuf {
            self.dir.join(FILE)
        }

        fn release_for(&self, platform: &str, claimed: &str, build: &[u8]) -> Manifest {
            let signature = self.key.sign(&signed_message(platform, claimed, build));
            Manifest {
                version: claimed.into(),
                url: String::new(),
                sha256: sha256_hex(build),
                signature: BASE64_STANDARD.encode(signature),
            }
        }

        fn release(&self, claimed: &str, build: &[u8]) -> Manifest {
            self.release_for(PLATFORM, claimed, build)
        }

        fn install(&self, manifest: &Manifest, build: &[u8]) -> Result<()> {
            let current = installed_version(&self.app())?;
            let key = BASE64_STANDARD.encode(self.key.public_key());
            install(&self.app(), &current, manifest, build, &key)
        }

        fn files(&self) -> usize {
            fs::read_dir(&self.dir).unwrap().count()
        }

        /// The install must fail for the expected reason and change nothing.
        fn refuses(&self, manifest: &Manifest, build: &[u8], why: &str) {
            let before = fs::read(self.app()).unwrap();
            let err = format!("{:#}", self.install(manifest, build).unwrap_err());
            assert!(err.contains(why), "expected {why:?} in {err:?}");
            assert!(before == fs::read(self.app()).unwrap(), "the installed copy changed");
            assert_eq!(self.files(), 1, "leftovers");
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn installs_a_signed_newer_build() {
        let bench = Bench::new("good");
        // Debris from an interrupted attempt must not get in the way.
        let debris = bench.dir.join(format!(".{FILE}.update"));
        fs::create_dir_all(&debris).unwrap();
        fs::write(debris.join(FILE), "junk").unwrap();
        let build = program("0.2.0");
        bench.install(&bench.release("0.2.0", &build), &build).unwrap();
        assert_eq!(installed_version(&bench.app()).unwrap().to_string(), "0.2.0");
        assert_eq!(bench.files(), 1, "leftovers");
    }

    #[test]
    fn replaces_a_running_build_twice() {
        let bench = Bench::new("running");
        let mut running = Command::new(bench.app())
            .arg("wait")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        for version in ["0.2.0", "0.3.0"] {
            let build = program(version);
            bench.install(&bench.release(version, &build), &build).unwrap();
            assert_eq!(installed_version(&bench.app()).unwrap().to_string(), version);
        }
        assert!(running.try_wait().unwrap().is_none(), "the running copy was disturbed");
        running.kill().unwrap();
        running.wait().unwrap();
        #[cfg(windows)]
        remove_replaced(&bench.app());
        assert_eq!(bench.files(), 1, "leftovers");
    }

    /// The gapless way must be the one that is taken on an ordinary disk.
    #[cfg(windows)]
    #[test]
    fn a_running_build_is_replaced_in_one_step() {
        let bench = Bench::new("one-step");
        let mut running = Command::new(bench.app())
            .arg("wait")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let staged = bench.dir.join("staged.exe");
        fs::write(&staged, program("0.2.0")).unwrap();
        let result = replace_by_link(&staged, &bench.app(), &bench.dir.join("old"));
        running.kill().unwrap();
        running.wait().unwrap();
        result.unwrap();
    }

    #[test]
    fn refuses_what_the_key_did_not_sign_for_this_platform() {
        let bench = Bench::new("forged");
        let build = program("0.2.0");
        let good = bench.release("0.2.0", &build);

        let mut damaged = build.clone();
        damaged[build.len() / 2] ^= 1;
        bench.refuses(&good, &damaged, "damaged");

        let mut rehashed = good.clone();
        rehashed.sha256 = sha256_hex(&damaged);
        bench.refuses(&rehashed, &damaged, "signature");

        let other = Bench::new("other-key");
        bench.refuses(&other.release("0.2.0", &build), &build, "signature");

        let mut garbled = good.clone();
        garbled.signature = "not base64".into();
        bench.refuses(&garbled, &build, "signature");

        for platform in PLATFORMS.into_iter().filter(|&p| p != PLATFORM) {
            bench.refuses(&bench.release_for(platform, "0.2.0", &build), &build, "signature");
        }
    }

    #[test]
    fn refuses_older_and_relabelled_builds() {
        let bench = Bench::new("replay");
        for version in ["0.0.9", "0.1.0", "0.1.0-rc.1", "0.1.0+again"] {
            let build = program(version);
            bench.refuses(&bench.release(version, &build), &build, "not newer");
        }
        // A genuine old release, offered under a newer number.
        let build = program("0.0.9");
        let mut relabelled = bench.release("0.0.9", &build);
        relabelled.version = "0.9.0".into();
        bench.refuses(&relabelled, &build, "signature");
        // Even a signing mistake is caught by what the build says of itself.
        bench.refuses(&bench.release("0.9.0", &build), &build, "starts as version 0.0.9");
    }

    #[test]
    fn refuses_signed_builds_that_do_not_start() {
        let bench = Bench::new("broken");
        let build = b"not a program".to_vec();
        bench.refuses(&bench.release("0.2.0", &build), &build, "does not start");
    }

    #[test]
    fn one_update_at_a_time() {
        let bench = Bench::new("busy");
        let build = program("0.2.0");
        let held = Staging::beside(&bench.app()).unwrap();
        let err = bench.install(&bench.release("0.2.0", &build), &build).unwrap_err();
        assert!(format!("{err:#}").contains("another copy"), "{err:#}");
        drop(held);
        bench.install(&bench.release("0.2.0", &build), &build).unwrap();
    }

    #[test]
    fn knows_where_it_can_be_replaced() {
        let bench = Bench::new("place");
        assert!(matches!(place_of(&bench.app()), Place::Updatable(f) if f == bench.app()));
        assert!(matches!(place_of(Path::new("/no/such/folder/Vesper")), Place::NeedsMove));
        assert!(matches!(locate(), Place::Unbundled));
        assert_eq!(bench.files(), 1, "leftovers");
    }

    #[cfg(not(windows))]
    #[test]
    fn inherited_variables_do_not_make_an_appimage() {
        let bench = Bench::new("inherited");
        let mount = bench.dir.join("mount");
        fs::create_dir_all(mount.join("usr/bin")).unwrap();
        let exe = mount.join("usr/bin/vesper");
        let of = |exe: &Path| {
            appimage_of(exe, Some(mount.clone().into()), Some(bench.app().into()))
        };
        assert_eq!(of(&exe), Some(bench.app()));
        assert_eq!(of(Path::new("/usr/bin/vesper")), None);
        assert_eq!(appimage_of(&exe, None, Some(bench.app().into())), None);
    }
}
