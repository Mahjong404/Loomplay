//! LoomFamily semantic theme tokens, theme-independent high-contrast Acrylic/Glass/Mica
//! HUD tokens, layout/spacing/radius constants, and motion timing constants.

use loom_player_core::settings::{MaterialStyle, clamp_background_opacity};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Aligned with Windows 11 native `DWMWCP_ROUND` (`~8px`) outer corners.
pub const WINDOW_RADIUS_NORMAL: f32 = 8.0;
pub const WINDOW_RADIUS_MAXIMIZED: f32 = 0.0;
pub const WINDOW_RADIUS_FULLSCREEN: f32 = 0.0;

pub struct LayoutTokens;
impl LayoutTokens {
    pub const TOP_BAR_H: f32 = 40.0;
    pub const SIDEBAR_W: f32 = 300.0;
    pub const CLASSIC_BAR_H: f32 = 54.0;
    pub const CAPSULE_BAR_H: f32 = 58.0;
    pub const CAPSULE_MAX_W: f32 = 760.0;
    pub const CAPSULE_BOTTOM_OFFSET: f32 = 18.0;
    pub const CONTROL_H: f32 = 28.0;
    pub const CONTROL_SM_H: f32 = 24.0;
}

pub struct RadiusTokens;
impl RadiusTokens {
    pub const SM: f32 = 5.0;
    pub const MD: f32 = 7.0;
    pub const LG: f32 = 12.0;
    pub const MENU: f32 = 14.0;
    pub const CAPSULE: f32 = 16.0;
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub bg_window: u32,
    pub bg_surface: u32,
    pub bg_video: u32,
    pub bg_elevated: u32,
    pub bg_input: u32,
    pub bg_track: u32,
    pub bg_chip: u32,
    pub bg_control_hover: u32,
    pub border_subtle: u32,
    pub border_active: u32,
    pub border_input: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub accent_primary: u32,
    pub accent_selected: u32,
    pub state_working: u32,
    pub state_done: u32,
    pub state_blocked: u32,
    pub state_error: u32,
    pub skip_marker: u32,
    pub danger_hover: u32,
}

impl ThemeTokens {
    pub const DARK: Self = Self {
        bg_window: 0x1314_1AFF,
        bg_surface: 0x2224_2BFF,
        bg_video: 0x0B0C_10FF,
        bg_elevated: 0x191B_22C8,
        bg_input: 0x0B0D_1266,
        bg_track: 0xFFFF_FF28,
        bg_chip: 0xFFFF_FF14,
        bg_control_hover: 0xFFFF_FF1C,
        border_subtle: 0x3437_41FF,
        border_active: 0x6E78_9EFF,
        border_input: 0xFFFF_FF1A,
        text_primary: 0xE7E8_EDFF,
        text_secondary: 0x9EA4_B5FF,
        accent_primary: 0xAFBA_FFFF,
        accent_selected: 0x363B_58FF,
        state_working: 0x80C6_EDFF,
        state_done: 0x81D7_AFFF,
        state_blocked: 0xF1BC_77FF,
        state_error: 0xF496_A6FF,
        skip_marker: 0xF1BC_7788,
        danger_hover: 0xD938_48FF,
    };

