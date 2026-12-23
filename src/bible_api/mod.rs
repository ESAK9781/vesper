//! Dynamic Bible text access: HelloAO API, repo-hosted Public Domain mirror,
//! local disk cache, and a bundled offline starter library.
//!
//! Lookup order for a chapter:
//! 1. in-memory memo
//! 2. local disk cache (`dirs::data_dir()/bible-app/cache/`)
//! 3. bundled starter chapters (EN / DE / LA, compiled in)
//! 4. repo mirror (`repo_mirror_base_url`, HelloAO layout — e.g. `data/corpus/`)
//! 5. HelloAO API (`https://bible.helloao.org/api/`)
//!
//! Anything fetched from 4 or 5 is written to the disk cache, so it loads
//! instantly (and offline) next time.
//!
//! All loading methods are blocking. [`BibleSource`] is `Send + Sync` and
//! shared through an `Arc`, so UI code can grab [`DynamicBibleRepository::source`]
//! and call it from a background executor, then apply results on the UI thread
//! (see [`BibleSource::prepare_translation`] / [`DynamicBibleRepository::apply_translation`]).

pub mod bundled;
pub mod cache;
pub mod catalog;
pub mod helloao;
pub mod red_letters;
pub mod search;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};

use crate::data::BibleRepository;
use crate::models::{Book, Chapter, Testament, TranslationInfo};
use serde::{Deserialize, Serialize};

pub use bundled::DEFAULT_TRANSLATION_ID;
pub use cache::{DiskCache, SourceConfig};
pub use catalog::CatalogEntry;
pub use search::{SearchFilter, SearchHit};
pub use helloao::{CompleteText, HELLOAO_API_BASE_URL, HelloAoClient, ParsedChapter};

/// Where a loaded document came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    Memory,
    DiskCache,
    Bundled,
    RepoMirror,
    Network,
}

impl Origin {
    /// `true` when the data was available without any network access.
    pub fn is_local(self) -> bool {
        !matches!(self, Origin::Network)
    }
}

/// Books one translation takes from another in the same language because it
/// does not have them itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loan {
    pub from: TranslationInfo,
    pub books: Vec<Book>,
}

impl Loan {
    pub fn has(&self, book_id: &str) -> bool {
        self.books.iter().any(|b| b.id.eq_ignore_ascii_case(book_id))
    }
}

/// A translation's own books with the lent ones in their places: Old
/// Testament, deuterocanonical books, New Testament.
pub fn with_loans(own: &[Book], loans: &[Loan]) -> Vec<Book> {
    let mut books = own.to_vec();
    if loans.is_empty() {
        return books;
    }
    for book in loans.iter().flat_map(|l| &l.books) {
        if !books.iter().any(|b| b.id == book.id) {
            books.push(book.clone());
        }
    }
    books.sort_by_key(|b| {
        let part = match b.testament {
            Testament::Old => 0,
            Testament::Deuterocanon => 1,
            Testament::New => 2,
        };
        (part, helloao::canonical_book_order(&b.id))
    });
    books
}

type ChapterKey = (String, String, u16);

/// Thread-safe, shareable access to every Bible data source.
pub struct BibleSource {
    config: SourceConfig,
    cache: Option<DiskCache>,
    mirror: Option<HelloAoClient>,
    api: HelloAoClient,
    memo: Mutex<HashMap<ChapterKey, Chapter>>,
    /// Whole translations, downloaded in the background so that every chapter
    /// opens at once, offline too, and search covers the entire Bible.
    complete: Mutex<HashMap<String, Arc<CompleteText>>>,
    indexes: Mutex<HashMap<String, Arc<Vec<IndexedVerse>>>>,
    /// Set once the reader has erased everything, so that a download still
    /// under way leaves nothing behind.
    retired: AtomicBool,
}

struct IndexedVerse {
    hit: SearchHit,
    folded: String,
}

