//! LoomFamily semantic theme tokens, theme-independent high-contrast Glass HUD tokens,
//! and motion timing constants.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

pub const WINDOW_RADIUS_NORMAL: f32 = 16.0;
pub const WINDOW_RADIUS_MAXIMIZED: f32 = 4.0;
pub const WINDOW_RADIUS_FULLSCREEN: f32 = 0.0;

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub bg_window: u32,
    pub bg_surface: u32,
    pub bg_video: u32,
    pub border_subtle: u32,
    pub border_active: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub accent_primary: u32,
    pub accent_selected: u32,
    pub state_working: u32,
    pub state_done: u32,
    pub state_blocked: u32,
    pub state_error: u32,
}

impl ThemeTokens {
    pub const DARK: Self = Self {
        bg_window: 0x1314_1AFF,
        bg_surface: 0x2224_2BFF,
        bg_video: 0x0B0C_10FF,
        border_subtle: 0x3437_41FF,
        border_active: 0x6E78_9EFF,
        text_primary: 0xE7E8_EDFF,
        text_secondary: 0x9EA4_B5FF,
        accent_primary: 0xAFBA_FFFF,
        accent_selected: 0x363B_58FF,
        state_working: 0x80C6_EDFF,
        state_done: 0x81D7_AFFF,
        state_blocked: 0xF1BC_77FF,
        state_error: 0xF496_A6FF,
    };

    pub const LIGHT: Self = Self {
        bg_window: 0xDFE3_EBFF,
        bg_surface: 0xFAFB_FDFF,
        bg_video: 0x0B0C_10FF,
        border_subtle: 0xE4E7_EEFF,
        border_active: 0x929C_D6FF,
        text_primary: 0x262B_38FF,
        text_secondary: 0x6770_82FF,
        accent_primary: 0x4756_BDFF,
        accent_selected: 0xE5E9_FFFF,
        state_working: 0x1469_95FF,
        state_done: 0x1678_56FF,
        state_blocked: 0xA459_0CFF,
        state_error: 0xB337_53FF,
    };

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::DARK,
            ThemeMode::Light => Self::LIGHT,
        }
    }
}

/// Theme-independent Glass HUD tokens used exclusively for surfaces floating over video.
/// Guarantees WCAG 2.2 AA (`>= 4.5:1`) contrast across pure-black (`#000000`) through
/// pure-white (`#FFFFFF`) video frames regardless of app Light/Dark theme.
pub struct GlassTokens;

impl GlassTokens {
    /// `rgba(16, 18, 24, 0.76)` in normalized float RGBA for the D3D11 glass shader.
    pub const TINT_BAR: [f32; 4] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0, 0.76];
    /// `rgba(16, 18, 24, 0.80)` for popovers and overlay drawers.
    pub const TINT_PANEL: [f32; 4] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0, 0.80];
    /// `rgba(255, 255, 255, 0.16)` inner hairline highlight.
    pub const BORDER: [f32; 4] = [1.0, 1.0, 1.0, 0.16];

    pub const TEXT_PRIMARY: u32 = 0xF5F7_FAFF;
    pub const TEXT_SECONDARY: u32 = 0xD4DA_E6FF;
    pub const ACCENT: u32 = 0xB8C4_FFFF;
    pub const ICON: u32 = 0xF5F7_FAFF;
}

pub struct MotionTokens;

impl MotionTokens {
    pub const FAST_MS: u64 = 100;
    pub const NORMAL_MS: u64 = 160;
    pub const LONG_MS: u64 = 220;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn srgb_channel_to_linear(c: f64) -> f64 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(rgb: [f64; 3]) -> f64 {
        0.2126 * srgb_channel_to_linear(rgb[0])
            + 0.7152 * srgb_channel_to_linear(rgb[1])
            + 0.0722 * srgb_channel_to_linear(rgb[2])
    }

    fn contrast_ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn blend_over(tint: [f32; 4], bg: [f64; 3]) -> [f64; 3] {
        let a = f64::from(tint[3]);
        [
            f64::from(tint[0]) * a + bg[0] * (1.0 - a),
            f64::from(tint[1]) * a + bg[1] * (1.0 - a),
            f64::from(tint[2]) * a + bg[2] * (1.0 - a),
        ]
    }

    fn rgba_u32_to_rgb(c: u32) -> [f64; 3] {
        [
            f64::from((c >> 24) & 0xFF) / 255.0,
            f64::from((c >> 16) & 0xFF) / 255.0,
            f64::from((c >> 8) & 0xFF) / 255.0,
        ]
    }

    #[test]
    fn glass_hud_tokens_meet_wcag_aa_on_black_and_white_video() {
        let black = [0.0, 0.0, 0.0];
        let white = [1.0, 1.0, 1.0];
        for tint in [GlassTokens::TINT_BAR, GlassTokens::TINT_PANEL] {
            for bg in [black, white] {
                let surface = blend_over(tint, bg);
                for fg in [
                    GlassTokens::TEXT_PRIMARY,
                    GlassTokens::TEXT_SECONDARY,
                    GlassTokens::ACCENT,
                ] {
                    let ratio = contrast_ratio(rgba_u32_to_rgb(fg), surface);
                    assert!(
                        ratio >= 4.5,
                        "Glass contrast {ratio:.2}:1 fell below WCAG AA 4.5:1"
                    );
                }
            }
        }
    }
}
