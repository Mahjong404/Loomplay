//! Interactive SeekTimeline (`3px -> 6px` hover expand), BottomControls bar / glass capsule,
//! Speed & Volume inline popovers, standard-mode 44px DanmakuBar strip, and OSD Toast.

use crate::shell::{
    ActivePopover, BOTTOM_BAR_HEIGHT_PX, DANMAKU_BAR_HEIGHT_PX, PlayerCommand, PlayerShellView,
    SIDEBAR_WIDTH_PX,
};
use crate::tokens::{GlassTokens, ThemeTokens};
use gpui::{Context, IntoElement, MouseButton, MouseDownEvent, div, prelude::*, px, rgba};
use loom_player_core::playback::format_time_readout;
use loom_player_core::view_state::{BaseLayout, EffectiveMode};

const SPEED_OPTIONS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];
const VOLUME_OPTIONS: &[f64] = &[150.0, 100.0, 75.0, 50.0, 25.0, 0.0];

pub fn render_bottom_controls(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    glass_hud: bool,
    sidebar_docked: bool,
    bar_width_px: f32,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let snap = view.snapshot();
    let mode = view.view_state().effective_mode();
    let is_mini = mode == EffectiveMode::MiniOnTop;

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

    let bottom_offset = if glass_hud {
        px(16.0)
    } else {
        px(DANMAKU_BAR_HEIGHT_PX)
    };
    let left_offset = if glass_hud { px(24.0) } else { px(0.0) };
    let right_offset = if glass_hud {
        px(24.0)
    } else if sidebar_docked {
        px(SIDEBAR_WIDTH_PX)
    } else {
        px(0.0)
    };

    let progress = snap.progress_ratio();
    let track_h = if view.timeline_hovered() { 6.0 } else { 3.0 };
    let track_w = (bar_width_px - 32.0).max(40.0);
    let fill_w = (track_w * progress).clamp(0.0, track_w);
    let bar_left_x = if glass_hud { 24.0 } else { 0.0 } + 16.0;
    let duration_secs = snap.duration_secs;
    let time_label = format_time_readout(
        snap.position_secs,
        snap.duration_secs,
        view.show_remaining_time(),
    );

    let btn = |id: &'static str, label: String, active: bool| {
        div()
            .id(id)
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_xs()
            .text_color(if active { accent } else { text_secondary })
            .hover(move |s| s.bg(hover_bg))
            .child(label)
    };

    div()
        .id("bottom-control-bar")
        .absolute()
        .bottom(bottom_offset)
        .left(left_offset)
        .right(right_offset)
        .h(px(BOTTOM_BAR_HEIGHT_PX))
        .when(glass_hud && !view.blur_enabled(), |d| {
            d.rounded(px(12.0)).border_1().border_color(border)
        })
        .when(!glass_hud, |d| d.border_t_1().border_color(border))
        .bg(bar_bg)
        .text_color(text_primary)
        .px_4()
        .pt(px(4.0))
        .pb(px(4.0))
        .flex()
        .flex_col()
        .justify_between()
        // Interactive SeekTimeline (3px resting -> 6px hovered)
        .child(
            div()
                .id("seek-timeline-hit")
                .w_full()
                .h(px(14.0))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_hover(cx.listener(|v, hovered: &bool, _, cx| {
                    v.set_timeline_hovered(*hovered, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                        if duration_secs > 0.0 {
                            let x = f32::from(ev.position.x) - bar_left_x;
                            let ratio = (x / track_w).clamp(0.0, 1.0);
                            v.dispatch_command(
                                PlayerCommand::SeekAbsolute(f64::from(ratio) * duration_secs),
                                cx,
                            );
                        }
                    }),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(track_h))
                        .rounded(px(3.0))
                        .bg(rgba(0xFFFF_FF30))
                        .relative()
                        .child(div().h_full().w(px(fill_w)).rounded(px(3.0)).bg(accent)),
                ),
        )
        // Main button row
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("btn-play-pause")
                                .h(px(28.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::TogglePause, cx);
                                }))
                                .child(if snap.paused {
                                    "▶ 播放"
                                } else {
                                    "⏸ 暂停"
                                }),
                        )
                        .child(
                            div()
                                .id("btn-time-readout")
                                .h(px(28.0))
                                .px(px(6.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(text_secondary)
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.toggle_remaining_time(cx);
                                }))
                                .child(time_label),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(!is_mini, |row| {
                            row.child(
                                btn(
                                    "btn-speed",
                                    format!("{:.2}x", snap.speed),
                                    view.active_popover() == ActivePopover::Speed,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Speed, cx);
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    "btn-volume",
                                    if snap.muted {
                                        "🔇 静音".to_string()
                                    } else {
                                        format!("🔊 {:.0}%", snap.volume_pct)
                                    },
                                    view.active_popover() == ActivePopover::Volume,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Volume, cx);
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    "btn-wide",
                                    "宽屏".to_string(),
                                    view.view_state().base_layout == BaseLayout::Wide && !glass_hud,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_wide(cx);
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    "btn-fill",
                                    "铺满".to_string(),
                                    view.view_state().window_fill,
                                )
                                .on_click(cx.listener(
                                    |v, _, window, cx| {
                                        v.toggle_window_fill(window, cx);
                                    },
                                )),
                            )
                        })
                        .child(
                            btn("btn-mini", "📌".to_string(), is_mini).on_click(cx.listener(
                                |v, _, window, cx| {
                                    v.toggle_mini_ontop(window, cx);
                                },
                            )),
                        )
                        .child(
                            btn(
                                "btn-fullscreen",
                                if view.view_state().fullscreen {
                                    "退出全屏".to_string()
                                } else {
                                    "⛶".to_string()
                                },
                                view.view_state().fullscreen,
                            )
                            .on_click(cx.listener(
                                |v, _, window, cx| {
                                    v.toggle_fullscreen(window, cx);
                                },
                            )),
                        ),
                ),
        )
}