impl std::fmt::Debug for BibleSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BibleSource")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl BibleSource {
    pub fn new(config: SourceConfig) -> Self {
        let cache = config.cache_dir.clone().map(DiskCache::new);
        let mirror = config
            .repo_mirror_base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(HelloAoClient::with_base_url);
        let api = HelloAoClient::with_base_url(&config.api_base_url);
        Self {
            config,
            cache,
            mirror,
            api,
            memo: Mutex::new(HashMap::new()),
            complete: Mutex::new(HashMap::new()),
            indexes: Mutex::new(HashMap::new()),
            retired: AtomicBool::new(false),
        }
    }

    pub fn config(&self) -> &SourceConfig {
        &self.config
    }

    pub fn cache(&self) -> Option<&DiskCache> {
        self.cache.as_ref()
    }

    /// Stops this source from writing to the disk from now on.
    pub fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
    }

    fn mirror_usable(&self) -> Option<&HelloAoClient> {
        self.mirror
            .as_ref()
            .filter(|m| !self.config.offline || m.is_local())
    }

    fn cache_write(&self, rel: &str, body: &str) {
        if let Some(cache) = self.cache.as_ref().filter(|_| !self.retired.load(Ordering::SeqCst)) {
            // Caching is best-effort; a read-only disk must not break reading.
            let _ = cache.write(rel, body);
        }
    }

    /// Fetches a raw document from mirror then API, caching it on success.
    /// `validate` must succeed for a body to be accepted and cached.
    fn fetch_remote<T>(
        &self,
        rel: &str,
        validate: impl Fn(&str) -> Result<T>,
    ) -> Result<(T, Origin)> {
        let mut errors: Vec<String> = Vec::new();
        if let Some(mirror) = self.mirror_usable() {
            match mirror.fetch_raw(rel).and_then(|b| validate(&b).map(|v| (v, b))) {
                Ok((value, body)) => {
                    self.cache_write(rel, &body);
                    return Ok((value, Origin::RepoMirror));
                }
                Err(e) => errors.push(format!("mirror: {e}")),
            }
        }
        if !self.config.offline {
            match self.api.fetch_raw(rel).and_then(|b| validate(&b).map(|v| (v, b))) {
                Ok((value, body)) => {
                    self.cache_write(rel, &body);
                    return Ok((value, Origin::Network));
                }
                Err(e) => errors.push(format!("api: {e}")),
            }
        } else {
            errors.push("offline mode".into());
        }
        Err(anyhow!("could not load {rel}: {}", errors.join("; ")))
    }

    /// Downloads a document into the cache if it is not there yet. Only does
    /// anything in the browser, where the blocking loaders below cannot reach
    /// the network themselves.
    #[cfg_attr(not(target_family = "wasm"), allow(unused_variables, clippy::unused_async))]
    async fn ensure_cached(&self, rel: &str) {
        #[cfg(target_family = "wasm")]
        if let Some(cache) = &self.cache
            && !cache.contains(rel)
            && let Ok(body) =
                crate::platform::http::fetch_text(&format!("{}/{rel}", self.config.api_base_url))
                    .await
        {
            self.cache_write(rel, &body);
        }
    }

    /// Makes a chapter available to [`Self::load_chapter`] in the browser.
    pub async fn ensure_chapter(&self, translation_id: &str, book_id: &str, chapter: u16) {
        if self
            .load_chapter_local(translation_id, book_id, chapter)
            .is_none()
            && let Ok(rel) = helloao::chapter_path(translation_id, book_id, chapter)
        {
            self.ensure_cached(&rel).await;
        }
    }

    /// Makes a whole translation available to [`Self::load_complete`] in the browser.
    pub async fn ensure_complete(&self, translation_id: &str) {
        if !self.has_complete(translation_id)
            && let Ok(rel) = helloao::complete_path(translation_id)
        {
            self.ensure_cached(&rel).await;
        }
    }

    /// Makes a book list available to [`Self::prepare_translation`] in the browser.
    pub async fn ensure_books(&self, translation_id: &str) {
        if bundled::bundled_translation(translation_id).is_none()
            && let Ok(rel) = helloao::books_path(translation_id)
        {
            self.ensure_cached(&rel).await;
        }
    }

    /// Makes the catalog available to [`Self::list_translations`] in the browser.
    pub async fn ensure_catalog(&self) {
        self.ensure_cached(&helloao::translations_path()).await;
    }

    /// All available translations (1,500+ when online).
    ///
    /// Uses a fresh cached index, else the network (API, then mirror), else a
    /// stale cached index. Bundled translations are always included.
    pub fn list_catalog(&self) -> Result<Vec<CatalogEntry>> {
        let rel = helloao::translations_path();
        let ttl = self.config.translations_ttl;
        let from_fresh_cache = self
            .cache
            .as_ref()
            .and_then(|c| c.read_fresh(&rel, ttl))
            .and_then(|b| helloao::parse_catalog(&b).ok());

        let mut list = match from_fresh_cache {
            Some(list) => list,
            None => {
                let api_first = || -> Result<Vec<CatalogEntry>> {
                    if self.config.offline {
                        return Err(anyhow!("offline"));
                    }
                    let body = self.api.fetch_raw(&rel)?;
                    let list = helloao::parse_catalog(&body)?;
                    self.cache_write(&rel, &body);
                    Ok(list)
                };
                api_first()
                    .or_else(|_| {
                        self.cache
                            .as_ref()
                            .and_then(|c| c.read(&rel))
                            .ok_or_else(|| anyhow!("no cached translation index"))
                            .and_then(|b| helloao::parse_catalog(&b))
                    })
                    .or_else(|_| {
                        self.mirror_usable()
                            .ok_or_else(|| anyhow!("no mirror"))
                            .and_then(|m| m.catalog())
                    })
                    .unwrap_or_default()
            }
        };

        // What Vesper itself calls the translations it ships with.
        let bundled = bundled::bundled_catalog();
        for entry in &mut list {
            if let Some(ours) = bundled.iter().find(|b| b.info.id.eq_ignore_ascii_case(&entry.info.id)) {
                *entry = ours.clone();
            }
        }
        let known: HashSet<String> = list.iter().map(|t| t.info.id.to_ascii_lowercase()).collect();
        let missing: Vec<CatalogEntry> = bundled
            .into_iter()
            .filter(|t| !known.contains(&t.info.id.to_ascii_lowercase()))
            .collect();
        list.splice(0..0, missing);
        Ok(list)
    }

    /// The translations of [`Self::list_catalog`] without the details.
    pub fn list_translations(&self) -> Result<Vec<TranslationInfo>> {
        Ok(self.list_catalog()?.into_iter().map(|e| e.info).collect())
    }

    /// Translations whose language matches an ISO 639-3 code (e.g. `deu`).
    pub fn translations_for_language(&self, language: &str) -> Result<Vec<TranslationInfo>> {
        Ok(self
            .list_translations()?
            .into_iter()
            .filter(|t| t.language.eq_ignore_ascii_case(language))
            .collect())
    }

    /// Loads translation metadata and its book list, ready to be applied via
    /// [`DynamicBibleRepository::apply_translation`]. Blocking.
    pub fn prepare_translation(&self, translation_id: &str) -> Result<(TranslationInfo, Vec<Book>)> {
        let rel = helloao::books_path(translation_id)?;
        let parse = |body: &str| -> Result<(Option<TranslationInfo>, Vec<Book>)> {
            let books = helloao::parse_books(body)?;
            if books.is_empty() {
                return Err(anyhow!("empty book list"));
            }
            Ok((helloao::parse_embedded_translation(body), books))
        };

        let cached = self
            .cache
            .as_ref()
            .and_then(|c| c.read(&rel))
            .and_then(|b| parse(&b).ok());
        let (embedded, books) = match cached {
            Some(found) => found,
            None => match bundled::bundled_translation(translation_id) {
                Some(b) => (Some(b.info.clone()), b.books.clone()),
                None => self.fetch_remote(&rel, parse)?.0,
            },
        };

        // Prefer curated bundled metadata (codes like "KJV"), then the
        // metadata embedded in books.json, then a minimal fallback.
        let info = bundled::bundled_translation(translation_id)
            .map(|b| b.info.clone())
            .or(embedded)
            .unwrap_or_else(|| TranslationInfo {
                id: translation_id.to_string(),
                code: translation_id.to_string(),
                name: translation_id.to_string(),
                language: String::new(),
                language_name: String::new(),
            });
        Ok((info, books))
    }

    /// Book list of a translation.
    pub fn load_books(&self, translation_id: &str) -> Result<Vec<Book>> {
        self.prepare_translation(translation_id).map(|(_, b)| b)
    }

    /// Whether every chapter of a translation can be opened without waiting.
    pub fn has_complete(&self, translation_id: &str) -> bool {
        self.complete
            .lock()
            .is_ok_and(|c| c.contains_key(translation_id))
    }

    /// Loads a whole translation, from the disk cache if it was downloaded
    /// before. Blocking.
    pub fn load_complete(&self, translation_id: &str) -> Result<()> {
        if self.has_complete(translation_id) {
            return Ok(());
        }
        let rel = helloao::complete_path(translation_id)?;
        let parse = |body: &str| CompleteText::parse(translation_id, body);
        let cached = self
            .cache
            .as_ref()
            .and_then(|c| c.read(&rel))
            .and_then(|b| parse(&b).ok());
        let text = match cached {
            Some(text) => text,
            None => self.fetch_remote(&rel, parse)?.0,
        };
        if crate::platform::IS_WEB
            && let Some(cache) = &self.cache
        {
            // The parsed copy stays in memory, so the raw one need not.
            let _ = cache.remove(&rel);
        }
        if let Ok(mut complete) = self.complete.lock() {
            complete.insert(translation_id.to_string(), Arc::new(text));
        }
        Ok(())
    }

    fn complete_text(&self, translation_id: &str) -> Option<Arc<CompleteText>> {
        self.complete.lock().ok()?.get(translation_id).cloned()
    }

    /// Finds verses containing every word of `query`, or with `filter.phrase`
    /// the words just as they are, among the books that `allows` lets through.
    /// Those with the exact phrase come first, and then the order of the Bible.
    /// Covers the whole translation once [`Self::load_complete`] has run, and
    /// otherwise the chapters at hand. Blocking.
    pub fn search_translation(
        &self,
        translation_id: &str,
        query: &str,
        filter: &SearchFilter,
        allows: impl Fn(&str) -> bool,
        limit: usize,
    ) -> Vec<SearchHit> {
        let phrase = fold(query.trim());
        let words: Vec<&str> = phrase.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let allows = |book: &str| filter.allows(book) && allows(book);
        let Some(complete) = self.complete_text(translation_id) else {
            let mut hits = self.search_text(query, Some(translation_id), None, usize::MAX);
            for hit in &mut hits {
                hit.exact = fold(&hit.text).contains(&phrase);
            }
            hits.retain(|h| allows(&h.book_id) && (h.exact || !filter.phrase));
            hits.sort_by_key(|h| !h.exact);
            hits.truncate(limit);
            return hits;
        };
        let known = self
            .indexes
            .lock()
            .ok()
            .and_then(|i| i.get(translation_id).cloned());
        let index = known.unwrap_or_else(|| {
            let built: Arc<Vec<IndexedVerse>> = Arc::new(
                complete
                    .chapters()
                    .flat_map(|chapter| {
                        let (book_id, book_name) = (chapter.book_id, chapter.book_name);
                        chapter.verses.into_iter().map(move |verse| IndexedVerse {
                            folded: fold(&verse.text),
                            hit: SearchHit {
                                translation_id: translation_id.to_string(),
                                book_id: book_id.clone(),
                                book_name: book_name.clone(),
                                chapter: chapter.number,
                                verse: verse.number,
                                text: verse.text,
                                exact: false,
                            },
                        })
                    })
                    .collect(),
            );
            if let Ok(mut indexes) = self.indexes.lock() {
                indexes.insert(translation_id.to_string(), built.clone());
            }
            built
        });

        let mut exact = Vec::new();
        let mut loose = Vec::new();
        for v in index.iter().filter(|v| allows(&v.hit.book_id)) {
            if v.folded.contains(&phrase) {
                exact.push(SearchHit { exact: true, ..v.hit.clone() });
                if exact.len() == limit {
                    break;
                }
            } else if !filter.phrase
                && loose.len() < limit
                && words.iter().all(|w| v.folded.contains(w))
            {
                loose.push(v.hit.clone());
            }
        }
        exact.append(&mut loose);
        exact.truncate(limit);
        exact
    }

    /// Loads a chapter from local sources only (memory, disk cache, or bundled).
    /// Never touches the network, so it is safe to call synchronously on the UI thread.
    pub fn load_chapter_local(
        &self,
        translation_id: &str,
        book_id: &str,
        chapter: u16,
    ) -> Option<Chapter> {
        let book = helloao::normalize_book_id(book_id);
        let key: ChapterKey = (translation_id.to_string(), book.clone(), chapter);
        if let Some(c) = self.memo.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return Some(c);
        }
        let rel = helloao::chapter_path(translation_id, &book, chapter).ok()?;
        let mut loaded = self
            .cache
            .as_ref()
            .and_then(|c| c.read(&rel))
            .and_then(|b| helloao::parse_chapter(&b).ok())
            .or_else(|| bundled::bundled_chapter(translation_id, &book, chapter))
            .or_else(|| self.complete_text(translation_id)?.chapter(&book, chapter))?;
        if loaded.book_id.is_empty() {
            loaded.book_id = book;
        }
        if let Ok(mut memo) = self.memo.lock() {
            memo.insert(key, loaded.clone());
        }
        Some(loaded)
    }

    /// Loads a chapter (see module docs for lookup order). Blocking.
    pub fn load_chapter(&self, translation_id: &str, book_id: &str, chapter: u16) -> Result<Chapter> {
        self.load_chapter_with_origin(translation_id, book_id, chapter)
            .map(|(c, _)| c)
    }

    /// Like [`Self::load_chapter`], also reporting where the chapter came from.
    pub fn load_chapter_with_origin(
        &self,
        translation_id: &str,
        book_id: &str,
        chapter: u16,
    ) -> Result<(Chapter, Origin)> {
        let book = helloao::normalize_book_id(book_id);
        let key: ChapterKey = (translation_id.to_string(), book.clone(), chapter);
        if let Some(c) = self.memo.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return Ok((c, Origin::Memory));
        }

        let rel = helloao::chapter_path(translation_id, &book, chapter)?;
        let local = self
            .cache
            .as_ref()
            .and_then(|c| c.read(&rel))
            .and_then(|b| helloao::parse_chapter(&b).ok())
            .map(|c| (c, Origin::DiskCache))
            .or_else(|| {
                bundled::bundled_chapter(translation_id, &book, chapter).map(|c| (c, Origin::Bundled))
            })
            .or_else(|| {
                let text = self.complete_text(translation_id)?;
                Some((text.chapter(&book, chapter)?, Origin::DiskCache))
            });

        let (mut loaded, origin) = match local {
            Some(found) => found,
            None => self.fetch_remote(&rel, helloao::parse_chapter)?,
        };
        if loaded.book_id.is_empty() {
            loaded.book_id = book;
        }
        if let Ok(mut memo) = self.memo.lock() {
            memo.insert(key, loaded.clone());
        }
        Ok((loaded, origin))
    }

    /// Loads a chapter with headings and footnotes (cache, mirror or API
    /// only — bundled starters carry plain verse text). Blocking.
    pub fn load_chapter_detailed(
        &self,
        translation_id: &str,
        book_id: &str,
        chapter: u16,
    ) -> Result<ParsedChapter> {
        let rel = helloao::chapter_path(translation_id, book_id, chapter)?;
        if let Some(parsed) = self
            .cache
            .as_ref()
            .and_then(|c| c.read(&rel))
            .and_then(|b| helloao::parse_chapter_detailed(&b).ok())
        {
            return Ok(parsed);
        }
        self.fetch_remote(&rel, helloao::parse_chapter_detailed)
            .map(|(p, _)| p)
    }

    /// Downloads a whole translation into the disk cache for offline use.
    /// `progress(done, total)` is called after each chapter. Blocking.
    pub fn download_translation(
        &self,
        translation_id: &str,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<usize> {
        let books = self.load_books(translation_id)?;
        let total: usize = books.iter().map(|b| b.chapter_count as usize).sum();
        let mut done = 0;
        for book in &books {
            for ch in 1..=book.chapter_count {
                self.load_chapter(translation_id, &book.id, ch)?;
                done += 1;
                progress(done, total);
            }
        }
        Ok(done)
    }

    /// Every chapter available without network access: bundled starters,
    /// disk-cached chapters and memoized chapters, de-duplicated.
    pub fn local_chapters(&self, translation_filter: Option<&str>) -> Vec<(String, Chapter)> {
        let wanted = |tid: &str| translation_filter.is_none_or(|f| f.eq_ignore_ascii_case(tid));
        let mut seen: HashSet<ChapterKey> = HashSet::new();
        let mut out: Vec<(String, Chapter)> = Vec::new();
        let mut push = |tid: &str, ch: Chapter, out: &mut Vec<(String, Chapter)>| {
            let key = (
                tid.to_ascii_lowercase(),
                helloao::normalize_book_id(&ch.book_id),
                ch.number,
            );
            if seen.insert(key) {
                out.push((tid.to_string(), ch));
            }
        };

        if let Some(cache) = &self.cache {
            for tid in cache.cached_translations() {
                if !wanted(&tid) {
                    continue;
                }
                for (book, n) in cache.cached_chapters(&tid) {
                    let Ok(rel) = helloao::chapter_path(&tid, &book, n) else {
                        continue;
                    };
                    if let Some(mut ch) = cache.read(&rel).and_then(|b| helloao::parse_chapter(&b).ok()) {
                        if ch.book_id.is_empty() {
                            ch.book_id = book.clone();
                        }
                        push(&tid, ch, &mut out);
                    }
                }
            }
        }
        if let Ok(memo) = self.memo.lock() {
            for ((tid, _, _), ch) in memo.iter() {
                if wanted(tid) {
                    push(tid, ch.clone(), &mut out);
                }
            }
        }
        for t in bundled::bundled_library() {
            if !wanted(&t.info.id) {
                continue;
            }
            for ch in &t.chapters {
                push(&t.info.id, ch.clone(), &mut out);
            }
        }
        out
    }

    /// Case- and accent-insensitive full-text search over every locally
    /// available chapter. All whitespace-separated terms must match.
    /// Results from `preferred_translation` sort first, then canonical order.
    pub fn search_text(
        &self,
        query: &str,
        translation_filter: Option<&str>,
        preferred_translation: Option<&str>,
        limit: usize,
    ) -> Vec<SearchHit> {
        let terms: Vec<String> = fold(query)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if terms.is_empty() || limit == 0 {
            return Vec::new();
        }

        let mut hits: Vec<SearchHit> = Vec::new();
        for (tid, chapter) in self.local_chapters(translation_filter) {
            for verse in &chapter.verses {
                let hay = fold(&verse.text);
                if terms.iter().all(|t| hay.contains(t.as_str())) {
                    hits.push(SearchHit {
                        translation_id: tid.clone(),
                        book_id: helloao::normalize_book_id(&chapter.book_id),
                        book_name: chapter.book_name.clone(),
                        chapter: chapter.number,
                        verse: verse.number,
                        text: verse.text.clone(),
                        exact: false,
                    });
                }
            }
        }

        let pref = preferred_translation.map(str::to_ascii_lowercase);
        hits.sort_by(|a, b| {
            let rank = |h: &SearchHit| pref.as_deref() != Some(h.translation_id.to_ascii_lowercase().as_str());
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.translation_id.cmp(&b.translation_id))
                .then_with(|| {
                    helloao::canonical_book_order(&a.book_id).cmp(&helloao::canonical_book_order(&b.book_id))
                })
                .then_with(|| a.book_id.cmp(&b.book_id))
                .then_with(|| a.chapter.cmp(&b.chapter))
                .then_with(|| a.verse.cmp(&b.verse))
        });
        hits.truncate(limit);
        hits
    }
}

