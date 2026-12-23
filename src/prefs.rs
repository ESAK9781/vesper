//! What Vesper remembers between visits: appearance, translations and the
//! place last read.

use crate::bible_api::{Loan, bundled::bundled_translation};
use crate::models::{PassageRef, TranslationInfo};
use crate::parallel::ParallelMode;
use crate::platform::{self, fs};
use crate::theme::{ThemeMode, TypographySettings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeMode,
    pub typography: TypographySettings,
    pub translation: Option<TranslationInfo>,
    /// Translations the reader has added in Settings; the only ones offered
    /// elsewhere. `None` in files from before there was such a list.
    pub library: Option<Vec<TranslationInfo>>,
    /// Translations shown next to the main one, and whether they are showing.
    pub parallels: Vec<TranslationInfo>,
    pub parallel_on: bool,
    pub hide_tab_labels: bool,
    pub parallel_mode: Option<ParallelMode>,
    pub passage: Option<PassageRef>,
    /// Books a translation lacks are taken from another one.
    pub fill_missing_books: bool,
    /// Those books, by the id of the translation without them.
    pub loans: BTreeMap<String, Vec<Loan>>,
}

impl Prefs {
    /// The reader's translations. The King James Version is there from the
    /// start; whatever older settings had in use is carried over.
    pub fn library(&self) -> Vec<TranslationInfo> {
        let mut library = self.library.clone().unwrap_or_default();
        if self.library.as_ref().is_none_or(Vec::is_empty) {
            library.extend(bundled_translation("eng_kjv").map(|t| t.info.clone()));
        }
        for used in self.translation.iter().chain(&self.parallels) {
            if !library.iter().any(|t| t.id == used.id) {
                library.push(used.clone());
            }
        }
        library
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_starts_with_the_king_james_and_keeps_what_was_in_use() {
        let ids = |p: &Prefs| p.library().into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&Prefs::default()), ["eng_kjv"]);
        let latin = bundled_translation("lat_clv").unwrap().info.clone();
        let old = Prefs { parallels: vec![latin.clone()], ..Prefs::default() };
        assert_eq!(ids(&old), ["eng_kjv", "lat_clv"]);
        let chosen = Prefs { library: Some(vec![latin]), ..Prefs::default() };
        assert_eq!(ids(&chosen), ["lat_clv"]);
    }
}
