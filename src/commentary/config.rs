//! User-configurable commentary sources, persisted to
//! `dirs::data_dir()/bible-app/commentary_sources.json`.

use crate::platform::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use super::{guzik, helloao, write_atomic};

/// Current on-disk schema version.
pub const CONFIG_VERSION: u32 = 1;

/// File name of the persisted source list inside the app data directory.
pub const CONFIG_FILE_NAME: &str = "commentary_sources.json";

/// Default config path: `dirs::data_dir()/bible-app/commentary_sources.json`.
pub fn default_config_path() -> Option<PathBuf> {
    super::app_data_dir().map(|d| d.join(CONFIG_FILE_NAME))
}

/// Which backend serves a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CommentaryProviderKind {
    /// David Guzik's Enduring Word (fetched live, cached locally only).
    EnduringWord,
    /// A commentary served by the HelloAO Free Use Bible API; `id` is the
    /// HelloAO commentary ID (e.g. `matthew-henry`).
    HelloAo,
    /// A user-supplied JSON endpoint described by `url_template`.
    CustomJsonUrl,
}

/// One configured commentary source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentarySourceConfig {
    pub id: String,
    pub name: String,
    pub provider: CommentaryProviderKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Lower values sort first.
    #[serde(default)]
    pub priority: u32,
    #[serde(default = "default_language")]
    pub language: String,
    /// For [`CommentaryProviderKind::CustomJsonUrl`]: a URL containing
    /// `{book}`, `{book_lower}` and `{chapter}` placeholders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_template: Option<String>,
    /// Concise theological tradition label (e.g. `"Reformed · Puritan (1706)"`).
    #[serde(default)]
    pub tradition: String,
    /// Balanced summary of the commentator's theological leanings and emphasis.
    #[serde(default)]
    pub theological_summary: String,
}

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    "eng".into()
}

impl CommentarySourceConfig {
    pub fn enduring_word() -> Self {
        Self {
            id: guzik::GUZIK_SOURCE_ID.into(),
            name: guzik::GUZIK_SOURCE_NAME.into(),
            provider: CommentaryProviderKind::EnduringWord,
            enabled: false,
            priority: 0,
            language: "eng".into(),
            url_template: None,
            tradition: "Calvary Chapel · Evangelical".into(),
            theological_summary: "Contemporary conservative evangelical exposition from the Calvary Chapel tradition. Emphasizes verse-by-verse practical application, literal grammatical-historical interpretation, premillennial eschatology, and moderate continuationism.".into(),
        }
    }

    pub fn helloao(id: impl Into<String>, name: impl Into<String>) -> Self {
        let id_str = id.into();
        let (tradition, summary) = default_theological_info(&id_str);
        Self {
            id: id_str,
            name: name.into(),
            provider: CommentaryProviderKind::HelloAo,
            enabled: false,
            priority: 0,
            language: "eng".into(),
            url_template: None,
            tradition: tradition.into(),
            theological_summary: summary.into(),
        }
    }

    pub fn custom(
        id: impl Into<String>,
        name: impl Into<String>,
        url_template: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            provider: CommentaryProviderKind::CustomJsonUrl,
            enabled: true,
            priority: 0,
            language: "eng".into(),
            url_template: Some(url_template.into()),
            tradition: "Custom Source".into(),
            theological_summary: "User-configured external commentary endpoint.".into(),
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    /// Checks that the configuration is usable.
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            bail!("commentary source id must not be empty");
        }
        if self.name.trim().is_empty() {
            bail!("commentary source '{}' must have a name", self.id);
        }
        if self.provider == CommentaryProviderKind::CustomJsonUrl {
            let template = self.url_template.as_deref().unwrap_or("").trim();
            if !(template.starts_with("http://") || template.starts_with("https://")) {
                bail!(
                    "custom source '{}' needs an http(s) url_template",
                    self.id
                );
            }
            if !template.contains("{chapter}") {
                bail!(
                    "custom source '{}' url_template must contain {{chapter}}",
                    self.id
                );
            }
        }
        Ok(())
    }
}

/// The persisted, ordered list of commentary sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentarySources {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub sources: Vec<CommentarySourceConfig>,
}

