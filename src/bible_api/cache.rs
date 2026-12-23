//! Local disk cache and source configuration.
//!
//! Raw HelloAO-format JSON documents are cached under
//! `dirs::data_dir()/bible-app/cache/` using the same relative layout as the
//! API (`{translation}/{BOOK}/{chapter}.json`), so a cached document can be
//! parsed by exactly the same code as a fresh one. Bible text never changes,
//! so chapters and book lists are cached indefinitely; the translation index
//! is refreshed when older than [`SourceConfig::translations_ttl`].

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};

use super::helloao::{self, HELLOAO_API_BASE_URL};

/// Where Bible data comes from and where it is cached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceConfig {
    /// HelloAO API root (default `https://bible.helloao.org/api`).
    pub api_base_url: String,
    /// Optional repo-hosted mirror of Public Domain texts using the HelloAO
    /// layout, e.g. a GitHub raw URL pointing at `data/corpus/`, a `file://`
    /// URL, or a local directory. Checked before the API.
    pub repo_mirror_base_url: Option<String>,
    /// Disk cache directory; `None` disables disk caching.
    pub cache_dir: Option<PathBuf>,
    /// When `true`, no network requests are made (cache, local mirror and
    /// bundled data only).
    pub offline: bool,
    /// Max age of a cached translation index before it is refreshed.
    pub translations_ttl: Duration,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            api_base_url: HELLOAO_API_BASE_URL.to_string(),
            repo_mirror_base_url: None,
            cache_dir: DiskCache::default_dir(),
            offline: false,
            translations_ttl: Duration::from_secs(7 * 24 * 60 * 60),
        }
    }
}

impl SourceConfig {
    /// Fully offline configuration rooted at `cache_dir` (useful for tests).
    pub fn offline_with_cache(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            cache_dir: Some(cache_dir.into()),
            offline: true,
            ..Self::default()
        }
    }

    pub fn with_repo_mirror(mut self, base_url: impl Into<String>) -> Self {
        self.repo_mirror_base_url = Some(base_url.into());
        self
    }
}

/// A file-system cache of raw API documents keyed by relative API path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskCache {
    root: PathBuf,
}

impl DiskCache {
    /// `dirs::data_dir()/bible-app/cache`.
    pub fn default_dir() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("bible-app").join("cache"))
    }

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for(&self, relative_path: &str) -> Option<PathBuf> {
        let rel = relative_path.trim_start_matches('/');
        let mut path = self.root.clone();
        for seg in rel.split('/') {
            helloao::safe_segment(seg).ok()?;
            path.push(seg);
        }
        Some(path)
    }

    /// Reads a cached document.
    pub fn read(&self, relative_path: &str) -> Option<String> {
        fs::read_to_string(self.path_for(relative_path)?).ok()
    }

    /// Reads a cached document only if it is younger than `max_age`.
    pub fn read_fresh(&self, relative_path: &str, max_age: Duration) -> Option<String> {
        let path = self.path_for(relative_path)?;
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        let age = SystemTime::now()
            .duration_since(modified)
            .unwrap_or(Duration::ZERO);
        if age <= max_age {
            fs::read_to_string(path).ok()
        } else {
            None
        }
    }

    /// Atomically writes a document (temp file + rename).
    pub fn write(&self, relative_path: &str, contents: &str) -> Result<()> {
        let path = self
            .path_for(relative_path)
            .with_context(|| format!("invalid cache key {relative_path:?}"))?;
        let parent = path.parent().context("cache path has no parent")?;
        fs::create_dir_all(parent)
            .with_context(|| format!("creating cache dir {}", parent.display()))?;
        let tmp = parent.join(format!(
            ".{}.{}.tmp",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("doc"),
            std::process::id()
        ));
        {
            let mut f = fs::File::create(&tmp)
                .with_context(|| format!("creating {}", tmp.display()))?;
            f.write_all(contents.as_bytes())?;
            f.sync_all().ok();
        }
        fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    pub fn contains(&self, relative_path: &str) -> bool {
        self.path_for(relative_path).is_some_and(|p| p.is_file())
    }

    /// Removes a cached document (no error if absent).
    pub fn remove(&self, relative_path: &str) -> Result<()> {
        if let Some(p) = self.path_for(relative_path).filter(|p| p.exists()) {
            fs::remove_file(p)?;
        }
        Ok(())
    }

    /// Translation ids that have at least a cached `books.json` or chapter.
    pub fn cached_translations(&self) -> Vec<String> {
        let mut out: Vec<String> = read_dir_names(&self.root)
            .into_iter()
            .filter(|name| self.root.join(name).is_dir())
            .collect();
        out.sort();
        out
    }

    /// All cached chapters for a translation as `(BOOK, chapter)` pairs,
    /// in canonical order.
    pub fn cached_chapters(&self, translation_id: &str) -> Vec<(String, u16)> {
        let Ok(tid) = helloao::safe_segment(translation_id) else {
            return Vec::new();
        };
        let tdir = self.root.join(tid);
        let mut out = Vec::new();
        for book in read_dir_names(&tdir) {
            let bdir = tdir.join(&book);
            if !bdir.is_dir() {
                continue;
            }
            for file in read_dir_names(&bdir) {
                if let Some(n) = file
                    .strip_suffix(".json")
                    .and_then(|n| n.parse::<u16>().ok())
                {
                    out.push((book.clone(), n));
                }
            }
        }
        out.sort_by_key(|(b, c)| (helloao::canonical_book_order(b), b.clone(), *c));
        out
    }
}

