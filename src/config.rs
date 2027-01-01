//! Preferencias persistentes de ReaderFast (`settings.json`) y detección de tema del sistema.

use crate::assets::app_data_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
    Sepia,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub font_pt: f32,
    pub speed_idx: usize,
    pub volume: f32,
    pub voice_id: Option<String>,
    pub auto_read_clipboard: bool,
    pub always_on_top: bool,
    pub mini_mode: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            font_pt: 16.0,
            speed_idx: 2, // 1.00×
            volume: 1.0,
            voice_id: None,
            auto_read_clipboard: false,
            always_on_top: false,
            mini_mode: false,
        }
    }
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

/// Detecta si el sistema operativo (Windows, KDE, GNOME, macOS) está actualmente en modo oscuro.
pub fn detect_system_dark_mode() -> bool {
    match dark_light::detect() {
        dark_light::Mode::Dark => true,
        dark_light::Mode::Light => false,
        dark_light::Mode::Default => detect_linux_kde_fallback().unwrap_or(false),
    }
}

#[cfg(target_os = "linux")]
fn detect_linux_kde_fallback() -> Option<bool> {
    let home = std::env::var("HOME").ok()?;
    let kdeglobals = fs::read_to_string(PathBuf::from(home).join(".config/kdeglobals")).ok()?;
    for line in kdeglobals.lines() {
        if let Some(val) = line.strip_prefix("ColorScheme=") {
            let lower = val.to_lowercase();
            if lower.contains("dark") || lower.contains("oscuro") || lower.contains("noir") {
                return Some(true);
            }
            if lower.contains("light") || lower.contains("claro") {
                return Some(false);
            }
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn detect_linux_kde_fallback() -> Option<bool> {
    None
}