fn default_version() -> u32 {
    CONFIG_VERSION
}

impl Default for CommentarySources {
    /// All built-in commentary sources start disabled (opt-in) so the user
    /// consciously chooses which theological perspectives to load.
    fn default() -> Self {
        let mut sources = vec![CommentarySourceConfig::enduring_word()];
        for (id, name) in [
            ("matthew-henry", "Matthew Henry"),
            ("adam-clarke", "Adam Clarke"),
            ("jamieson-fausset-brown", "Jamieson-Fausset-Brown"),
            ("john-gill", "John Gill"),
            ("catena", "Catena Aurea (Aquinas)"),
            ("john-calvin", "John Calvin"),
        ] {
            let display = helloao::builtin_commentary(id)
                .map(|b| b.short_name)
                .unwrap_or(name);
            sources.push(CommentarySourceConfig::helloao(id, display).with_enabled(false));
        }
        let mut list = Self {
            version: CONFIG_VERSION,
            sources,
        };
        list.normalize();
        list
    }
}

pub fn default_theological_info(id: &str) -> (&'static str, &'static str) {
    match id {
        "enduring-word" | "guzik" => (
            "Calvary Chapel · Evangelical",
            "Contemporary conservative evangelical exposition from the Calvary Chapel tradition. Emphasizes verse-by-verse practical application, literal grammatical-historical interpretation, premillennial eschatology, and moderate continuationism.",
        ),
        "matthew-henry" => (
            "Reformed · Puritan (1706)",
            "Classic 18th-century English Presbyterian / Puritan devotional commentary. Reformed and covenantal in theology, prized for warm pastoral insight, Christ-centered typology, and practical Christian living.",
        ),
        "adam-clarke" => (
            "Arminian · Wesleyan (1832)",
            "Early 19th-century Methodist scholar known for deep engagement with Hebrew, Greek, and ancient Near Eastern languages. Explicitly Wesleyan-Arminian in soteriology, emphasizing prevenient grace and human moral responsibility.",
        ),
        "jamieson-fausset-brown" => (
            "Reformed · Classic Evangelical (1871)",
            "19th-century Scottish and Anglican scholarly commentary combining concise critical exegesis with conservative Reformed evangelical theology and rich scriptural cross-referencing.",
        ),
        "john-gill" => (
            "Reformed Baptist · High Calvinist (1746)",
            "18th-century English Particular Baptist theologian deeply versed in rabbinic and Talmudic literature. Strongly Calvinistic in soteriology with extensive Hebrew and Jewish historical background.",
        ),
        "catena" | "catena-aurea" => (
            "Catholic · Patristic & Medieval (1260s)",
            "St. Thomas Aquinas's woven anthology of early Church Fathers (Chrysostom, Augustine, Jerome, Ambrose, Origen, Gregory, and others) on the Four Gospels. Reflects historic Catholic and patristic exegesis.",
        ),
        "john-calvin" => (
            "Reformed · Magisterial Reformation (1550s)",
            "Landmark 16th-century Protestant Reformation exegesis focused on the plain grammatical-historical sense, divine sovereignty, justification by faith alone, and covenant continuity.",
        ),
        _ => (
            "Commentary Source",
            "External or public-domain biblical commentary source.",
        ),
    }
}