fn read_dir_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A unique temporary directory removed on drop.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "bible-app-test-{tag}-{}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::TempDir;
    use super::*;

    #[test]
    fn write_then_read_round_trip() {
        let tmp = TempDir::new("cache-rt");
        let cache = DiskCache::new(&tmp.0);
        assert!(cache.read("BSB/JHN/3.json").is_none());
        cache.write("BSB/JHN/3.json", r#"{"ok":true}"#).unwrap();
        assert!(cache.contains("BSB/JHN/3.json"));
        assert_eq!(cache.read("BSB/JHN/3.json").as_deref(), Some(r#"{"ok":true}"#));

        // Overwrite is atomic and leaves no temp files behind.
        cache.write("BSB/JHN/3.json", "v2").unwrap();
        assert_eq!(cache.read("BSB/JHN/3.json").as_deref(), Some("v2"));
        let leftovers: Vec<_> = fs::read_dir(tmp.0.join("BSB/JHN"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());

        cache.remove("BSB/JHN/3.json").unwrap();
        assert!(!cache.contains("BSB/JHN/3.json"));
    }

    #[test]
    fn rejects_path_traversal_keys() {
        let tmp = TempDir::new("cache-trav");
        let cache = DiskCache::new(&tmp.0);
        assert!(cache.write("../escape.json", "x").is_err());
        assert!(cache.write("a//b.json", "x").is_err());
        assert!(cache.read("../../etc/passwd").is_none());
    }

    #[test]
    fn freshness_check() {
        let tmp = TempDir::new("cache-fresh");
        let cache = DiskCache::new(&tmp.0);
        cache.write("available_translations.json", "[]").unwrap();
        assert!(
            cache
                .read_fresh("available_translations.json", Duration::from_secs(60))
                .is_some()
        );
        std::thread::sleep(Duration::from_millis(20));
        assert!(
            cache
                .read_fresh("available_translations.json", Duration::from_millis(1))
                .is_none()
        );
    }

    #[test]
    fn lists_cached_translations_and_chapters_in_canonical_order() {
        let tmp = TempDir::new("cache-list");
        let cache = DiskCache::new(&tmp.0);
        for key in [
            "BSB/ROM/8.json",
            "BSB/GEN/1.json",
            "BSB/JHN/3.json",
            "BSB/JHN/1.json",
            "BSB/books.json",
            "deu_l12/PSA/23.json",
        ] {
            cache.write(key, "{}").unwrap();
        }
        assert_eq!(cache.cached_translations(), vec!["BSB", "deu_l12"]);
        assert_eq!(
            cache.cached_chapters("BSB"),
            vec![
                ("GEN".to_string(), 1),
                ("JHN".to_string(), 1),
                ("JHN".to_string(), 3),
                ("ROM".to_string(), 8)
            ]
        );
        assert!(cache.cached_chapters("../x").is_empty());
    }

    #[test]
    fn default_config_points_at_helloao() {
        let cfg = SourceConfig::default();
        assert_eq!(cfg.api_base_url, HELLOAO_API_BASE_URL);
        assert!(!cfg.offline);
        if let Some(dir) = &cfg.cache_dir {
            assert!(dir.ends_with("bible-app/cache"));
        }
        let off = SourceConfig::offline_with_cache("/tmp/x").with_repo_mirror("file:///corpus");
        assert!(off.offline);
        assert_eq!(off.repo_mirror_base_url.as_deref(), Some("file:///corpus"));
    }
}
