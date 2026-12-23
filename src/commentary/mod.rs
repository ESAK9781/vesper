//! Commentary engine.
//!
//! Providers:
//! - [`guzik`]: David Guzik's *Enduring Word* commentary. Copyrighted, so it is
//!   **never bundled**: it is fetched live on demand and cached on the user's
//!   device only (see `data/LICENSES.md`).
//! - [`helloao`]: public-domain commentaries served by the HelloAO Free Use
//!   Bible API (Matthew Henry, Adam Clarke, JFB, John Gill, Calvin, Catena Aurea).
//! - Custom JSON URL sources configured by the user.
//!
//! [`config`] holds the user-configurable, persisted list of sources and
//! [`CommentaryManager`] ties sources, providers, caching and the offline
//! fallback together.

pub mod config;
pub mod guzik;
pub mod helloao;

use crate::platform::{
    self, fs,
    http::{Agent, FetchError, reads_any_site},
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

pub use config::{CommentaryProviderKind, CommentarySourceConfig, CommentarySources};

/// Highest verse number accepted when parsing references (Psalm 119 has 176).
pub const MAX_VERSE: u16 = 200;

// ---------------------------------------------------------------------------
// Domain models
// ---------------------------------------------------------------------------

/// One block of commentary: an optional heading, the verse range it covers
/// (if known) and its body paragraphs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CommentarySection {
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub verse_start: Option<u16>,
    #[serde(default)]
    pub verse_end: Option<u16>,
    #[serde(default)]
    pub paragraphs: Vec<String>,
}

impl CommentarySection {
    /// Inclusive verse range covered by this section, if it has one.
    pub fn verse_range(&self) -> Option<(u16, u16)> {
        let start = self.verse_start?;
        let end = self.verse_end.unwrap_or(start).max(start);
        Some((start, end))
    }

    /// True when the section is a general/introductory note (no verse range).
    pub fn is_general(&self) -> bool {
        self.verse_start.is_none()
    }

    /// True when this section's verse range overlaps `[start, end]`.
    pub fn overlaps(&self, start: u16, end: u16) -> bool {
        let (s, e) = if start <= end { (start, end) } else { (end, start) };
        match self.verse_range() {
            Some((vs, ve)) => vs <= e && s <= ve,
            None => false,
        }
    }

    /// Human-readable badge such as `v. 3` or `vv. 3–5`.
    pub fn verse_badge(&self) -> Option<String> {
        self.verse_range().map(|(s, e)| {
            if s == e {
                format!("v. {s}")
            } else {
                format!("vv. {s}\u{2013}{e}")
            }
        })
    }
}

/// Commentary for one chapter from one source.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChapterCommentary {
    pub source_id: String,
    pub source_name: String,
    pub attribution: String,
    #[serde(default)]
    pub source_url: Option<String>,
    pub book_id: String,
    pub chapter: u16,
    #[serde(default)]
    pub sections: Vec<CommentarySection>,
}

impl ChapterCommentary {
    /// Sections relevant to a single verse.
    pub fn for_verse(&self, verse: u16) -> Vec<&CommentarySection> {
        self.for_verse_range(verse, verse)
    }

    /// Sections whose verse range overlaps `[start, end]`.
    ///
    /// When no section carries a matching verse range, falls back to the
    /// general (intro / whole-chapter) sections so the panel is never empty
    /// when the source has *something* to say about the chapter.
    pub fn for_verse_range(&self, start: u16, end: u16) -> Vec<&CommentarySection> {
        let matched: Vec<&CommentarySection> = self
            .sections
            .iter()
            .filter(|s| s.overlaps(start, end))
            .collect();
        if !matched.is_empty() {
            return matched;
        }
        self.general_sections()
    }

    /// Sections without a verse range (introductions, chapter overviews).
    pub fn general_sections(&self) -> Vec<&CommentarySection> {
        self.sections.iter().filter(|s| s.is_general()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.paragraphs.is_empty())
    }
}

// ---------------------------------------------------------------------------
// Verse reference parsing (shared by providers)
// ---------------------------------------------------------------------------

/// Normalizes a book ID to upper-case USFM (`jhn` -> `JHN`).
pub fn normalize_book_id(book_id: &str) -> String {
    book_id.trim().to_ascii_uppercase()
}

