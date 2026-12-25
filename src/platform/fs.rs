//! The handful of file operations Vesper needs, on disk or in the browser.

#[cfg(not(target_family = "wasm"))]
mod imp {
    use std::io;
    use std::path::Path;
    use std::time::Duration;

    pub use std::fs::{create_dir_all, read_to_string, remove_file, rename, write};

    pub fn read_saved(path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    pub fn exists(path: &Path) -> bool {
        path.exists()
    }

    /// Time since the file was last written.
    pub fn age(path: &Path) -> io::Result<Duration> {
        Ok(std::fs::metadata(path)?
            .modified()?
            .elapsed()
            .unwrap_or(Duration::ZERO))
    }

    /// Names of the direct children of `dir`, hidden files excluded.
    pub fn child_names(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn is_dir(path: &Path) -> bool {
        path.is_dir()
    }

    /// Deletes a directory with everything in it. Links are removed, never
    /// followed, and `dir` itself may not be one, so that nothing outside of
    /// it can be reached.
    pub fn erase_dir(dir: &Path) -> io::Result<()> {
        // A download may still be writing its last file.
        const TRIES: usize = 3;
        let mut result = Ok(());
        for _ in 0..TRIES {
            result = match std::fs::symlink_metadata(dir) {
                Ok(found) if found.is_dir() => std::fs::remove_dir_all(dir),
                Ok(_) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(err) => Err(err),
            };
        }
        result
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs;

        #[test]
        fn erasing_stays_inside_the_directory() {
            let root = std::env::temp_dir().join(format!("vesper-erase-{}", std::process::id()));
            let (own, other) = (root.join("bible-app"), root.join("other-app"));
            fs::create_dir_all(own.join("cache/BSB")).unwrap();
            fs::create_dir_all(&other).unwrap();
            fs::write(own.join("prefs.json"), "{}").unwrap();
            fs::write(own.join("cache/BSB/books.json"), "{}").unwrap();
            fs::write(other.join("keep.txt"), "mine").unwrap();
            fs::write(root.join("beside.txt"), "mine").unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&other, own.join("link")).unwrap();

            erase_dir(&own).unwrap();
            assert!(!own.exists());
            assert_eq!(fs::read_to_string(other.join("keep.txt")).unwrap(), "mine");
            assert!(root.join("beside.txt").exists());
            erase_dir(&own).expect("nothing left to erase is fine");

            // Neither a file nor a link in its place is touched.
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&other, &own).unwrap();
                assert!(erase_dir(&own).is_err());
                assert!(other.join("keep.txt").exists());
            }
            fs::remove_dir_all(&root).unwrap();
        }
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io;
    use std::path::Path;
    use std::time::Duration;
    use web_time::Instant;

    // Browser documents live in memory. Anything outside a `cache` directory is
    // the reader's own work (notes, highlights, deck, preferences) and is
    // mirrored to localStorage. Downloaded texts are kept by the service worker.
    thread_local! {
        /// Set by `erase_dir`: what is still in memory must not be saved again.
        static SEALED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static FILES: RefCell<BTreeMap<String, (String, Instant)>> = const { RefCell::new(BTreeMap::new()) };
    }

    const PREFIX: &str = "vesper:";

    fn key(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn persists(key: &str) -> bool {
        !key.contains("/cache/") && !key.ends_with(".tmp")
    }

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    fn missing() -> io::Error {
        io::Error::from(io::ErrorKind::NotFound)
    }

    pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
        let k = key(path.as_ref());
        if let Some(body) = FILES.with_borrow(|f| f.get(&k).map(|(b, _)| b.clone())) {
            return Ok(body);
        }
        if !persists(&k) {
            return Err(missing());
        }
        storage()
            .and_then(|s| s.get_item(&format!("{PREFIX}{k}")).ok().flatten())
            .ok_or_else(missing)
    }

    pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
        if SEALED.get() {
            return Ok(());
        }
        let k = key(path.as_ref());
        let body = String::from_utf8_lossy(contents.as_ref()).into_owned();
        if persists(&k) {
            let saved = storage().is_some_and(|s| s.set_item(&format!("{PREFIX}{k}"), &body).is_ok());
            if !saved {
                log::warn!("browser storage refused {k}; keeping it for this visit only");
            }
        }
        FILES.with_borrow_mut(|f| f.insert(k, (body, Instant::now())));
        Ok(())
    }

    pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
        let (body, _) = FILES
            .with_borrow_mut(|f| f.remove(&key(from.as_ref())))
            .ok_or_else(missing)?;
        write(to, body)
    }

    pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
        let k = key(path.as_ref());
        FILES.with_borrow_mut(|f| f.remove(&k));
        if let Some(s) = storage() {
            let _ = s.remove_item(&format!("{PREFIX}{k}"));
        }
        Ok(())
    }

    pub fn create_dir_all(_path: impl AsRef<Path>) -> io::Result<()> {
        Ok(())
    }

    /// What is saved now, perhaps by another tab. `read_to_string` answers with
    /// what this one last knew.
    pub fn read_saved(path: &Path) -> io::Result<String> {
        storage()
            .and_then(|s| s.get_item(&format!("{PREFIX}{}", key(path))).ok().flatten())
            .ok_or_else(missing)
    }

    pub fn exists(path: &Path) -> bool {
        let k = key(path);
        FILES.with_borrow(|f| f.contains_key(&k)) || read_to_string(path).is_ok()
    }

    pub fn age(path: &Path) -> io::Result<Duration> {
        FILES
            .with_borrow(|f| f.get(&key(path)).map(|(_, at)| at.elapsed()))
            .ok_or_else(missing)
    }

    pub fn child_names(dir: &Path) -> Vec<String> {
        let prefix = format!("{}/", key(dir).trim_end_matches('/'));
        FILES.with_borrow(|f| {
            f.range(prefix.clone()..)
                .take_while(|(k, _)| k.starts_with(&prefix))
                .filter_map(|(k, _)| k[prefix.len()..].split('/').next())
                .filter(|n| !n.starts_with('.'))
                .map(str::to_string)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        })
    }

    pub fn is_dir(path: &Path) -> bool {
        !child_names(path).is_empty()
    }

    /// Forgets everything under `dir`, and ignores writes from then on: the
    /// page is about to be reloaded. Other pages of the same site keep theirs.
    pub fn erase_dir(dir: &Path) -> io::Result<()> {
        SEALED.set(true);
        FILES.with_borrow_mut(BTreeMap::clear);
        let Some(s) = storage() else {
            return Ok(());
        };
        let prefix = format!("{PREFIX}{}/", key(dir));
        let ours: Vec<String> = (0..s.length().unwrap_or(0))
            .filter_map(|i| s.key(i).ok().flatten())
            .filter(|k| k.starts_with(&prefix))
            .collect();
        for k in ours {
            let _ = s.remove_item(&k);
        }
        Ok(())
    }
}

pub use imp::*;
