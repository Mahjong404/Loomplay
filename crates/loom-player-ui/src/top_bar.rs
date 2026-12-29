//! Client-drawn 40px top control bar with drag region, title truncation protection,
//! theme-adaptive badges, rounded monochrome SVG icons, settings gear, sidebar toggle,
//! and native-feel Minimize / Maximize / Close window controls.

use crate::icons::{IconKind, svg_icon};
use crate::shell::{PlayerCommand, PlayerShellView};
use crate::tokens::{GlassTokens, LayoutTokens, RadiusTokens, ThemeMode, ThemeTokens};
use crate::widgets::{badge, icon_button};
use gpui::{
    Context, IntoElement, MouseButton, Window, WindowControlArea, div, prelude::*, px, rgba,
};
use loom_player_core::view_state::EffectiveMode;

pub fn render_top_bar(
    view: &PlayerShellView,
    window: &Window,
    cx: &mut Context<PlayerShellView>,
    glass_hud: bool,
    sidebar_docked: bool,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let text_primary = if glass_hud {
        rgba(GlassTokens::TEXT_PRIMARY)
    } else {
        rgba(theme.text_primary)
    };
    let text_secondary = if glass_hud {
        rgba(GlassTokens::TEXT_SECONDARY)
    } else {
        rgba(theme.text_secondary)
    };
    let accent = if glass_hud {
        rgba(GlassTokens::ACCENT)
    } else {
        rgba(theme.accent_primary)
    };
    let chip_bg = if glass_hud {
        rgba(GlassTokens::ACTIVE_BG)
    } else {
        rgba(theme.bg_chip)
    };
    let hover_bg = if glass_hud {
        rgba(GlassTokens::HOVER_BG)
    } else {
        rgba(theme.bg_control_hover)
    };
    let active_bg = if glass_hud {
        rgba(GlassTokens::ACTIVE_BG)
    } else {
        rgba(theme.accent_selected)
    };
    let bar_bg = if glass_hud && view.blur_enabled() {
        rgba(0x0000_0000)
    } else if glass_hud {
        let (bar, _, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(bar))
    } else {
        rgba(ThemeTokens::chrome_bg(
            view.theme_mode(),
            view.material_style(),
            view.background_opacity(),
        ))
    };
    let border = rgba(theme.border_subtle);
    let snap = view.snapshot();
    let is_max = window.is_maximized();
    let is_mini = view.view_state().effective_mode() == EffectiveMode::MiniOnTop;

    let mut badges = div().flex().items_center().gap_1().flex_shrink_0();
    if !is_mini {
        if let Some(hwdec) = &snap.hwdec {
            badges = badges.child(badge(hwdec.to_ascii_uppercase(), chip_bg, accent));
        }
        if let Some(hz) = snap.monitor_hz {
            badges = badges.child(badge(format!("{hz:.0}Hz"), chip_bg, text_secondary));
        }
    } else {
        badges = badges.child(badge("置顶小窗", chip_bg, accent));
    }

    div()
        .id("top-control-bar")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(LayoutTokens::TOP_BAR_H))
        .bg(bar_bg)
        .when(!glass_hud, |d| d.border_b_1().border_color(border))
        .pl_4()
        .pr_1()
        .flex()
        .items_center()
        .gap_2()
        .text_color(text_primary)
        // Title (truncation-safe) & compact status badges
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .text_sm()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(view.media_title().to_string()),
                )
                .child(badges),
        )
        // Draggable free space (WindowControlArea::Drag) + double-click to maximize/restore
        .child(
            div()
                .id("titlebar-drag-area")
                .flex_1()
                .h_full()
                .min_w(px(24.0))
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, ev: &gpui::MouseDownEvent, window, _| {
                        if ev.click_count == 2 {
                            window.zoom_window();
                        }
                    }),
                ),
        )
        // Right utility & window controls
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .when(!is_mini, |row| {
                    row.child(
                        icon_button(
                            "top-open-btn",
                            IconKind::Folder,
                            15.0,
                            false,
                            accent,
                            text_secondary,
                            hover_bg,
                            active_bg,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::OpenVideoDialog, cx);
                        })),
                    )
                    .child(
                        icon_button(
                            "top-sidebar-btn",
                            IconKind::Sidebar,
                            15.0,
                            sidebar_docked || view.view_state().drawer_open,
                            accent,
                            text_secondary,
                            hover_bg,
                            active_bg,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_sidebar(cx);
                        })),
                    )
                })
                .child(
                    icon_button(
                        "top-settings-btn",
                        IconKind::Settings,
                        15.0,
                        view.settings_modal_open(),
                        accent,
                        text_secondary,
                        hover_bg,
                        active_bg,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.toggle_settings_modal(cx);
                    })),
                )
                .child(
                    icon_button(
                        "top-theme-btn",
                        match view.theme_mode() {
                            ThemeMode::Dark => IconKind::ThemeDark,
                            ThemeMode::Light => IconKind::ThemeLight,
                        },
                        15.0,
                        false,
                        accent,
                        text_secondary,
                        hover_bg,
                        active_bg,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.toggle_theme(cx);
                    })),
                )
                .child(
                    div()
                        .id("win-minimize-btn")
                        .w(px(34.0))
                        .h(px(LayoutTokens::CONTROL_H))
                        .rounded(px(RadiusTokens::MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.minimize_window();
                        }))
                        .child(svg_icon(IconKind::Minimize, 14.0, text_primary)),
                )
                .child(
                    div()
                        .id("win-maximize-btn")
                        .w(px(34.0))
                        .h(px(LayoutTokens::CONTROL_H))
                        .rounded(px(RadiusTokens::MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.zoom_window();
                        }))
                        .child(svg_icon(
                            if is_max {
                                IconKind::Restore
                            } else {
                                IconKind::Maximize
                            },
                            12.0,
                            text_primary,
                        )),
                )
                .child(
                    div()
                        .id("win-close-btn")
                        .w(px(34.0))
                        .h(px(LayoutTokens::CONTROL_H))
                        .rounded(px(RadiusTokens::MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(rgba(theme.danger_hover)).text_color(rgba(0xFFFF_FFFF))
                        })
                        .on_click(cx.listener(|_, _, window, _| {
                            window.remove_window();
                        }))
                        .child(svg_icon(IconKind::Close, 14.0, text_primary)),
                ),
        )
}
