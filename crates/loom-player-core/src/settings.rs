//! Persistent user settings (`settings.toml`) with atomic write-and-rename.

use crate::danmaku::DanmakuSettings;
use crate::presets::GpuPreference;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub theme: ThemePreference,
    pub gpu_preference: GpuPreference,
    pub auto_next: bool,
    pub auto_skip_intervals: bool,
    pub remember_per_video_prefs: bool,
    pub screenshot_include_subtitles: bool,
    pub double_click_fullscreen: bool,
    pub reduced_motion: bool,
    /// When enabled, Loomplay loads `<data_root>/mpv.conf` before locking safety invariants
    /// (`vo=libmpv`, `osc=no`, `load-scripts=no`). Never touches any external mpv install.
    pub allow_user_mpv_conf: bool,
    pub danmaku: DanmakuSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            theme: ThemePreference::Dark,
            gpu_preference: GpuPreference::Auto,
            auto_next: true,
            auto_skip_intervals: false,
            remember_per_video_prefs: true,
            screenshot_include_subtitles: false,
            double_click_fullscreen: true,
            reduced_motion: false,
            allow_user_mpv_conf: true,
            danmaku: DanmakuSettings::default(),
        }
    }
}

/// Distinguishes a cleanly loaded/fresh config from a parse error so callers never
/// silently overwrite a user's manually edited file on parse failure.
#[derive(Debug, Clone)]
pub struct SettingsLoadOutcome {
    pub settings: Settings,
    pub load_error: Option<String>,
}

impl Settings {
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("Reading settings from {}", path.display()))?;
        toml::from_str(&raw).with_context(|| format!("Parsing TOML settings {}", path.display()))
    }

    pub fn load_safe(path: &Path) -> SettingsLoadOutcome {
        match Self::load_or_default(path) {
            Ok(settings) => SettingsLoadOutcome {
                settings,
                load_error: None,
            },
            Err(err) => SettingsLoadOutcome {
                settings: Self::default(),
                load_error: Some(format!("{err:#}")),
            },
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("toml.tmp");
        let payload = toml::to_string_pretty(self)?;
        std::fs::write(&tmp, payload)?;
        std::fs::rename(&tmp, path)
            .with_context(|| format!("Atomically replacing {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_toml_preserves_fields() {
        let mut s = Settings {
            theme: ThemePreference::Light,
            gpu_preference: GpuPreference::Discrete,
            auto_skip_intervals: true,
            ..Default::default()
        };
        s.danmaku.opacity = 0.65;

        let encoded = toml::to_string_pretty(&s).unwrap();
        let decoded: Settings = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, s);
    }

    #[test]
    fn load_safe_surfaces_parse_error_without_silently_hiding_it() {
        let path = std::env::temp_dir().join("loomplay-test-corrupt-settings.toml");
        std::fs::write(&path, "theme = [invalid toml").unwrap();
        let outcome = Settings::load_safe(&path);
        let _ = std::fs::remove_file(&path);
        assert!(outcome.load_error.is_some());
        assert_eq!(outcome.settings, Settings::default());
    }
}