pub fn render_danmaku_bar(view: &PlayerShellView, sidebar_docked: bool) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let right_offset = if sidebar_docked {
        px(SIDEBAR_WIDTH_PX)
    } else {
        px(0.0)
    };
    div()
        .id("danmaku-shortcut-bar")
        .absolute()
        .bottom_0()
        .left_0()
        .right(right_offset)
        .h(px(DANMAKU_BAR_HEIGHT_PX))
        .bg(rgba(theme.bg_window))
        .border_t_1()
        .border_color(rgba(theme.border_subtle))
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .text_color(rgba(theme.text_secondary))
        .child("弹幕条（Phase 3 接入 osd-overlay 无冲突弹幕） · 快捷键：Space 暂停 / 长按 → 2.0x / W 宽屏 / T 铺满 / F 全屏 / P 置顶小窗")
        .child(view.adapter_name().to_string())
}

pub fn render_active_popover(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    glass_hud: bool,
    sidebar_docked: bool,
) -> Option<impl IntoElement> {
    let pop = view.active_popover();
    if pop == ActivePopover::None {
        return None;
    }
    let bottom_px = if glass_hud {
        16.0 + BOTTOM_BAR_HEIGHT_PX + 8.0
    } else {
        DANMAKU_BAR_HEIGHT_PX + BOTTOM_BAR_HEIGHT_PX + 8.0
    };
    let right_px = if glass_hud {
        96.0
    } else if sidebar_docked {
        SIDEBAR_WIDTH_PX + 72.0
    } else {
        72.0
    };
    let snap = view.snapshot();

    let mut panel = div()
        .id("control-popover")
        .absolute()
        .bottom(px(bottom_px))
        .right(px(right_px))
        .w(px(116.0))
        .rounded(px(10.0))
        .bg(rgba(0x1012_18E6))
        .border_1()
        .border_color(rgba(0xFFFF_FF28))
        .p_2()
        .flex()
        .flex_col()
        .gap_1()
        .text_xs()
        .text_color(rgba(GlassTokens::TEXT_PRIMARY));

    match pop {
        ActivePopover::Speed => {
            for &spd in SPEED_OPTIONS {
                let active = (snap.speed - spd).abs() < 0.02;
                panel = panel.child(
                    div()
                        .id(("speed-opt", (spd * 100.0) as usize))
                        .h(px(26.0))
                        .px_2()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_color(if active {
                            rgba(GlassTokens::ACCENT)
                        } else {
                            rgba(GlassTokens::TEXT_PRIMARY)
                        })
                        .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
                            v.close_popover(cx);
                        }))
                        .child(format!("{spd:.2}x"))
                        .when(active, |d| d.child("✓")),
                );
            }
        }
        ActivePopover::Volume => {
            panel = panel.child(
                div()
                    .id("vol-mute-toggle")
                    .h(px(26.0))
                    .px_2()
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::ToggleMute, cx);
                    }))
                    .child(if snap.muted {
                        "取消静音"
                    } else {
                        "静音 (M)"
                    }),
            );
            for &vol in VOLUME_OPTIONS {
                let active = !snap.muted && (snap.volume_pct - vol).abs() < 1.0;
                panel = panel.child(
                    div()
                        .id(("vol-opt", vol as usize))
                        .h(px(26.0))
                        .px_2()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_color(if active {
                            rgba(GlassTokens::ACCENT)
                        } else {
                            rgba(GlassTokens::TEXT_PRIMARY)
                        })
                        .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetVolume(vol), cx);
                            v.close_popover(cx);
                        }))
                        .child(format!("{vol:.0}%"))
                        .when(active, |d| d.child("✓")),
                );
            }
        }
        ActivePopover::None => {}
    }

    Some(panel)
}

pub fn render_osd_toast(text: &str) -> impl IntoElement {
    div()
        .id("osd-toast")
        .absolute()
        .top(px(56.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px_4()
                .py(px(6.0))
                .rounded(px(16.0))
                .bg(rgba(0x1012_18CC))
                .border_1()
                .border_color(rgba(0xFFFF_FF24))
                .text_xs()
                .text_color(rgba(GlassTokens::TEXT_PRIMARY))
                .child(text.to_string()),
        )
}