    pub const LIGHT: Self = Self {
        bg_window: 0xDFE3_EBFF,
        bg_surface: 0xFAFB_FDFF,
        bg_video: 0x0B0C_10FF,
        bg_elevated: 0xEEF1_F7E6,
        bg_input: 0x1A20_3012,
        bg_track: 0x1A20_302E,
        bg_chip: 0x1A20_3012,
        bg_control_hover: 0x1A20_3014,
        border_subtle: 0xCFD5_E2FF,
        border_active: 0x6B79_C7FF,
        border_input: 0x1A20_3024,
        text_primary: 0x2227_33FF,
        text_secondary: 0x5760_73FF,
        accent_primary: 0x3B4A_B2FF,
        accent_selected: 0xDDE3_FCFF,
        state_working: 0x1469_95FF,
        state_done: 0x1678_56FF,
        state_blocked: 0xA459_0CFF,
        state_error: 0xB337_53FF,
        skip_marker: 0xA459_0C99,
        danger_hover: 0xD938_48FF,
    };

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::DARK,
            ThemeMode::Light => Self::LIGHT,
        }
    }

    /// Translucent outer-chrome background allowing Win11 native Acrylic / Mica backdrop
    /// to bleed through non-video surfaces while obeying user `background_opacity`.
    pub fn chrome_bg(mode: ThemeMode, material: MaterialStyle, opacity: f32) -> u32 {
        let a = (clamp_background_opacity(opacity) * 255.0).round() as u32;
        let base_rgb = match (material, mode) {
            (MaterialStyle::Acrylic, ThemeMode::Dark) => 0x1012_1800,
            (MaterialStyle::Acrylic, ThemeMode::Light) => 0xE8EC_F400,
            (MaterialStyle::Mica, ThemeMode::Dark) => 0x1618_2000,
            (MaterialStyle::Mica, ThemeMode::Light) => 0xE3E7_F000,
            (MaterialStyle::Glass, ThemeMode::Dark) => 0x1314_1A00,
            (MaterialStyle::Glass, ThemeMode::Light) => 0xDFE3_EB00,
        };
        base_rgb | (a & 0xFF)
    }

    /// Slightly richer translucent background for the docked right sidebar.
    pub fn sidebar_bg(mode: ThemeMode, material: MaterialStyle, opacity: f32) -> u32 {
        let boosted = (clamp_background_opacity(opacity) + 0.06).min(0.98);
        let a = (boosted * 255.0).round() as u32;
        let base_rgb = match (material, mode) {
            (MaterialStyle::Acrylic, ThemeMode::Dark) => 0x1619_2200,
            (MaterialStyle::Acrylic, ThemeMode::Light) => 0xF5F7_FC00,
            (MaterialStyle::Mica, ThemeMode::Dark) => 0x1B1E_2600,
            (MaterialStyle::Mica, ThemeMode::Light) => 0xF2F4_F900,
            (MaterialStyle::Glass, ThemeMode::Dark) => 0x1C1E_2500,
            (MaterialStyle::Glass, ThemeMode::Light) => 0xFAFB_FD00,
        };
        base_rgb | (a & 0xFF)
    }
}

/// Theme-independent Glass / Acrylic / Mica HUD tokens for surfaces floating over video.
/// Default opacities (`Acrylic 0.76`, `Glass 0.76`, `Mica 0.80`) guarantee WCAG 2.2 AA
/// (`>= 4.5:1`) contrast across pure-black (`#000000`) through pure-white (`#FFFFFF`) frames.
pub struct GlassTokens;