impl CommentarySources {
    /// Loads from `path`; a missing file yields the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        if !fs::exists(path) {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        Self::from_json(&raw)
    }

    /// Loads from `path`, falling back to defaults on any error.
    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_default()
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        let mut list: Self = serde_json::from_str(raw).context("parsing commentary sources")?;
        // Drop invalid / duplicate entries rather than failing the whole file.
        let mut seen = std::collections::HashSet::new();
        list.sources
            .retain(|s| s.validate().is_ok() && seen.insert(s.id.clone()));
        list.normalize();
        Ok(list)
    }

    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, self.to_json()?.as_bytes())
    }

    /// Sorts by priority (stable) and renumbers priorities as 0, 10, 20, ...
    pub fn normalize(&mut self) {
        self.sources.sort_by_key(|s| s.priority);
        for (i, s) in self.sources.iter_mut().enumerate() {
            s.priority = (i as u32) * 10;
        }
    }

    /// All sources in priority order.
    pub fn all(&self) -> &[CommentarySourceConfig] {
        &self.sources
    }

    /// Enabled sources in priority order.
    pub fn enabled(&self) -> Vec<&CommentarySourceConfig> {
        let mut v: Vec<_> = self.sources.iter().filter(|s| s.enabled).collect();
        v.sort_by_key(|s| s.priority);
        v
    }

    pub fn get(&self, id: &str) -> Option<&CommentarySourceConfig> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.sources.iter().position(|s| s.id == id)
    }

    /// Appends a new source at the lowest priority.
    pub fn add(&mut self, mut source: CommentarySourceConfig) -> Result<()> {
        source.id = source.id.trim().to_string();
        source.validate()?;
        if self.get(&source.id).is_some() {
            bail!("a commentary source with id '{}' already exists", source.id);
        }
        source.priority = self.sources.iter().map(|s| s.priority).max().map_or(0, |p| p + 10);
        self.sources.push(source);
        self.normalize();
        Ok(())
    }

    /// Replaces an existing source (matched by id), keeping its position.
    pub fn update(&mut self, source: CommentarySourceConfig) -> Result<()> {
        source.validate()?;
        let idx = self
            .position(&source.id)
            .ok_or_else(|| anyhow!("no commentary source with id '{}'", source.id))?;
        let priority = self.sources[idx].priority;
        self.sources[idx] = CommentarySourceConfig { priority, ..source };
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Option<CommentarySourceConfig> {
        let idx = self.position(id)?;
        let removed = self.sources.remove(idx);
        self.normalize();
        Some(removed)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        let source = self
            .sources
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?;
        source.enabled = enabled;
        Ok(())
    }

    /// Flips `enabled`, returning the new value.
    pub fn toggle(&mut self, id: &str) -> Result<bool> {
        let now = !self
            .get(id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?
            .enabled;
        self.set_enabled(id, now)?;
        Ok(now)
    }

    /// Moves a source to `new_index` (clamped) and renumbers priorities.
    pub fn move_to(&mut self, id: &str, new_index: usize) -> Result<()> {
        let idx = self
            .position(id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?;
        let item = self.sources.remove(idx);
        let new_index = new_index.min(self.sources.len());
        self.sources.insert(new_index, item);
        for (i, s) in self.sources.iter_mut().enumerate() {
            s.priority = (i as u32) * 10;
        }
        Ok(())
    }

    pub fn move_up(&mut self, id: &str) -> Result<()> {
        let idx = self
            .position(id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?;
        self.move_to(id, idx.saturating_sub(1))
    }

    pub fn move_down(&mut self, id: &str) -> Result<()> {
        let idx = self
            .position(id)
            .ok_or_else(|| anyhow!("no commentary source with id '{id}'"))?;
        self.move_to(id, idx + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn ids(list: &CommentarySources) -> Vec<&str> {
        list.all().iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn defaults_have_guzik_first_then_classics() {
        let d = CommentarySources::default();
        assert_eq!(
            ids(&d),
            vec![
                "enduring-word",
                "matthew-henry",
                "adam-clarke",
                "jamieson-fausset-brown",
                "john-gill",
                "catena",
                "john-calvin",
            ]
        );
        assert_eq!(d.all()[0].provider, CommentaryProviderKind::EnduringWord);
        assert!(d.all()[1..].iter().all(|s| s.provider == CommentaryProviderKind::HelloAo));
        // All built-in commentaries are strictly opt-in (disabled by default)
        assert!(d.enabled().is_empty());
        assert!(d.all().iter().all(|s| !s.tradition.is_empty() && !s.theological_summary.is_empty()));
        let priorities: Vec<u32> = d.all().iter().map(|s| s.priority).collect();
        assert!(priorities.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn serialization_roundtrip() {
        let mut d = CommentarySources::default();
        d.add(CommentarySourceConfig::custom(
            "my-notes",
            "My Notes",
            "https://example.com/{book}/{chapter}.json",
        ))
        .unwrap();
        let json = d.to_json().unwrap();
        assert!(json.contains("\"EnduringWord\""));
        assert!(json.contains("\"HelloAo\""));
        assert!(json.contains("\"CustomJsonUrl\""));
        assert!(json.contains("url_template"));
        let back = CommentarySources::from_json(&json).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn from_json_fills_defaults_and_drops_invalid() {
        let raw = r#"{"sources":[
            {"id":"b","name":"B","provider":"HelloAo","priority":20},
            {"id":"a","name":"A","provider":"HelloAo","priority":5,"enabled":false,"language":"deu"},
            {"id":"a","name":"Dup","provider":"HelloAo"},
            {"id":"bad","name":"Bad","provider":"CustomJsonUrl"},
            {"id":"","name":"Empty","provider":"HelloAo"}
        ]}"#;
        let list = CommentarySources::from_json(raw).unwrap();
        assert_eq!(list.version, CONFIG_VERSION);
        assert_eq!(ids(&list), vec!["a", "b"]);
        assert_eq!(list.get("b").unwrap().language, "eng");
        assert!(list.get("b").unwrap().enabled);
        assert_eq!(list.get("a").unwrap().language, "deu");
        assert!(CommentarySources::from_json("{not json").is_err());
    }

    #[test]
    fn crud_operations() {
        let mut d = CommentarySources::default();
        let n = d.all().len();

        // Add
        let custom = CommentarySourceConfig::custom("c", "Custom", "https://x.test/{book}/{chapter}");
        d.add(custom.clone()).unwrap();
        assert_eq!(d.all().len(), n + 1);
        assert_eq!(d.all().last().unwrap().id, "c");
        assert!(d.add(custom).is_err(), "duplicate ids rejected");
        assert!(d
            .add(CommentarySourceConfig::custom("x", "X", "ftp://nope/{chapter}"))
            .is_err());
        assert!(d
            .add(CommentarySourceConfig::custom("y", "Y", "https://no-chapter/{book}"))
            .is_err());

        // Toggle / enable (defaults start disabled, so first toggle enables)
        assert!(d.toggle("enduring-word").unwrap());
        assert_eq!(d.enabled()[0].id, "enduring-word");
        d.set_enabled("enduring-word", false).unwrap();
        assert!(d.enabled().iter().all(|s| s.id != "enduring-word"));
        assert!(d.toggle("missing").is_err());

        // Reorder
        d.move_to("c", 0).unwrap();
        assert_eq!(d.all()[0].id, "c");
        assert_eq!(d.all()[0].priority, 0);
        d.move_down("c").unwrap();
        assert_eq!(d.all()[1].id, "c");
        d.move_up("c").unwrap();
        d.move_up("c").unwrap(); // already first: stays
        assert_eq!(d.all()[0].id, "c");
        d.move_to("c", 999).unwrap();
        assert_eq!(d.all().last().unwrap().id, "c");
        assert!(d.move_to("missing", 0).is_err());

        // Update keeps position
        let mut updated = d.get("c").unwrap().clone();
        updated.name = "Renamed".into();
        updated.priority = 0;
        d.update(updated).unwrap();
        assert_eq!(d.all().last().unwrap().name, "Renamed");

        // Remove
        assert_eq!(d.remove("c").unwrap().name, "Renamed");
        assert!(d.remove("c").is_none());
        assert_eq!(d.all().len(), n);
    }

    #[test]
    fn save_and_load_from_disk() {
        let dir = std::env::temp_dir().join(format!(
            "bible-app-config-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("nested").join(CONFIG_FILE_NAME);
        assert_eq!(CommentarySources::load(&path).unwrap(), CommentarySources::default());

        let mut d = CommentarySources::default();
        d.move_to("catena", 1).unwrap();
        d.set_enabled("adam-clarke", false).unwrap();
        d.save(&path).unwrap();
        let loaded = CommentarySources::load(&path).unwrap();
        assert_eq!(loaded, d);

        fs::write(&path, "garbage").unwrap();
        assert!(CommentarySources::load(&path).is_err());
        assert_eq!(CommentarySources::load_or_default(&path), CommentarySources::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_path_location() {
        if let Some(p) = default_config_path() {
            assert!(p.ends_with("bible-app/commentary_sources.json"));
        }
    }
}
