use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vibrancy {
    Mica,
    Acrylic,
    Solid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub quality: String,
    pub audio: String,
    pub aniskip: bool,
    pub auto_next: bool,
    pub download_dir: String,
    pub theme: ThemeMode,
    pub vibrancy: Vibrancy,
    pub reduced_motion: bool,
    pub anilist_client_id: String,
    pub mal_client_id: String,
    pub extension_auto_sniff: bool,
    pub subtitle_language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            quality: "1080p".into(),
            audio: "sub".into(),
            aniskip: true,
            auto_next: true,
            download_dir: String::new(),
            theme: ThemeMode::Dark,
            vibrancy: Vibrancy::Mica,
            reduced_motion: false,
            anilist_client_id: "14959".into(),
            mal_client_id: String::new(),
            extension_auto_sniff: true,
            subtitle_language: "eng".into(),
        }
    }
}

impl Settings {
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn download_dir(&self, fallback: PathBuf) -> PathBuf {
        if self.download_dir.trim().is_empty() {
            fallback
        } else {
            PathBuf::from(&self.download_dir)
        }
    }
}