/// Extracts a verse range from a commentary heading or lead-in.
///
/// Recognized forms (case-insensitive):
/// `(1-2)`, `(16)`, `1. (1-5) ...`, `a. (3–4) ...`, `(1:1-5)`, `v. 1-5`,
/// `vv. 3-4`, `ver. 7`, `Verse 1`, `Verses 1-5`.
pub fn parse_verse_reference(text: &str) -> Option<(u16, u16)> {
    let trimmed = text.trim();
    let rest = strip_outline_prefix(trimmed).trim_start();

    // Leading parenthesized range: "(1-2) The pre-existence of the Word".
    if let Some(inner) = rest.strip_prefix('(')
        && let Some(close) = inner.find(')')
        && let Some(range) = parse_range(&inner[..close])
    {
        return Some(range);
    }

    // Keyword forms anywhere: "v. 1-5", "vv. 3-4", "Verse 1", "Verses 1–5".
    let lower = trimmed.to_lowercase();
    const KEYWORDS: [&str; 6] = ["verses", "verse", "vv.", "ver.", "vv", "v."];
    for kw in KEYWORDS {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(kw) {
            let at = search_from + pos;
            search_from = at + kw.len();
            let before_ok = lower[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            if !before_ok {
                continue;
            }
            let after = &lower[at + kw.len()..];
            // Keyword must be followed by whitespace/punctuation, then a digit.
            let after = after.trim_start_matches([' ', '\u{a0}', '.', ':']);
            if !after.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let candidate: String = after
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit()
                        || matches!(c, '-' | '\u{2013}' | '\u{2014}' | ',' | ' ' | 'a' | 'b')
                })
                .collect();
            if let Some(range) = parse_range(candidate.trim_end_matches([' ', ',', '-'])) {
                return Some(range);
            }
        }
    }
    None
}

/// Strips an outline marker such as `1.`, `12.`, `a.`, `B.`, `iv.` (followed by
/// whitespace) from the start of a heading.
fn strip_outline_prefix(text: &str) -> &str {
    let Some(dot) = text.find('.') else {
        return text;
    };
    let marker = &text[..dot];
    let after = &text[dot + 1..];
    let valid_marker = !marker.is_empty()
        && marker.len() <= 5
        && (marker.chars().all(|c| c.is_ascii_digit())
            || (marker.chars().count() == 1 && marker.chars().all(|c| c.is_ascii_alphabetic()))
            || marker
                .chars()
                .all(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v' | 'x')));
    if valid_marker && after.starts_with(char::is_whitespace) {
        after
    } else {
        text
    }
}

/// Parses `1`, `1-5`, `1–5`, `1a-3b`, `1, 3`, `1:1-5`, `2:23-3:4` into an
/// inclusive verse range. Returns `None` for anything else.
fn parse_range(raw: &str) -> Option<(u16, u16)> {
    let s = raw
        .trim()
        .replace(['\u{2013}', '\u{2014}', '\u{2012}'], "-")
        .replace("&ndash;", "-");
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ',' | ' ' | ':' | 'a' | 'b' | 'c'))
    {
        return None;
    }

    let mut numbers = Vec::new();
    for part in s.split([',', '-']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        // "1:5" -> verse 5 (chapter prefix dropped).
        let verse_part = part.rsplit(':').next().unwrap_or(part);
        let digits = verse_part.trim().trim_end_matches(['a', 'b', 'c']).trim();
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n: u16 = digits.parse().ok()?;
        if n == 0 || n > MAX_VERSE {
            return None;
        }
        numbers.push(n);
    }

    let first = *numbers.first()?;
    let last = *numbers.last()?;
    // A cross-chapter range like "2:23-3:4" yields 23..4; keep the start and
    // extend to the end of the chapter rather than producing a bogus range.
    if last < first {
        if s.matches(':').count() >= 2 {
            return Some((first, MAX_VERSE));
        }
        return Some((last, first));
    }
    Some((first, last))
}

/// Splits free text into trimmed, non-empty paragraphs (one per line).
pub fn split_paragraphs(text: &str) -> Vec<String> {
    text.split('\n')
        .map(collapse_whitespace)
        .filter(|p| !p.is_empty())
        .collect()
}

/// Collapses runs of whitespace into single spaces and trims.
pub fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Local disk cache
// ---------------------------------------------------------------------------

/// Root application data directory: `dirs::data_dir()/bible-app`.
pub fn app_data_dir() -> Option<PathBuf> {
    platform::data_dir().map(|d| d.join("bible-app"))
}

/// Default commentary cache root: `dirs::data_dir()/bible-app/cache/commentary`.
pub fn default_cache_root() -> PathBuf {
    app_data_dir()
        .unwrap_or_else(|| platform::temp_dir().join("bible-app"))
        .join("cache")
        .join("commentary")
}

/// Simple file cache rooted at a directory. Keys are relative paths.
#[derive(Debug, Clone)]
pub struct CommentaryCache {
    root: PathBuf,
    /// Shared with every copy; see [`Self::retire`].
    retired: Arc<AtomicBool>,
}

