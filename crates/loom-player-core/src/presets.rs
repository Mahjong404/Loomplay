//! Enhancement presets: mutually exclusive 2x upscalers, idempotent interpolation tuples,
//! HDR tone-mapping presets, and GPU preference.

use serde::{Deserialize, Serialize};

/// Default output-to-input scale factor required by ArtCNN / Anime4K / FSRCNNX `//!WHEN` guards.
pub const UPSCALER_ACTIVATION_RATIO: f64 = 1.2;
/// Output-to-input scale factor required by CuNNy `//!WHEN` guards.
pub const CUNNY_ACTIVATION_RATIO: f64 = 1.3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpscalerPreset {
    #[default]
    None,
    AnimeLight,
    AnimeHigh,
    ArtCnn,
    CuNny,
    Fsrcnnx,
    Custom(Vec<String>),
}

impl UpscalerPreset {
    /// Relative shader paths inside `<data_root>/shaders/`.
    /// 2x neural upscalers are intentionally mutually exclusive to avoid GPU overload.
    pub fn relative_shader_paths(&self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::AnimeLight => vec![
                "Anime4K_Clamp_Highlights.glsl".into(),
                "Anime4K_Restore_CNN_M.glsl".into(),
                "Anime4K_Upscale_CNN_x2_M.glsl".into(),
            ],
            Self::AnimeHigh => vec![
                "Anime4K_Clamp_Highlights.glsl".into(),
                "Anime4K_Restore_CNN_UL.glsl".into(),
                "Anime4K_Upscale_CNN_x2_UL.glsl".into(),
            ],
            Self::ArtCnn => vec!["ArtCNN/ArtCNN_C4F16.glsl".into()],
            Self::CuNny => vec!["CuNNy/CuNNy-4x16-DS.glsl".into()],
            Self::Fsrcnnx => vec!["FSRCNNX_x2_8_0_4_1.glsl".into()],
            Self::Custom(paths) => paths.clone(),
        }
    }

    pub fn requires_upscale_threshold(&self) -> bool {
        matches!(
            self,
            Self::AnimeLight | Self::AnimeHigh | Self::ArtCnn | Self::CuNny | Self::Fsrcnnx
        )
    }

    pub fn min_scale_ratio(&self) -> f64 {
        match self {
            Self::CuNny => CUNNY_ACTIVATION_RATIO,
            Self::AnimeLight | Self::AnimeHigh | Self::ArtCnn | Self::Fsrcnnx => {
                UPSCALER_ACTIVATION_RATIO
            }
            Self::None | Self::Custom(_) => 1.0,
        }
    }

    /// Distinguishes "selected preset" vs "meets shader scale threshold" in the UI.
    pub fn is_upscale_pass_active(&self, src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> bool {
        if !self.requires_upscale_threshold() || src_w == 0 || src_h == 0 {
            return false;
        }
        let min_ratio = self.min_scale_ratio();
        let rw = f64::from(dst_w) / f64::from(src_w);
        let rh = f64::from(dst_h) / f64::from(src_h);
        rw > min_ratio && rh > min_ratio
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InterpolationPreset {
    #[default]
    Off,
    Film,
    Anime,
    SmoothLinear,
}

/// Complete, idempotent mpv parameter tuple for frame interpolation.
/// Switching from any preset to any other preset always writes all three properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterpolationParams {
    pub interpolation: &'static str,
    pub tscale: &'static str,
    pub video_sync: &'static str,
}

impl InterpolationPreset {
    pub const fn params(self) -> InterpolationParams {
        match self {
            Self::Off => InterpolationParams {
                interpolation: "no",
                tscale: "oversample",
                video_sync: "audio",
            },
            Self::Film => InterpolationParams {
                interpolation: "yes",
                tscale: "mitchell",
                video_sync: "display-resample",
            },
            Self::Anime => InterpolationParams {
                interpolation: "yes",
                tscale: "oversample",
                video_sync: "display-resample",
            },
            Self::SmoothLinear => InterpolationParams {
                interpolation: "yes",
                tscale: "linear",
                video_sync: "display-resample",
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HdrToneMappingPreset {
    #[default]
    AutoBt2390,
    Spline,
    Hable,
    Clip,
}

impl HdrToneMappingPreset {
    pub const fn mpv_value(self) -> &'static str {
        match self {
            Self::AutoBt2390 => "auto",
            Self::Spline => "spline",
            Self::Hable => "hable",
            Self::Clip => "clip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GpuPreference {
    #[default]
    Auto,
    Discrete,
    Integrated,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upscaler_activation_matches_per_preset_shader_guard() {
        assert!(!UpscalerPreset::ArtCnn.is_upscale_pass_active(1920, 1080, 1920, 1080));
        assert!(!UpscalerPreset::ArtCnn.is_upscale_pass_active(1920, 1080, 1000, 562));
        assert!(UpscalerPreset::ArtCnn.is_upscale_pass_active(1920, 1080, 2560, 1440));
        // CuNNy requires > 1.3x scale (1.25x is NOT enough; 1.33x at 1440p IS enough)
        assert!(!UpscalerPreset::CuNny.is_upscale_pass_active(1920, 1080, 2400, 1350));
        assert!(UpscalerPreset::CuNny.is_upscale_pass_active(1920, 1080, 2560, 1440));
        assert_eq!(HdrToneMappingPreset::AutoBt2390.mpv_value(), "auto");
    }

    #[test]
    fn interpolation_presets_are_complete_and_idempotent() {
        for preset in [
            InterpolationPreset::Off,
            InterpolationPreset::Film,
            InterpolationPreset::Anime,
            InterpolationPreset::SmoothLinear,
        ] {
            let p = preset.params();
            assert!(!p.interpolation.is_empty());
            assert!(!p.tscale.is_empty());
            assert!(!p.video_sync.is_empty());
        }
        assert_eq!(InterpolationPreset::Off.params().video_sync, "audio");
        assert_eq!(
            InterpolationPreset::Anime.params().video_sync,
            "display-resample"
        );
    }
}
