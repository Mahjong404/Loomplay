//! Persistent user settings (`settings.toml`) with atomic write-and-rename.

use crate::danmaku::DanmakuSettings;
use crate::presets::GpuPreference;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MIN_BACKGROUND_OPACITY: f32 = 0.40;
pub const MAX_BACKGROUND_OPACITY: f32 = 0.98;
pub const LOW_CONTRAST_OPACITY_THRESHOLD: f32 = 0.65;

pub fn clamp_background_opacity(opacity: f32) -> f32 {
    if !opacity.is_finite() {
        return MaterialStyle::Acrylic.default_opacity();
    }
    (opacity.clamp(MIN_BACKGROUND_OPACITY, MAX_BACKGROUND_OPACITY) * 100.0).round() / 100.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaterialStyle {
    #[default]
    Acrylic,
    Glass,
    Mica,
}

impl MaterialStyle {
    /// Default background opacity verified mathematically to meet WCAG 2.2 AA (`>= 4.5:1`)
    /// across both pure-black (`#000000`) and pure-white (`#FFFFFF`) video frames.
    pub const fn default_opacity(self) -> f32 {
        match self {
            Self::Acrylic => 0.76,
            Self::Glass => 0.76,
            Self::Mica => 0.80,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Acrylic => "亚克力",
            Self::Glass => "毛玻璃",
            Self::Mica => "云母",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ControlBarStyle {
    #[default]
    Classic,
    Capsule,
}

impl ControlBarStyle {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "经典",
            Self::Capsule => "胶囊",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub theme: ThemePreference,
    pub material_style: MaterialStyle,
    pub background_opacity: f32,
    pub control_bar_style: ControlBarStyle,
    pub gpu_preference: GpuPreference,
    pub auto_next: bool,
    pub auto_skip_intervals: bool,
    pub remember_per_video_prefs: bool,
    pub screenshot_enabled: bool,
    pub screenshot_include_subtitles: bool,
    pub left_click_pause: bool,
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
            material_style: MaterialStyle::Acrylic,
            background_opacity: MaterialStyle::Acrylic.default_opacity(),
            control_bar_style: ControlBarStyle::Classic,
            gpu_preference: GpuPreference::Auto,
            auto_next: true,
            auto_skip_intervals: false,
            remember_per_video_prefs: true,
            screenshot_enabled: false,
            screenshot_include_subtitles: false,
            left_click_pause: true,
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
        let mut parsed: Self = toml::from_str(&raw)
            .with_context(|| format!("Parsing TOML settings {}", path.display()))?;
        parsed.background_opacity = clamp_background_opacity(parsed.background_opacity);
        Ok(parsed)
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
    fn settings_defaults_match_locked_decisions() {
        let s = Settings::default();
        assert_eq!(s.material_style, MaterialStyle::Acrylic);
        assert_eq!(s.control_bar_style, ControlBarStyle::Classic);
        assert!((s.background_opacity - 0.76).abs() < f32::EPSILON);
        assert!(!s.screenshot_enabled);
        assert!(s.left_click_pause);
        assert!(s.double_click_fullscreen);
        assert!(!s.reduced_motion);
    }

    #[test]
    fn settings_roundtrip_and_legacy_toml_compatibility() {
        let mut s = Settings {
            theme: ThemePreference::Light,
            material_style: MaterialStyle::Mica,
            background_opacity: 0.62,
            control_bar_style: ControlBarStyle::Capsule,
            gpu_preference: GpuPreference::Discrete,
            auto_skip_intervals: true,
            screenshot_enabled: true,
            ..Default::default()
        };
        s.danmaku.opacity = 0.65;

        let encoded = toml::to_string_pretty(&s).unwrap();
        let decoded: Settings = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, s);

        let legacy: Settings = toml::from_str("version = 1\ntheme = \"light\"\n").unwrap();
        assert_eq!(legacy.material_style, MaterialStyle::Acrylic);
        assert_eq!(legacy.control_bar_style, ControlBarStyle::Classic);
        assert!(!legacy.screenshot_enabled);
        assert!(legacy.left_click_pause);
    }

    #[test]
    fn opacity_clamp_bounds_and_nan_safety() {
        assert_eq!(clamp_background_opacity(0.10), MIN_BACKGROUND_OPACITY);
        assert_eq!(clamp_background_opacity(1.50), MAX_BACKGROUND_OPACITY);
        assert_eq!(
            clamp_background_opacity(f32::NAN),
            MaterialStyle::Acrylic.default_opacity()
        );
        assert_eq!(clamp_background_opacity(0.744), 0.74);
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