impl CommentaryCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), retired: Arc::default() }
    }

    /// Stops this cache and its copies from writing, once the reader has
    /// erased everything.
    pub fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
    }

    pub fn default_location() -> Self {
        Self::new(default_cache_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_for(&self, key: &str) -> PathBuf {
        let mut path = self.root.clone();
        for part in key.split('/') {
            // Never allow a key to escape the cache root.
            let safe: String = part
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if safe.is_empty() || safe == "." || safe == ".." {
                continue;
            }
            path.push(safe);
        }
        path
    }

    pub fn get(&self, key: &str) -> Option<String> {
        fs::read_to_string(self.path_for(key)).ok()
    }

    pub fn put(&self, key: &str, contents: &str) -> Result<()> {
        if self.retired.load(Ordering::SeqCst) {
            return Ok(());
        }
        let path = self.path_for(key);
        write_atomic(&path, contents.as_bytes())
    }

    pub fn remove(&self, key: &str) -> bool {
        fs::remove_file(self.path_for(key)).is_ok()
    }
}

/// Writes a file via a temporary sibling and rename, creating parent dirs.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("renaming into {}", path.display()))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

/// Shared HTTP agent with sane timeouts for commentary fetching.
pub fn http_agent() -> Agent {
    Agent::new()
}

pub(crate) fn http_get_string(agent: &Agent, url: &str) -> Result<String> {
    agent.get_text(url)
}

/// Anything that can produce commentary for a chapter.
pub trait CommentaryProvider {
    fn fetch_chapter(&self, book_id: &str, chapter: u16) -> Result<ChapterCommentary>;
}

// ---------------------------------------------------------------------------
// Offline fallback
// ---------------------------------------------------------------------------

pub const OFFLINE_SOURCE_ID: &str = "offline-preview";
pub const OFFLINE_SOURCE_NAME: &str = "Offline Preview";
pub const OFFLINE_ATTRIBUTION: &str = "Offline preview \u{2014} brief public domain study note bundled with the app. \
Connect to the internet to load full commentary from your configured sources.";

/// Small bundled study notes for the built-in sample chapters, shown when the
/// network is unavailable. These are original, public-domain notes written for
/// this app (no copyrighted commentary text is bundled).
pub fn offline_preview(book_id: &str, chapter: u16) -> Option<ChapterCommentary> {
    let book = normalize_book_id(book_id);
    type Note = (Option<&'static str>, Option<(u16, u16)>, &'static [&'static str]);
    let notes: &[Note] = match (book.as_str(), chapter) {
        ("GEN", 1) => &[
            (
                Some("Overview"),
                None,
                &["Genesis 1 sets the foundation for all of Scripture: God alone is Creator, and everything that exists owes its being to His word."],
            ),
            (
                Some("In the beginning (1-2)"),
                Some((1, 2)),
                &["The opening verse assumes God rather than arguing for Him. Before anything else existed, God was already there, and the Spirit of God hovered over a world not yet formed or filled."],
            ),
            (
                Some("Six days of ordering and filling (3-25)"),
                Some((3, 25)),
                &["Each day follows the same rhythm: God speaks, it is so, and God sees that it is good. The first three days give form (light, sky and sea, land); the next three fill what was formed."],
            ),
            (
                Some("Humanity in God's image (26-31)"),
                Some((26, 31)),
                &["Man and woman alone are made in the image of God and given stewardship over creation. At the end of the sixth day God calls all He has made \"very good.\""],
            ),
        ],
        ("PSA", 1) => &[
            (
                Some("Overview"),
                None,
                &["Psalm 1 is the doorway to the Psalter, contrasting two ways of life and their two destinies."],
            ),
            (
                Some("The blessed man (1-3)"),
                Some((1, 3)),
                &["Blessing is described first by what the righteous avoids, then by what he loves: delighting in and meditating on the law of the LORD. Like a well-watered tree, he bears fruit in season."],
            ),
            (
                Some("The way of the wicked (4-6)"),
                Some((4, 6)),
                &["The wicked are like chaff, weightless and blown away. The LORD knows the way of the righteous, but the way of the wicked will perish."],
            ),
        ],
        ("JHN", 1) => &[
            (
                Some("Overview"),
                None,
                &["John's prologue presents Jesus as the eternal Word who was with God and was God, the source of life and light, who became flesh and dwelt among us."],
            ),
            (
                Some("The eternal Word (1-5)"),
                Some((1, 5)),
                &["\"In the beginning\" deliberately echoes Genesis 1. The Word did not begin at creation; He already was, and all things were made through Him."],
            ),
            (
                Some("The witness and the light (6-13)"),
                Some((6, 13)),
                &["John the Baptist came as a witness to the true Light. Those who receive the Word are given the right to become children of God, born of God rather than of human descent."],
            ),
            (
                Some("The Word became flesh (14-18)"),
                Some((14, 18)),
                &["The eternal Word took on real humanity, revealing the glory of the Father, full of grace and truth. No one has seen God at any time; the Son has made Him known."],
            ),
            (
                Some("The first disciples (19-51)"),
                Some((19, 51)),
                &["A chain of witnesses points to Jesus: John calls Him the Lamb of God, Andrew brings Peter, Philip finds Nathanael, and Nathanael confesses Him as Son of God and King of Israel."],
            ),
        ],
        ("ROM", 1) => &[
            (
                Some("Overview"),
                None,
                &["Romans 1 introduces Paul's gospel and begins his argument that all humanity needs the righteousness that comes from God by faith."],
            ),
            (
                Some("Paul and his gospel (1-17)"),
                Some((1, 17)),
                &["The gospel concerns God's Son, descended from David and declared Son of God by the resurrection. It is the power of God for salvation to everyone who believes, for in it the righteousness of God is revealed from faith to faith."],
            ),
            (
                Some("The wrath of God revealed (18-32)"),
                Some((18, 32)),
                &["Creation makes God's power and nature plain, yet people suppressed the truth and exchanged the glory of God for idols. God gave them over to what they desired, showing the depth of human need."],
            ),
        ],
        _ => return None,
    };

    Some(ChapterCommentary {
        source_id: OFFLINE_SOURCE_ID.into(),
        source_name: OFFLINE_SOURCE_NAME.into(),
        attribution: OFFLINE_ATTRIBUTION.into(),
        source_url: None,
        book_id: book,
        chapter,
        sections: notes
            .iter()
            .map(|(heading, range, paragraphs)| CommentarySection {
                heading: heading.map(str::to_string),
                verse_start: range.map(|r| r.0),
                verse_end: range.map(|r| r.1),
                paragraphs: paragraphs.iter().map(|p| p.to_string()).collect(),
            })
            .collect(),
    })
}

// ---------------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------------

/// Owns the configured sources, the cache and the HTTP agent; dispatches
/// fetches to the right provider. Cheap to clone, so a background fetch can
/// work from its own copy without holding the shared lock.
#[derive(Clone)]
pub struct CommentaryManager {
    sources: CommentarySources,
    config_path: Option<PathBuf>,
    cache: CommentaryCache,
    agent: Agent,
}

impl CommentaryManager {
    /// Loads sources from `dirs::data_dir()/bible-app/commentary_sources.json`
    /// (falling back to defaults) and caches under the default cache root.
    pub fn load_default() -> Self {
        let config_path = config::default_config_path();
        let sources = config_path
            .as_deref()
            .map(CommentarySources::load_or_default)
            .unwrap_or_default();
        Self {
            sources,
            config_path,
            cache: CommentaryCache::default_location(),
            agent: http_agent(),
        }
    }

    /// Builds a manager with explicit paths. `config_path = None` keeps the
    /// configuration in memory only.
    pub fn with_paths(config_path: Option<PathBuf>, cache_root: impl Into<PathBuf>) -> Self {
        let sources = config_path
            .as_deref()
            .map(CommentarySources::load_or_default)
            .unwrap_or_default();
        Self {
            sources,
            config_path,
            cache: CommentaryCache::new(cache_root),
            agent: http_agent(),
        }
    }

    pub fn sources(&self) -> &CommentarySources {
        &self.sources
    }

    pub fn cache(&self) -> &CommentaryCache {
        &self.cache
    }

    pub fn config_path(&self) -> Option<&Path> {
        self.config_path.as_deref()
    }

    /// Enabled sources in priority order.
    pub fn enabled_sources(&self) -> Vec<&CommentarySourceConfig> {
        self.sources.enabled()
    }

    /// The source to show by default (highest-priority enabled source).
    pub fn default_source(&self) -> Option<&CommentarySourceConfig> {
        self.sources.enabled().into_iter().next()
    }

    /// Persists the configuration (no-op for in-memory managers).
    pub fn save(&self) -> Result<()> {
        match &self.config_path {
            Some(path) => self.sources.save(path),
            None => Ok(()),
        }
    }

    pub fn add_source(&mut self, source: CommentarySourceConfig) -> Result<()> {
        self.sources.add(source)?;
        self.save()
    }

    pub fn remove_source(&mut self, id: &str) -> Result<CommentarySourceConfig> {
        let removed = self
            .sources
            .remove(id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?;
        self.save()?;
        Ok(removed)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.sources.set_enabled(id, enabled)?;
        self.save()
    }

    pub fn toggle_source(&mut self, id: &str) -> Result<bool> {
        let now = self.sources.toggle(id)?;
        self.save()?;
        Ok(now)
    }

    pub fn move_source(&mut self, id: &str, new_index: usize) -> Result<()> {
        self.sources.move_to(id, new_index)?;
        self.save()
    }

    pub fn reset_to_defaults(&mut self) -> Result<()> {
        self.sources = CommentarySources::default();
        self.save()
    }

    /// Returns cached commentary only (never touches the network).
    pub fn cached(&self, source_id: &str, book_id: &str, chapter: u16) -> Option<ChapterCommentary> {
        let source = self.sources.get(source_id)?;
        match source.provider {
            CommentaryProviderKind::EnduringWord => {
                guzik::EnduringWordProvider::new(self.agent.clone(), self.cache.clone())
                    .cached(book_id, chapter)
            }
            CommentaryProviderKind::HelloAo => helloao::HelloAoProvider::new(
                self.agent.clone(),
                self.cache.clone(),
                &source.id,
                &source.name,
            )
            .cached(book_id, chapter),
            CommentaryProviderKind::CustomJsonUrl => {
                CustomJsonProvider::new(self.agent.clone(), self.cache.clone(), source.clone())
                    .ok()?
                    .cached(book_id, chapter)
            }
        }
    }

    /// Whether a source can be used on this platform. Enduring Word serves web
    /// pages that browsers may not read from another site.
    pub fn is_available(source: &CommentarySourceConfig) -> bool {
        source.provider != CommentaryProviderKind::EnduringWord || reads_any_site()
    }

    /// What to tell readers of the web version about sources it leaves out.
    pub fn missing_note() -> Option<&'static str> {
        (!reads_any_site()).then_some(
            "Enduring Word is in the Vesper apps for computers and Android. Its site cannot be read from a browser.",
        )
    }

    /// Downloads a chapter into the cache if it is not there yet, so that
    /// [`Self::fetch`] finds it. Only does anything in the browser, where
    /// blocking code cannot reach the network itself.
    #[cfg_attr(not(target_family = "wasm"), allow(unused_variables, clippy::unused_async))]
    pub async fn ensure_cached(&self, source_id: &str, book_id: &str, chapter: u16) {
        #[cfg(target_family = "wasm")]
        if self.cached(source_id, book_id, chapter).is_none()
            && let Some(source) = self.sources.get(source_id)
            && let Some((url, key)) = self.raw_document(source, book_id, chapter)
            && let Ok(body) = platform::http::fetch_text(&url).await
        {
            // The cache holds Enduring Word already taken out of its web page.
            let document = match source.provider {
                CommentaryProviderKind::EnduringWord => {
                    let commentary = guzik::chapter_from_html(&body, book_id, chapter);
                    match serde_json::to_string(&commentary) {
                        Ok(json) if !commentary.is_empty() => json,
                        _ => return,
                    }
                }
                _ => body,
            };
            let _ = self.cache.put(&key, &document);
        }
    }

    /// Address and cache key of the document behind a chapter.
    #[cfg(target_family = "wasm")]
    fn raw_document(
        &self,
        source: &CommentarySourceConfig,
        book_id: &str,
        chapter: u16,
    ) -> Option<(String, String)> {
        let (agent, cache) = (self.agent.clone(), self.cache.clone());
        match source.provider {
            CommentaryProviderKind::EnduringWord => Some((
                guzik::chapter_url(book_id, chapter)?,
                guzik::EnduringWordProvider::cache_key(book_id, chapter),
            )),
            CommentaryProviderKind::HelloAo => Some((
                helloao::chapter_url(&source.id, book_id, chapter),
                helloao::HelloAoProvider::new(agent, cache, &source.id, &source.name)
                    .cache_key(book_id, chapter),
            )),
            CommentaryProviderKind::CustomJsonUrl => {
                let provider = CustomJsonProvider::new(agent, cache, source.clone()).ok()?;
                Some((provider.url_for(book_id, chapter), provider.cache_key(book_id, chapter)))
            }
        }
    }

    /// Fetches commentary from a configured source (cache first, then network).
    pub fn fetch(&self, source_id: &str, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        let source = self
            .sources
            .get(source_id)
            .ok_or_else(|| anyhow!("no commentary source with id '{source_id}'"))?;
        self.fetch_from(source, book_id, chapter)
    }

    /// Fetches from an explicit source configuration.
    pub fn fetch_from(
        &self,
        source: &CommentarySourceConfig,
        book_id: &str,
        chapter: u16,
    ) -> Result<ChapterCommentary> {
        if chapter == 0 {
            bail!("chapter numbers start at 1");
        }
        match source.provider {
            CommentaryProviderKind::EnduringWord => {
                guzik::EnduringWordProvider::new(self.agent.clone(), self.cache.clone())
                    .fetch_chapter(book_id, chapter)
            }
            CommentaryProviderKind::HelloAo => helloao::HelloAoProvider::new(
                self.agent.clone(),
                self.cache.clone(),
                &source.id,
                &source.name,
            )
            .fetch_chapter(book_id, chapter),
            CommentaryProviderKind::CustomJsonUrl => {
                CustomJsonProvider::new(self.agent.clone(), self.cache.clone(), source.clone())?
                    .fetch_chapter(book_id, chapter)
            }
        }
    }

    /// Like [`fetch`](Self::fetch) but substitutes the bundled offline preview
    /// note (when one exists for the chapter) if the source is out of reach,
    /// and explains failures in words for the reader.
    pub fn fetch_or_offline(
        &self,
        source_id: &str,
        book_id: &str,
        chapter: u16,
    ) -> Result<ChapterCommentary> {
        match self.fetch(source_id, book_id, chapter) {
            Ok(c) => Ok(c),
            Err(err) => {
                log::warn!("commentary {source_id} {book_id} {chapter}: {err:#}");
                let source = self.sources.get(source_id);
                let name = source.map_or("This commentary", |s| s.name.as_str());
                match err.downcast_ref::<FetchError>() {
                    Some(FetchError::NotFound) => Err(anyhow!("{name} has no notes on this chapter.")),
                    Some(FetchError::Unreachable) => {
                        offline_preview(book_id, chapter).ok_or_else(|| {
                            let custom = source
                                .is_some_and(|s| s.provider == CommentaryProviderKind::CustomJsonUrl);
                            if custom && !reads_any_site() {
                                anyhow!("{name} couldn’t be reached. Its site may not allow web pages to read it.")
                            } else {
                                anyhow!("{name} couldn’t be reached. Check your connection.")
                            }
                        })
                    }
                    None => offline_preview(book_id, chapter).ok_or(err),
                }
            }
        }
    }

    /// Tries every enabled source in priority order, returning the first
    /// success, then the offline preview.
    pub fn fetch_first_available(&self, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        let mut last_err = None;
        for source in self.sources.enabled() {
            match self.fetch_from(source, book_id, chapter) {
                Ok(c) if !c.is_empty() => return Ok(c),
                Ok(_) => {}
                Err(e) => last_err = Some(e),
            }
        }
        offline_preview(book_id, chapter).ok_or_else(|| {
            last_err.unwrap_or_else(|| anyhow!("no enabled commentary sources"))
        })
    }

    /// Lists commentaries available from the HelloAO API (cached).
    pub fn available_helloao_commentaries(&self) -> Result<Vec<helloao::HelloAoCommentaryInfo>> {
        helloao::fetch_available_commentaries(&self.agent, &self.cache)
    }
}

// ---------------------------------------------------------------------------
// Custom JSON URL provider
// ---------------------------------------------------------------------------

/// Fetches commentary from a user-supplied URL template. Placeholders:
/// `{book}` (upper-case USFM, e.g. `JHN`), `{book_lower}` (`jhn`) and
/// `{chapter}`. The response may be either this app's [`ChapterCommentary`]
/// JSON or HelloAO's chapter commentary JSON.
pub struct CustomJsonProvider {
    agent: Agent,
    cache: CommentaryCache,
    source: CommentarySourceConfig,
    template: String,
}

impl CustomJsonProvider {
    pub fn new(
        agent: Agent,
        cache: CommentaryCache,
        source: CommentarySourceConfig,
    ) -> Result<Self> {
        let template = source
            .url_template
            .clone()
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| anyhow!("custom source '{}' has no url_template", source.id))?;
        Ok(Self {
            agent,
            cache,
            source,
            template,
        })
    }

    pub fn url_for(&self, book_id: &str, chapter: u16) -> String {
        expand_url_template(&self.template, book_id, chapter)
    }

    fn cache_key(&self, book_id: &str, chapter: u16) -> String {
        format!(
            "custom/{}/{}/{}.json",
            self.source.id,
            normalize_book_id(book_id),
            chapter
        )
    }

    pub fn cached(&self, book_id: &str, chapter: u16) -> Option<ChapterCommentary> {
        let raw = self.cache.get(&self.cache_key(book_id, chapter))?;
        self.parse(&raw, book_id, chapter).ok()
    }

    pub fn parse(&self, raw: &str, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        parse_custom_json(raw, &self.source, book_id, chapter, &self.url_for(book_id, chapter))
    }
}

impl CommentaryProvider for CustomJsonProvider {
    fn fetch_chapter(&self, book_id: &str, chapter: u16) -> Result<ChapterCommentary> {
        if let Some(c) = self.cached(book_id, chapter) {
            return Ok(c);
        }
        let url = self.url_for(book_id, chapter);
        let raw = http_get_string(&self.agent, &url)?;
        let parsed = self.parse(&raw, book_id, chapter)?;
        let _ = self.cache.put(&self.cache_key(book_id, chapter), &raw);
        Ok(parsed)
    }
}

/// Expands `{book}`, `{book_lower}` and `{chapter}` placeholders.
pub fn expand_url_template(template: &str, book_id: &str, chapter: u16) -> String {
    let book = normalize_book_id(book_id);
    template
        .replace("{book_lower}", &book.to_ascii_lowercase())
        .replace("{book}", &book)
        .replace("{chapter}", &chapter.to_string())
}

/// Parses a custom source response: native [`ChapterCommentary`] JSON first,
/// then HelloAO chapter JSON.
pub fn parse_custom_json(
    raw: &str,
    source: &CommentarySourceConfig,
    book_id: &str,
    chapter: u16,
    url: &str,
) -> Result<ChapterCommentary> {
    if let Ok(mut native) = serde_json::from_str::<ChapterCommentary>(raw) {
        if native.source_id.is_empty() {
            native.source_id = source.id.clone();
        }
        if native.source_name.is_empty() {
            native.source_name = source.name.clone();
        }
        if native.book_id.is_empty() {
            native.book_id = normalize_book_id(book_id);
        }
        if native.chapter == 0 {
            native.chapter = chapter;
        }
        if native.source_url.is_none() {
            native.source_url = Some(url.to_string());
        }
        return Ok(native);
    }
    let mut parsed = helloao::parse_chapter_json(raw, &source.id, &source.name, false)
        .context("custom source returned unrecognized JSON")?;
    parsed.attribution = format!("{} \u{2014} {}", source.name, url);
    parsed.source_url = Some(url.to_string());
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn section(start: Option<u16>, end: Option<u16>) -> CommentarySection {
        CommentarySection {
            heading: None,
            verse_start: start,
            verse_end: end,
            paragraphs: vec!["x".into()],
        }
    }

    fn sample() -> ChapterCommentary {
        ChapterCommentary {
            source_id: "t".into(),
            source_name: "T".into(),
            attribution: "T".into(),
            source_url: None,
            book_id: "JHN".into(),
            chapter: 1,
            sections: vec![
                section(None, None),
                section(Some(1), Some(2)),
                section(Some(3), Some(5)),
                section(Some(14), None),
                section(Some(15), Some(18)),
            ],
        }
    }

    #[test]
    fn verse_reference_parenthesized() {
        assert_eq!(parse_verse_reference("(1-2)"), Some((1, 2)));
        assert_eq!(parse_verse_reference("(16)"), Some((16, 16)));
        assert_eq!(
            parse_verse_reference("1. (1-5) The pre-existence of the Word."),
            Some((1, 5))
        );
        assert_eq!(parse_verse_reference("12. (14-19) The fourth day"), Some((14, 19)));
        assert_eq!(parse_verse_reference("a. (3\u{2013}4) Light"), Some((3, 4)));
        assert_eq!(parse_verse_reference("iv. (7) Something"), Some((7, 7)));
        assert_eq!(parse_verse_reference("(1:1-5) Opening"), Some((1, 5)));
        assert_eq!(parse_verse_reference("(1a-3b) Partial"), Some((1, 3)));
        assert_eq!(parse_verse_reference("(2:23-3:4)"), Some((23, MAX_VERSE)));
    }

    #[test]
    fn verse_reference_keywords() {
        assert_eq!(parse_verse_reference("v. 1-5"), Some((1, 5)));
        assert_eq!(parse_verse_reference("vv. 3-4"), Some((3, 4)));
        assert_eq!(parse_verse_reference("Verse 1"), Some((1, 1)));
        assert_eq!(parse_verse_reference("Verses 10\u{2013}12: the end"), Some((10, 12)));
        assert_eq!(parse_verse_reference("Notes on ver. 7"), Some((7, 7)));
        assert_eq!(parse_verse_reference("VV. 8, 9"), Some((8, 9)));
    }

    #[test]
    fn verse_reference_rejects_noise() {
        assert_eq!(parse_verse_reference("A. John: The fourth Gospel."), None);
        assert_eq!(parse_verse_reference("1. We come to the Bible knowing"), None);
        assert_eq!(parse_verse_reference("(Morris)"), None);
        assert_eq!(parse_verse_reference("(1985)"), None);
        assert_eq!(parse_verse_reference("Rev. 3 is mentioned"), None);
        assert_eq!(parse_verse_reference("conversation"), None);
        assert_eq!(parse_verse_reference(""), None);
    }

    #[test]
    fn for_verse_matches_overlapping_sections() {
        let c = sample();
        let hits = c.for_verse(4);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].verse_range(), Some((3, 5)));

        let hits = c.for_verse(14);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].verse_badge().as_deref(), Some("v. 14"));

        let hits = c.for_verse_range(2, 3);
        assert_eq!(hits.len(), 2);

        // Reversed input is tolerated.
        assert_eq!(c.for_verse_range(16, 13).len(), 2);
    }

    #[test]
    fn for_verse_falls_back_to_general_notes() {
        let c = sample();
        let hits = c.for_verse(40);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].is_general());
    }

    #[test]
    fn verse_badges() {
        assert_eq!(section(Some(3), Some(5)).verse_badge().as_deref(), Some("vv. 3\u{2013}5"));
        assert_eq!(section(Some(3), Some(3)).verse_badge().as_deref(), Some("v. 3"));
        assert_eq!(section(None, None).verse_badge(), None);
    }

    #[test]
    fn offline_preview_for_sample_chapters() {
        for (b, c) in [("gen", 1), ("PSA", 1), ("jhn", 1), ("Rom", 1)] {
            let note = offline_preview(b, c).expect("sample chapter has a note");
            assert_eq!(note.source_id, OFFLINE_SOURCE_ID);
            assert!(note.attribution.to_lowercase().contains("offline preview"));
            assert!(note.attribution.to_lowercase().contains("public domain"));
            assert!(!note.is_empty());
            assert!(!note.general_sections().is_empty());
        }
        assert!(offline_preview("JHN", 1).unwrap().for_verse(14)[0]
            .heading
            .as_deref()
            .unwrap()
            .contains("flesh"));
        assert!(offline_preview("LEV", 3).is_none());
    }

    #[test]
    fn cache_roundtrip_and_key_sanitizing() {
        let root = std::env::temp_dir().join(format!(
            "bible-app-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache = CommentaryCache::new(&root);
        assert!(cache.get("guzik/JHN-1.json").is_none());
        cache.put("guzik/JHN-1.json", "{}").unwrap();
        assert_eq!(cache.get("guzik/JHN-1.json").as_deref(), Some("{}"));
        assert!(cache.path_for("../../etc/passwd").starts_with(&root));
        assert!(cache.remove("guzik/JHN-1.json"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn url_template_expansion() {
        assert_eq!(
            expand_url_template("https://x.test/{book}/{book_lower}/{chapter}.json", "jhn", 3),
            "https://x.test/JHN/jhn/3.json"
        );
    }

    #[test]
    fn custom_json_accepts_native_and_helloao_formats() {
        let source = CommentarySourceConfig::custom("mine", "My Notes", "https://x.test/{book}/{chapter}");
        let native = r#"{"source_id":"","source_name":"","attribution":"Me","book_id":"","chapter":0,
            "sections":[{"heading":"Intro","paragraphs":["Hello"]}]}"#;
        let c = parse_custom_json(native, &source, "jhn", 3, "u").unwrap();
        assert_eq!(c.source_id, "mine");
        assert_eq!(c.book_id, "JHN");
        assert_eq!(c.chapter, 3);
        assert_eq!(c.sections[0].paragraphs, vec!["Hello"]);

        let hello = r#"{"book":{"id":"JHN"},"chapter":{"number":3,"content":[
            {"type":"verse","number":16,"content":["For God so loved"]}]}}"#;
        let c = parse_custom_json(hello, &source, "jhn", 3, "u").unwrap();
        assert_eq!(c.for_verse(16).len(), 1);
        assert_eq!(c.source_name, "My Notes");

        assert!(parse_custom_json("not json", &source, "jhn", 3, "u").is_err());
    }

    #[test]
    fn manager_crud_persists_and_dispatches() {
        let dir = std::env::temp_dir().join(format!(
            "bible-app-mgr-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cfg = dir.join("commentary_sources.json");
        let mut m = CommentaryManager::with_paths(Some(cfg.clone()), dir.join("cache"));
        assert!(m.default_source().is_none(), "commentaries start opt-in");

        m.add_source(CommentarySourceConfig::custom("mine", "Mine", "http://127.0.0.1:9/{book}/{chapter}"))
            .unwrap();
        // Opt in to Enduring Word, then disable it again
        assert!(m.toggle_source(guzik::GUZIK_SOURCE_ID).unwrap());
        assert_eq!(m.default_source().unwrap().id, guzik::GUZIK_SOURCE_ID);
        assert!(!m.toggle_source(guzik::GUZIK_SOURCE_ID).unwrap());
        m.move_source("mine", 0).unwrap();
        assert_eq!(m.default_source().unwrap().id, "mine");

        // Reload from disk.
        let m2 = CommentaryManager::with_paths(Some(cfg.clone()), dir.join("cache"));
        assert_eq!(m2.default_source().unwrap().id, "mine");
        assert!(!m2.sources().get(guzik::GUZIK_SOURCE_ID).unwrap().enabled);

        // Unknown source is an error; network failure on a sample chapter
        // falls back to the offline preview.
        assert!(m2.fetch("nope", "JHN", 1).is_err());
        let offline = m2.fetch_or_offline("mine", "JHN", 1).unwrap();
        assert_eq!(offline.source_id, OFFLINE_SOURCE_ID);
        assert!(m2.fetch_or_offline("mine", "LEV", 9).is_err());

        // Cached custom data is served without the network.
        let key = "custom/mine/LEV/9.json";
        m2.cache()
            .put(key, r#"{"source_id":"mine","source_name":"Mine","attribution":"a","book_id":"LEV","chapter":9,"sections":[]}"#)
            .unwrap();
        assert_eq!(m2.fetch("mine", "lev", 9).unwrap().chapter, 9);
        assert!(m2.cached("mine", "LEV", 9).is_some());

        let mut m3 = m2;
        m3.remove_source("mine").unwrap();
        assert!(m3.remove_source("mine").is_err());
        m3.reset_to_defaults().unwrap();
        assert!(m3.default_source().is_none());
        assert_eq!(m3.sources().all()[0].id, guzik::GUZIK_SOURCE_ID);
        let _ = fs::remove_dir_all(&dir);
    }
}
