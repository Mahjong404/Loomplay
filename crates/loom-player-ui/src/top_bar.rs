//! Client-drawn 40px top control bar with drag region, live status badges, theme toggle,
//! drawer toggle, and native-feel Minimize / Maximize / Close window controls.

use crate::shell::{PlayerCommand, PlayerShellView, TOP_BAR_HEIGHT_PX};
use crate::tokens::{GlassTokens, ThemeMode, ThemeTokens};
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
    let bar_bg = if glass_hud && view.blur_enabled() {
        rgba(0x0000_0000)
    } else if glass_hud {
        rgba(0x1012_18CC)
    } else {
        rgba(theme.bg_window)
    };
    let hover_bg = if glass_hud {
        rgba(0xFFFF_FF24)
    } else {
        rgba(theme.accent_selected)
    };
    let border = rgba(theme.border_subtle);
    let snap = view.snapshot();
    let is_max = window.is_maximized();
    let is_mini = view.view_state().effective_mode() == EffectiveMode::MiniOnTop;

    let mut badges = div().flex().items_center().gap_1();
    if let Some(hwdec) = &snap.hwdec {
        badges = badges.child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(rgba(0xFFFF_FF14))
                .text_xs()
                .text_color(accent)
                .child(hwdec.to_ascii_uppercase()),
        );
    }
    if let Some(hz) = snap.monitor_hz {
        badges = badges.child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(rgba(0xFFFF_FF14))
                .text_xs()
                .text_color(text_secondary)
                .child(format!("{hz:.0}Hz")),
        );
    }
    if is_mini {
        badges = badges.child(
            div()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(rgba(0xFFFF_FF18))
                .text_xs()
                .text_color(accent)
                .child("置顶小窗"),
        );
    }

    div()
        .id("top-control-bar")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(TOP_BAR_HEIGHT_PX))
        .bg(bar_bg)
        .when(!glass_hud, |d| d.border_b_1().border_color(border))
        .pl_4()
        .pr_1()
        .flex()
        .items_center()
        .gap_2()
        .text_color(text_primary)
        // Title & hardware badges
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_sm().child(view.media_title().to_string()))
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
                .when(!is_mini, |row| {
                    row.child(
                        div()
                            .id("top-open-btn")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(text_secondary)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::OpenVideoDialog, cx);
                            }))
                            .child("打开"),
                    )
                })
                .when(!sidebar_docked && !is_mini, |row| {
                    row.child(
                        div()
                            .id("top-drawer-btn")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(text_secondary)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.toggle_drawer(cx);
                            }))
                            .child("抽屉"),
                    )
                })
                .child(
                    div()
                        .id("top-theme-btn")
                        .h(px(28.0))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(text_secondary)
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_theme(cx);
                        }))
                        .child(match view.theme_mode() {
                            ThemeMode::Dark => "暗",
                            ThemeMode::Light => "亮",
                        }),
                )
                .child(
                    div()
                        .id("win-minimize-btn")
                        .w(px(34.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_xs()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.minimize_window();
                        }))
                        .child("—"),
                )
                .child(
                    div()
                        .id("win-maximize-btn")
                        .w(px(34.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_xs()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.zoom_window();
                        }))
                        .child(if is_max { "❐" } else { "□" }),
                )
                .child(
                    div()
                        .id("win-close-btn")
                        .w(px(34.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_sm()
                        .hover(|s| s.bg(rgba(0xD938_48FF)).text_color(rgba(0xFFFF_FFFF)))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.remove_window();
                        }))
                        .child("×"),
                ),
        )
}