/// Reduces text to what people type when they search: lower case, without
/// accents, ligatures, Hebrew points or Arabic vowel signs. `"caelis"` matches
/// `"cælis"`, `"λογος"` matches `"λόγος"` and `"אור"` matches `"אוֹר"`.
pub fn fold(s: &str) -> String {
    use unicode_normalization::char::decompose_canonical;

    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        for c in c.to_lowercase() {
            match c {
                'æ' => out.push_str("ae"),
                'œ' => out.push_str("oe"),
                'ß' => out.push_str("ss"),
                'ς' => out.push('σ'),
                'ٱ' => out.push('ا'),
                '’' | '‘' => out.push('\''),
                '“' | '”' => out.push('"'),
                // The Hebrew hyphen joins what a reader types as two words.
                '\u{05be}' => out.push(' '),
                _ => decompose_canonical(c, |part| {
                    if !is_pointing(part) {
                        out.push(part);
                    }
                }),
            }
        }
    }
    out
}

/// Accents and vowel points that readers leave out. Not every combining mark
/// is one: in Hindi or Thai they are letters.
fn is_pointing(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F
            | 0x0591..=0x05BD
            | 0x05BF..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x0640
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06ED
    )
}

/// A [`BibleRepository`] backed by [`BibleSource`]: dynamic HelloAO data with
/// repo mirror, disk cache and bundled offline fallback.
pub struct DynamicBibleRepository {
    source: Arc<BibleSource>,
    translation: TranslationInfo,
    own_books: Vec<Book>,
    loans: Vec<Loan>,
    /// Its own and the lent ones.
    books: Vec<Book>,
}

