//! Release signing for the self-updater (`src/update.rs`).
//!
//! ```text
//! sign_update keygen <key-file>
//! sign_update pubkey <key-file>
//! sign_update sign <key-file> <platform> <build> <version> <build-url> <manifest>
//! ```
//!
//! `keygen` never overwrites a key and prints only the public half, which goes
//! into `update::PUBLIC_KEY`. The platforms are `update::PLATFORMS`. `sign` refuses a key the app would not accept.

fn main() -> anyhow::Result<()> {
    use anyhow::{Context, anyhow, bail, ensure};
    use base64::{Engine, prelude::BASE64_STANDARD};
    use bible_app::update::{self, Manifest};
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::Write;
    #[cfg(unix)]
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
                let mut builder = std::fs::DirBuilder::new();
                #[cfg(unix)]
                builder.mode(0o700);
                builder.recursive(true).create(dir)?;
            }
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map_err(|_| anyhow!("no randomness available"))?;
            let mut options = std::fs::OpenOptions::new();
            #[cfg(unix)]
            options.mode(0o600);
            options
                .write(true)
                .create_new(true)
                .open(path)
                .with_context(|| format!("creating {path}"))?
                .write_all(pkcs8.as_ref())?;
            println!("{}", BASE64_STANDARD.encode(load(path)?.public_key()));
        }
        ["pubkey", path] => println!("{}", BASE64_STANDARD.encode(load(path)?.public_key())),
        ["sign", key, platform, build, version, url, out] => {
            ensure!(update::PLATFORMS.contains(&platform), "unknown platform {platform}");
            let version = semver::Version::parse(version)?.to_string();
            let archive = std::fs::read(build).with_context(|| format!("reading {build}"))?;
            let signature = load(key)?.sign(&update::signed_message(platform, &version, &archive));
            let manifest = Manifest {
                version,
                url: url.into(),
                sha256: update::sha256_hex(&archive),
                signature: BASE64_STANDARD.encode(signature),
            };
            update::verify(platform, &manifest, &archive, &update::public_key())
                .context("this key does not match update::PUBLIC_KEY")?;
            std::fs::write(out, serde_json::to_string_pretty(&manifest)? + "\n")?;
            println!("signed {} for {platform}: {out}", manifest.version);
        }
        _ => bail!("usage: sign_update keygen|pubkey|sign, see examples/sign_update.rs"),
    }
    Ok(())
}
