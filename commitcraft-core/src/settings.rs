use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageMode {
    #[default]
    SideBySide,
    Slider,
    Onion,
    Difference,
}

pub const THUMBNAILS: [u32; 3] = [64, 128, 256];
pub const HISTORY_DEPTHS: [usize; 4] = [50, 120, 200, 500];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub diff_mode: ImageMode,
    pub thumbnail_size: u32,
    pub history_depth: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            diff_mode: ImageMode::SideBySide,
            thumbnail_size: 64,
            history_depth: 120,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut settings: Self = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let defaults = Self::default();
        if !THUMBNAILS.contains(&settings.thumbnail_size) {
            settings.thumbnail_size = defaults.thumbnail_size;
        }
        if !HISTORY_DEPTHS.contains(&settings.history_depth) {
            settings.history_depth = defaults.history_depth;
        }
        settings
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Settings file needs a parent directory"))?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(temp.as_file_mut(), self)?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_saving_and_reopening() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("commitcraft/settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let settings = Settings {
            diff_mode: ImageMode::Onion,
            thumbnail_size: 256,
            history_depth: 500,
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        Settings::default().save(&path).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn invalid_values_use_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        fs::write(&path, br#"{"thumbnail_size":0,"history_depth":9999}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::write(&path, "invalid").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }
}