impl std::fmt::Debug for DynamicBibleRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DynamicBibleRepository")
            .field("translation", &self.translation.id)
            .field("books", &self.books.len())
            .finish()
    }
}

impl Default for DynamicBibleRepository {
    fn default() -> Self {
        Self::new(SourceConfig::default())
    }
}

impl DynamicBibleRepository {
    /// Creates a repository on the default bundled translation (BSB).
    /// Never touches the network, so it is safe to call on the UI thread.
    pub fn new(config: SourceConfig) -> Self {
        Self::with_source(Arc::new(BibleSource::new(config)))
    }

    /// Creates a repository sharing an existing source.
    pub fn with_source(source: Arc<BibleSource>) -> Self {
        let starter = bundled::bundled_translation(DEFAULT_TRANSLATION_ID)
            .or_else(|| bundled::bundled_library().first());
        let (translation, books) = match starter {
            Some(t) => (t.info.clone(), t.books.clone()),
            None => (
                TranslationInfo {
                    id: DEFAULT_TRANSLATION_ID.into(),
                    code: DEFAULT_TRANSLATION_ID.into(),
                    name: "Berean Standard Bible".into(),
                    language: "eng".into(),
                    language_name: "English".into(),
                },
                Vec::new(),
            ),
        };
        Self {
            source,
            translation,
            own_books: books.clone(),
            loans: Vec::new(),
            books,
        }
    }

