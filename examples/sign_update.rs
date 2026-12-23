//! Release signing for the self-updater (`src/update.rs`).
//!
//! ```text
//! sign_update keygen <key-file>
//! sign_update pubkey <key-file>
//! sign_update sign <key-file> <tarball> <version> <tarball-url> <latest.json>
//! ```
//!
//! `keygen` never overwrites a key and prints only the public half, which goes
//! into `update::PUBLIC_KEY`. `sign` refuses a key the app would not accept.

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    use anyhow::{Context, anyhow, bail};
    use base64::{Engine, prelude::BASE64_STANDARD};
    use bible_app::update::{self, Manifest};
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::path::Path;

    fn load(path: &str) -> anyhow::Result<Ed25519KeyPair> {
        let pkcs8 = std::fs::read(path).with_context(|| format!("reading {path}"))?;
        Ed25519KeyPair::from_pkcs8(&pkcs8).map_err(|e| anyhow!("{path} is not a signing key: {e}"))
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["keygen", path] => {
            if let Some(dir) = Path::new(path).parent() {
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            }
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map_err(|_| anyhow!("no randomness available"))?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
                .with_context(|| format!("creating {path}"))?
                .write_all(pkcs8.as_ref())?;
            println!("{}", BASE64_STANDARD.encode(load(path)?.public_key()));
        }
        ["pubkey", path] => println!("{}", BASE64_STANDARD.encode(load(path)?.public_key())),
        ["sign", key, tarball, version, url, out] => {
            let version = semver::Version::parse(version)?.to_string();
            let archive = std::fs::read(tarball).with_context(|| format!("reading {tarball}"))?;
            let signature = load(key)?.sign(&update::signed_message(&version, &archive));
            let manifest = Manifest {
                version,
                url: url.into(),
                sha256: update::sha256_hex(&archive),
                signature: BASE64_STANDARD.encode(signature),
            };
            update::verify(&manifest, &archive, update::PUBLIC_KEY)
                .context("this key does not match update::PUBLIC_KEY")?;
            std::fs::write(out, serde_json::to_string_pretty(&manifest)? + "\n")?;
            println!("signed {} for {out}", manifest.version);
        }
        _ => bail!("usage: sign_update keygen|pubkey|sign, see examples/sign_update.rs"),
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("releases are signed on macOS");
}
