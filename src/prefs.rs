//! What Vesper remembers between visits: appearance, translations and the
//! place last read.

use crate::models::{PassageRef, TranslationInfo};
use crate::parallel::ParallelMode;
use crate::platform::{self, fs};
use crate::theme::{ThemeMode, TypographySettings};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeMode,
    pub typography: TypographySettings,
    pub translation: Option<TranslationInfo>,
    /// Translations shown next to the main one, and whether they are showing.
    pub parallels: Vec<TranslationInfo>,
    pub parallel_on: bool,
    pub hide_tab_labels: bool,
    pub parallel_mode: Option<ParallelMode>,
    pub passage: Option<PassageRef>,
}

impl Prefs {
    fn path() -> PathBuf {
        platform::data_dir()
            .unwrap_or_else(platform::temp_dir)
            .join("bible-app")
            .join("prefs.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        write_json(&Self::path(), self);
        #[cfg(target_family = "wasm")]
        crate::web::remember_paper(self.theme == ThemeMode::Dark);
    }
}

/// Replaces a small settings file in one step. Failing to save must never
/// interrupt reading, so errors are only logged.
pub fn write_json(path: &Path, value: &impl Serialize) {
    let write = || -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string(value)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    };
    if let Err(err) = write() {
        log::warn!("could not save {}: {err:#}", path.display());
    }
}