    /// Shared handle for background loading.
    pub fn source(&self) -> Arc<BibleSource> {
        Arc::clone(&self.source)
    }

    /// All available translations (see [`BibleSource::list_translations`]).
    pub fn list_translations(&self) -> Result<Vec<TranslationInfo>> {
        self.source.list_translations()
    }

    /// Switches the active translation, loading its book list. Blocking; for
    /// UI use prefer [`BibleSource::prepare_translation`] on a background
    /// thread followed by [`Self::apply_translation`].
    pub fn switch_translation(&mut self, translation_id: &str) -> Result<&TranslationInfo> {
        let (info, books) = self.source.prepare_translation(translation_id)?;
        self.apply_translation(info, books);
        Ok(&self.translation)
    }

    /// Applies a translation prepared elsewhere (non-blocking).
    pub fn apply_translation(&mut self, info: TranslationInfo, books: Vec<Book>) {
        self.translation = info;
        self.books = books.clone();
        self.own_books = books;
        self.loans.clear();
    }

    /// Adds the books this translation lacks, or with none takes them away.
    pub fn apply_loans(&mut self, loans: Vec<Loan>) {
        self.books = with_loans(&self.own_books, &loans);
        self.loans = loans;
    }

    /// The translation whose text a book is read in: this one, unless the book
    /// is lent.
    pub fn translation_of(&self, book_id: &str) -> &TranslationInfo {
        if self.own_books.iter().any(|b| b.id.eq_ignore_ascii_case(book_id)) {
            return &self.translation;
        }
        let lender = self.loans.iter().find(|l| l.has(book_id));
        lender.map_or(&self.translation, |l| &l.from)
    }