impl GlassTokens {
    pub const TINT_BAR: [f32; 4] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0, 0.76];
    pub const TINT_PANEL: [f32; 4] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0, 0.80];
    pub const BORDER: [f32; 4] = [1.0, 1.0, 1.0, 0.16];
    pub const BORDER_U32: u32 = 0xFFFF_FF28;
    pub const HOVER_BG: u32 = 0xFFFF_FF1E;
    pub const ACTIVE_BG: u32 = 0xFFFF_FF18;
    pub const TRACK_BG: u32 = 0xFFFF_FF32;
    pub const INPUT_BG: u32 = 0x0000_0038;
    pub const DIVIDER: u32 = 0xFFFF_FF1A;
    pub const MENU_HIGHLIGHT: u32 = 0x1D4F_82A6;
    pub const MENU_HIGHLIGHT_BORDER: u32 = 0x6BA8_E540;

    pub const TEXT_PRIMARY: u32 = 0xF5F7_FAFF;
    pub const TEXT_SECONDARY: u32 = 0xD4DA_E6FF;
    pub const ACCENT: u32 = 0xB8C4_FFFF;
    pub const ICON: u32 = 0xF5F7_FAFF;

    /// Acrylic shader params: `[saturation, grain_strength, luminosity_mix, mode=1.0]`.
    pub const ACRYLIC_RGB: [f32; 3] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0];
    pub const ACRYLIC_BORDER: [f32; 4] = [1.0, 1.0, 1.0, 0.20];
    pub const ACRYLIC_PARAMS: [f32; 4] = [1.38, 0.024, 0.26, 1.0];

    /// Glass baseline shader params: `[saturation=1.0, grain=0.0, lum=0.0, mode=0.0]`.
    pub const GLASS_RGB: [f32; 3] = [16.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0];
    pub const GLASS_PARAMS: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

    /// Mica shader params: `[saturation=0.72, grain=0.008, lum=0.35, mode=2.0]`.
    pub const MICA_RGB: [f32; 3] = [24.0 / 255.0, 26.0 / 255.0, 34.0 / 255.0];
    pub const MICA_BORDER: [f32; 4] = [1.0, 1.0, 1.0, 0.12];
    pub const MICA_PARAMS: [f32; 4] = [0.72, 0.008, 0.35, 2.0];

    /// Returns `(tint_bar, tint_panel, border, shader_params)` tuned for user opacity.
    pub fn material_spec(
        material: MaterialStyle,
        opacity: f32,
    ) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
        let bar_a = clamp_background_opacity(opacity);
        let panel_a = (bar_a + 0.04).min(0.98);
        match material {
            MaterialStyle::Acrylic => (
                [
                    Self::ACRYLIC_RGB[0],
                    Self::ACRYLIC_RGB[1],
                    Self::ACRYLIC_RGB[2],
                    bar_a,
                ],
                [
                    Self::ACRYLIC_RGB[0],
                    Self::ACRYLIC_RGB[1],
                    Self::ACRYLIC_RGB[2],
                    panel_a,
                ],
                Self::ACRYLIC_BORDER,
                Self::ACRYLIC_PARAMS,
            ),
            MaterialStyle::Glass => (
                [
                    Self::GLASS_RGB[0],
                    Self::GLASS_RGB[1],
                    Self::GLASS_RGB[2],
                    bar_a,
                ],
                [
                    Self::GLASS_RGB[0],
                    Self::GLASS_RGB[1],
                    Self::GLASS_RGB[2],
                    panel_a,
                ],
                Self::BORDER,
                Self::GLASS_PARAMS,
            ),
            MaterialStyle::Mica => (
                [
                    Self::MICA_RGB[0],
                    Self::MICA_RGB[1],
                    Self::MICA_RGB[2],
                    bar_a,
                ],
                [
                    Self::MICA_RGB[0],
                    Self::MICA_RGB[1],
                    Self::MICA_RGB[2],
                    panel_a,
                ],
                Self::MICA_BORDER,
                Self::MICA_PARAMS,
            ),
        }
    }

    pub fn rgba_u32(rgb: [f32; 4]) -> u32 {
        let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u32;
        let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u32;
        let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u32;
        let a = (rgb[3].clamp(0.0, 1.0) * 255.0).round() as u32;
        (r << 24) | (g << 16) | (b << 8) | a
    }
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
    fn default_materials_meet_wcag_aa_on_black_and_white_video() {
        let black = [0.0, 0.0, 0.0];
        let white = [1.0, 1.0, 1.0];
        for mat in [
            MaterialStyle::Acrylic,
            MaterialStyle::Glass,
            MaterialStyle::Mica,
        ] {
            let (tint_bar, tint_panel, _, _) =
                GlassTokens::material_spec(mat, mat.default_opacity());
            for tint in [tint_bar, tint_panel] {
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
                            "{mat:?} contrast {ratio:.2}:1 fell below WCAG AA 4.5:1"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn theme_buttons_meet_wcag_aa_in_dark_and_light_modes() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let t = ThemeTokens::for_mode(mode);
            for bg in [t.bg_surface, t.accent_selected, t.bg_window] {
                let ratio = contrast_ratio(rgba_u32_to_rgb(t.text_primary), rgba_u32_to_rgb(bg));
                assert!(
                    ratio >= 4.5,
                    "{mode:?} button contrast {ratio:.2}:1 fell below WCAG AA 4.5:1"
                );
            }
        }
    }
}