    /// Loads any chapter of any translation (see [`BibleSource::load_chapter`]).
    pub fn load_chapter(&self, translation_id: &str, book_id: &str, chapter: u16) -> Result<Chapter> {
        self.source.load_chapter(translation_id, book_id, chapter)
    }

    /// Full-text search across cached and bundled chapters of every
    /// translation; the active translation's hits come first.
    pub fn search_text(&self, query: &str) -> Vec<SearchHit> {
        self.source
            .search_text(query, None, Some(&self.translation.id), 500)
    }

    /// Full-text search restricted to the active translation.
    pub fn search_current_translation(&self, query: &str) -> Vec<SearchHit> {
        self.source
            .search_text(query, Some(&self.translation.id), None, 500)
    }
}

impl BibleRepository for DynamicBibleRepository {
    fn translation(&self) -> &TranslationInfo {
        &self.translation
    }

    fn books(&self) -> &[Book] {
        &self.books
    }

    fn chapter(&self, book_id: &str, chapter: u16) -> Option<Chapter> {
        self.source
            .load_chapter(&self.translation.id, book_id, chapter)
            .ok()
    }

    fn book_by_id(&self, book_id: &str) -> Option<&Book> {
        self.books
            .iter()
            .find(|b| b.id.eq_ignore_ascii_case(book_id.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::cache::test_support::TempDir;
    use super::*;
    use crate::models::Testament;

    const FAKE_CHAPTER: &str = r#"{
        "translation":{"id":"TST","shortName":"TST","englishName":"Test Bible","language":"eng","languageName":"English"},
        "book":{"id":"OBA","name":"Obadiah","commonName":"Obadiah"},
        "chapter":{"number":1,"content":[
            {"type":"heading","content":["Edom"]},
            {"type":"verse","number":1,"content":["The vision of Obadiah about zygomorphic", {"noteId":1}, {"text":"Edom.","poem":1}]}
        ],"footnotes":[{"noteId":1,"caller":"+","text":"note","reference":{"chapter":1,"verse":1}}]}
    }"#;

    const FAKE_BOOKS: &str = r#"{
        "translation":{"id":"TST","shortName":"TST","englishName":"Test Bible","language":"eng","languageName":"English"},
        "books":[{"id":"OBA","name":"Obadiah","commonName":"Obadiah","numberOfChapters":1},
                 {"id":"JUD","name":"Jude","commonName":"Jude","numberOfChapters":1}]
    }"#;

    fn offline_repo(tmp: &TempDir) -> DynamicBibleRepository {
        DynamicBibleRepository::new(SourceConfig::offline_with_cache(tmp.0.join("cache")))
    }

    #[test]
    fn starts_on_bundled_kjv_offline() {
        let tmp = TempDir::new("repo-start");
        let repo = offline_repo(&tmp);
        assert_eq!(repo.translation().id, "eng_kjv");
        assert!(repo.books().len() >= 66);
        assert_eq!(repo.book_by_id("jhn").unwrap().testament, Testament::New);
        let gen1 = repo.chapter("gen", 1).unwrap();
        assert_eq!(gen1.verses.len(), 31);
        assert!(repo.chapter("REV", 22).is_none(), "not available offline");
    }

    #[test]
    fn switch_translation_to_german_and_latin_offline() {
        let tmp = TempDir::new("repo-switch");
        let mut repo = offline_repo(&tmp);

        repo.switch_translation("deu_l12").unwrap();
        assert_eq!(repo.translation().code, "L12");
        assert_eq!(repo.translation().language, "deu");
        let jhn1 = repo.chapter("JHN", 1).unwrap();
        assert!(jhn1.verses[0].text.starts_with("Im Anfang war das Wort"));

        repo.switch_translation("lat_clv").unwrap();
        assert_eq!(repo.translation().code, "CLV");
        assert!(repo.chapter("MAT", 6).unwrap().verses[8].text.contains("Pater noster"));

        assert!(repo.switch_translation("does_not_exist").is_err());
        assert_eq!(repo.translation().id, "lat_clv", "failed switch keeps state");
    }

    #[test]
    fn list_translations_offline_includes_bundled_and_cached_index() {
        let tmp = TempDir::new("repo-list");
        let repo = offline_repo(&tmp);
        let list = repo.list_translations().unwrap();
        let ids: Vec<&str> = list.iter().map(|t| t.id.as_str()).collect();
        for id in ["BSB", "eng_kjv", "deu_l12", "lat_clv"] {
            assert!(ids.contains(&id));
        }

        let cache = DiskCache::new(tmp.0.join("cache"));
        cache
            .write(
                "available_translations.json",
                r#"{"translations":[{"id":"ENGWEBP","shortName":"WEB","englishName":"World English Bible","language":"eng"},{"id":"BSB","shortName":"BSB","language":"eng"}]}"#,
            )
            .unwrap();
        let list = repo.list_translations().unwrap();
        assert!(list.iter().any(|t| t.id == "ENGWEBP"));
        assert_eq!(list.iter().filter(|t| t.id == "BSB").count(), 1, "no duplicates");
        let german = repo.source().translations_for_language("deu").unwrap();
        assert!(german.iter().all(|t| t.language == "deu"));
        assert!(!german.is_empty());
    }

    #[test]
    fn repo_mirror_is_used_then_cached() {
        let tmp = TempDir::new("repo-mirror");
        let corpus = tmp.0.join("corpus");
        std::fs::create_dir_all(corpus.join("TST/OBA")).unwrap();
        std::fs::write(corpus.join("TST/OBA/1.json"), FAKE_CHAPTER).unwrap();
        std::fs::write(corpus.join("TST/books.json"), FAKE_BOOKS).unwrap();

        let config = SourceConfig::offline_with_cache(tmp.0.join("cache"))
            .with_repo_mirror(format!("file://{}", corpus.display()));
        let mut repo = DynamicBibleRepository::new(config);

        repo.switch_translation("TST").unwrap();
        assert_eq!(repo.translation().name, "Test Bible");
        assert_eq!(repo.books().len(), 2);
        assert_eq!(repo.book_by_id("JUD").unwrap().testament, Testament::New);

        let source = repo.source();
        let (ch, origin) = source.load_chapter_with_origin("TST", "oba", 1).unwrap();
        assert_eq!(origin, Origin::RepoMirror);
        assert_eq!(ch.verses[0].text, "The vision of Obadiah about zygomorphic Edom.");
        let (_, origin) = source.load_chapter_with_origin("TST", "OBA", 1).unwrap();
        assert_eq!(origin, Origin::Memory);

        // Disk cache now has it: a fresh source with the mirror gone still loads it.
        std::fs::remove_dir_all(&corpus).unwrap();
        let fresh = BibleSource::new(SourceConfig::offline_with_cache(tmp.0.join("cache")));
        let (_, origin) = fresh.load_chapter_with_origin("TST", "OBA", 1).unwrap();
        assert_eq!(origin, Origin::DiskCache);
        let detailed = fresh.load_chapter_detailed("TST", "OBA", 1).unwrap();
        assert_eq!(detailed.headings[0].text, "Edom");
        assert_eq!(detailed.footnotes[0].text, "note");

        let mut seen = Vec::new();
        let n = fresh
            .download_translation("TST", |d, t| seen.push((d, t)))
            .err();
        assert!(n.is_some(), "JUD 1 is not available offline");
        assert_eq!(seen, vec![(1, 2)]);
    }

    #[test]
    fn offline_mode_without_data_errors_cleanly() {
        let tmp = TempDir::new("repo-err");
        let repo = offline_repo(&tmp);
        let err = repo.load_chapter("TST", "OBA", 1).unwrap_err().to_string();
        assert!(err.contains("offline"), "{err}");
        assert!(repo.load_chapter("../x", "OBA", 1).is_err());
    }

    #[test]
    fn search_bundled_in_three_languages() {
        let tmp = TempDir::new("repo-search");
        let mut repo = offline_repo(&tmp);

        let hits = repo.search_text("shepherd");
        assert!(hits.iter().any(|h| h.translation_id == "BSB" && h.book_id == "PSA" && h.chapter == 23 && h.verse == 1));
        assert_eq!(hits[0].translation_id, "eng_kjv", "current translation first");

        let hits = repo.search_text("so loved the world");
        assert!(hits.iter().any(|h| h.translation_id == "eng_kjv" && h.book_id == "JHN" && h.chapter == 3 && h.verse == 16));

        // Accent / ligature folding: "caelis" matches "cælis".
        let hits = repo.search_text("pater noster caelis");
        assert!(hits.iter().any(|h| h.translation_id == "lat_clv" && h.book_id == "MAT" && h.verse == 9));

        // German, case-insensitive; "dass" matches "daß".
        let hits = repo.search_text("UNSER VATER");
        assert!(hits.iter().any(|h| h.translation_id == "deu_l12" && h.book_id == "MAT"));
        assert!(!repo.search_text("dass").is_empty());

        repo.switch_translation("deu_l12").unwrap();
        let only_de = repo.search_current_translation("Gott");
        assert!(!only_de.is_empty());
        assert!(only_de.iter().all(|h| h.translation_id == "deu_l12"));
        // Results are in canonical order.
        let books: Vec<usize> = only_de.iter().map(|h| helloao::canonical_book_order(&h.book_id)).collect();
        assert!(books.windows(2).all(|w| w[0] <= w[1]));

        assert!(repo.search_text("   ").is_empty());
        assert!(repo.search_text("xyzzyplugh").is_empty());
    }

    #[test]
    fn search_includes_cached_chapters() {
        let tmp = TempDir::new("repo-search-cache");
        let cache = DiskCache::new(tmp.0.join("cache"));
        cache.write("TST/OBA/1.json", FAKE_CHAPTER).unwrap();
        // A cached copy of a bundled chapter must not produce duplicate hits.
        let bsb_gen = r#"{"book":{"id":"GEN","name":"Genesis"},"chapter":{"number":1,"content":[
            {"type":"verse","number":1,"content":["In the beginning God created the heavens and the earth."]}]}}"#;
        cache.write("BSB/GEN/1.json", bsb_gen).unwrap();

        let repo = offline_repo(&tmp);
        let hits = repo.search_text("zygomorphic");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].translation_id, "TST");
        assert_eq!(hits[0].book_name, "Obadiah");

        let hits = repo
            .source()
            .search_text("in the beginning God created", Some("BSB"), None, 100);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn fold_normalizes() {
        assert_eq!(fold("Cælis DAẞ Œuvre Müller"), "caelis dass oeuvre muller");
        assert_eq!(fold("Ἐν ἀρχῇ ἦν ὁ λόγος"), "εν αρχη ην ο λογοσ");
        assert_eq!(fold("יְהִ֣י א֑וֹר עַל־פְּנֵ֣י"), "יהי אור על פני");
        assert_eq!(fold("فِي ٱلْبَدْءِ"), "في البدء");
        assert_eq!(fold("परमेश्वर"), "परमेश्वर");
    }

    /// Live smoke test against bible.helloao.org.
    /// Run with `cargo test -- --ignored live_helloao`.
    #[test]
    #[ignore = "requires network access"]
    fn live_helloao_smoke() {
        let tmp = TempDir::new("repo-live");
        let config = SourceConfig {
            cache_dir: Some(tmp.0.join("cache")),
            ..SourceConfig::default()
        };
        let mut repo = DynamicBibleRepository::new(config);

        let list = repo.list_translations().unwrap();
        assert!(list.len() > 1000, "only {} translations", list.len());
        for lang in ["eng", "deu", "lat"] {
            assert!(list.iter().any(|t| t.language == lang));
        }

        repo.switch_translation("ENGWEBP").unwrap();
        assert_eq!(repo.books().len(), 66);
        let (ch, origin) = repo.source().load_chapter_with_origin("ENGWEBP", "PSA", 23).unwrap();
        assert_eq!(origin, Origin::Network);
        assert!(ch.verses[0].text.contains("shepherd"));
        assert!(DiskCache::new(tmp.0.join("cache")).contains("ENGWEBP/PSA/23.json"));

        let detailed = repo.source().load_chapter_detailed("BSB", "JHN", 3).unwrap();
        assert!(!detailed.footnotes.is_empty());
        assert!(!detailed.headings.is_empty());
        assert!(!repo.search_text("shepherd").iter().all(|h| h.translation_id != "ENGWEBP"));
    }

    #[test]
    fn source_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<BibleSource>();
        assert_send_sync::<DynamicBibleRepository>();
    }
}
