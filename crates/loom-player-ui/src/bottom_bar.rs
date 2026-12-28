//! Interactive SeekTimeline (`3px -> 6px` hover expand + intro/outro markers),
//! BottomControls bar / glass capsule, Speed/Volume/Subtitle(Dual)/Audio popovers,
//! standard-mode 44px DanmakuBar, Skip Intro/Outro capsule, and OSD Toast.

use crate::shell::{
    ActivePopover, BOTTOM_BAR_HEIGHT_PX, DANMAKU_BAR_HEIGHT_PX, PlayerCommand, PlayerShellView,
    SIDEBAR_WIDTH_PX,
};
use crate::tokens::{GlassTokens, ThemeTokens};
use gpui::{
    Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, div, img, prelude::*, px,
    rgba,
};
use loom_player_core::playback::{format_time_readout, format_time_secs};
use loom_player_core::view_state::{BaseLayout, EffectiveMode, SidebarTab};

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
    let enh = view.enhance_state();
    let dm = view.danmaku_state();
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

    let displayed_pos = view.displayed_position_secs();
    let progress = if snap.duration_secs > 0.0 {
        (displayed_pos / snap.duration_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let track_h = if view.reduced_motion() {
        4.0
    } else if view.timeline_hovered() || view.is_seeking() {
        6.0
    } else {
        3.0
    };
    let track_w = (bar_width_px - 32.0).max(40.0);
    let fill_w = (track_w * progress).clamp(0.0, track_w);
    let bar_left_x = if glass_hud { 24.0 } else { 0.0 } + 16.0;
    let duration_secs = snap.duration_secs;
    let time_label = format_time_readout(
        displayed_pos,
        snap.duration_secs,
        view.show_remaining_time(),
    );

    let intro_w = enh
        .intro_end_secs
        .filter(|_| duration_secs > 0.0)
        .map(|end| ((end / duration_secs).clamp(0.0, 1.0) as f32) * track_w);
    let outro_seg = enh
        .outro_start_secs
        .filter(|_| duration_secs > 0.0)
        .map(|start| {
            let x = ((start / duration_secs).clamp(0.0, 1.0) as f32) * track_w;
            (x, (track_w - x).max(0.0))
        });

    let btn = |id: &'static str, label: String, active: bool| {
        div()
            .id(id)
            .h(px(28.0))
            .px(px(7.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_xs()
            .text_color(if active { accent } else { text_secondary })
            .hover(move |s| s.bg(hover_bg))
            .child(label)
    };

    let has_multi_ep = view.episodes().len() > 1;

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
        // Interactive SeekTimeline (3px resting -> 6px hovered, with intro/outro highlight bands)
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
                .on_mouse_move(cx.listener(move |v, ev: &MouseMoveEvent, _, cx| {
                    if v.is_seeking() {
                        v.update_seek_drag(f32::from(ev.position.x), cx);
                    } else if duration_secs > 0.0 && v.timeline_hovered() {
                        let raw_x = f32::from(ev.position.x);
                        let ratio = ((raw_x - bar_left_x) / track_w).clamp(0.0, 1.0);
                        v.update_timeline_hover_pos(raw_x, f64::from(ratio) * duration_secs, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                        v.begin_seek_drag(
                            f32::from(ev.position.x),
                            bar_left_x,
                            track_w,
                            duration_secs,
                            cx,
                        );
                    }),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(track_h))
                        .rounded(px(3.0))
                        .bg(rgba(0xFFFF_FF30))
                        .relative()
                        .when_some(intro_w, |bar, iw| {
                            bar.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(iw))
                                    .bg(rgba(0xF1BC_7788)),
                            )
                        })
                        .when_some(outro_seg, |bar, (ox, ow)| {
                            bar.child(
                                div()
                                    .absolute()
                                    .left(px(ox))
                                    .top_0()
                                    .h_full()
                                    .w(px(ow))
                                    .bg(rgba(0xF1BC_7788)),
                            )
                        })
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
                        .gap_1()
                        .child(
                            div()
                                .id("btn-play-pause")
                                .h(px(28.0))
                                .px(px(9.0))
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
                        .when(has_multi_ep && !is_mini, |row| {
                            row.child(btn("btn-next-ep", "⏭".to_string(), false).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::NextEpisode, cx);
                                }),
                            ))
                        })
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
                            row.when(glass_hud, |r| {
                                r.child(
                                    btn("btn-danmaku-fs", "弹".to_string(), dm.settings.enabled)
                                        .on_click(cx.listener(|v, _, _, cx| {
                                            v.toggle_danmaku_enabled(cx);
                                        })),
                                )
                            })
                            .child(
                                btn(
                                    "btn-enhance-quick",
                                    "增强".to_string(),
                                    view.view_state().active_tab == SidebarTab::Enhance
                                        && (sidebar_docked || view.view_state().drawer_open),
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.open_sidebar_tab(SidebarTab::Enhance, cx);
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    "btn-subtitles",
                                    "字幕".to_string(),
                                    view.active_popover() == ActivePopover::Subtitle,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Subtitle, cx);
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    "btn-audio",
                                    "音轨".to_string(),
                                    view.active_popover() == ActivePopover::Audio,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Audio, cx);
                                    },
                                )),
                            )
                            .child(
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
                                        "🔇".to_string()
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
                                    "宽".to_string(),
                                    view.view_state().base_layout == BaseLayout::Wide && !glass_hud,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_wide(cx);
                                    },
                                )),
                            )
                            .child(
                                btn("btn-fill", "铺".to_string(), view.view_state().window_fill)
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.toggle_window_fill(window, cx);
                                    })),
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
                                    "退出".to_string()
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

pub fn render_danmaku_bar(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    sidebar_docked: bool,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let dm = view.danmaku_state();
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
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("dm-bar-toggle")
                        .px_2()
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(rgba(theme.accent_selected))
                        .text_color(if dm.settings.enabled {
                            rgba(theme.accent_primary)
                        } else {
                            rgba(theme.text_secondary)
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_danmaku_enabled(cx);
                        }))
                        .child(if dm.settings.enabled {
                            "弹幕开 (D)"
                        } else {
                            "弹幕关 (D)"
                        }),
                )
                .child(
                    div()
                        .id("dm-bar-load")
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::LoadDanmakuDialog, cx);
                        }))
                        .child("加载本地弹幕"),
                )
                .child(format!("已载入 {} 条", dm.total_count)),
        )
        .child(view.adapter_name().to_string())
}

pub fn render_skip_capsule(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    glass_hud: bool,
) -> Option<impl IntoElement> {
    let snap = view.snapshot();
    if !snap.has_media {
        return None;
    }
    let enh = view.enhance_state();
    let in_intro = enh
        .intro_end_secs
        .is_some_and(|end| snap.position_secs < end && end > 1.0);
    let in_outro = enh
        .outro_start_secs
        .is_some_and(|start| snap.position_secs >= start && start > 1.0);
    if !in_intro && !in_outro {
        return None;
    }
    let bottom_px = if glass_hud {
        16.0 + BOTTOM_BAR_HEIGHT_PX + 12.0
    } else {
        DANMAKU_BAR_HEIGHT_PX + BOTTOM_BAR_HEIGHT_PX + 12.0
    };
    let label = if in_intro {
        format!(
            "跳过片头 ({})",
            format_time_secs(enh.intro_end_secs.unwrap_or(0.0))
        )
    } else {
        "跳过片尾".to_string()
    };

    Some(
        div()
            .id("skip-interval-capsule")
            .absolute()
            .left(px(20.0))
            .bottom(px(bottom_px))
            .px_3()
            .py(px(6.0))
            .rounded(px(14.0))
            .bg(rgba(0x1012_18D8))
            .border_1()
            .border_color(rgba(0xFFFF_FF28))
            .cursor_pointer()
            .text_xs()
            .text_color(rgba(GlassTokens::ACCENT))
            .on_click(cx.listener(move |v, _, _, cx| {
                if in_intro {
                    v.dispatch_command(PlayerCommand::SkipIntroNow, cx);
                } else {
                    v.dispatch_command(PlayerCommand::SkipOutroNow, cx);
                }
            }))
            .child(label),
    )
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
    let tracks = view.track_state();
    let panel_w = match pop {
        ActivePopover::Subtitle | ActivePopover::Audio => 220.0,
        _ => 116.0,
    };

    let mut panel = div()
        .id("control-popover")
        .absolute()
        .bottom(px(bottom_px))
        .right(px(right_px))
        .w(px(panel_w))
        .rounded(px(10.0))
        .bg(rgba(0x1012_18EC))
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
        ActivePopover::Subtitle => {
            panel = panel
                .child(
                    div()
                        .text_color(rgba(GlassTokens::TEXT_SECONDARY))
                        .child("主字幕 (sid)"),
                )
                .child(
                    div()
                        .id("sub-pri-off")
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetPrimarySub(None), cx);
                        }))
                        .child("关闭主字幕")
                        .when(tracks.active_primary_sub.is_none(), |d| d.child("✓")),
                );
            for t in &tracks.sub_tracks {
                let tid = t.id;
                let active = tracks.active_primary_sub == Some(tid);
                panel = panel.child(
                    div()
                        .id(("sub-pri", tid as usize))
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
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
                            v.dispatch_command(PlayerCommand::SetPrimarySub(Some(tid)), cx);
                        }))
                        .child(t.label.clone())
                        .when(active, |d| d.child("✓")),
                );
            }
            panel = panel
                .child(
                    div()
                        .mt_1()
                        .pt_1()
                        .border_t_1()
                        .border_color(rgba(0xFFFF_FF1E))
                        .text_color(rgba(GlassTokens::TEXT_SECONDARY))
                        .child("副字幕 (secondary-sid)"),
                )
                .child(
                    div()
                        .id("sub-sec-off")
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetSecondarySub(None), cx);
                        }))
                        .child("关闭副字幕")
                        .when(tracks.active_secondary_sub.is_none(), |d| d.child("✓")),
                );
            for t in &tracks.sub_tracks {
                let tid = t.id;
                let active = tracks.active_secondary_sub == Some(tid);
                panel = panel.child(
                    div()
                        .id(("sub-sec", tid as usize))
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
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
                            v.dispatch_command(PlayerCommand::SetSecondarySub(Some(tid)), cx);
                        }))
                        .child(t.label.clone())
                        .when(active, |d| d.child("✓")),
                );
            }
            panel = panel.child(
                div()
                    .mt_1()
                    .pt_1()
                    .border_t_1()
                    .border_color(rgba(0xFFFF_FF1E))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("sub-delay-minus")
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::AdjustSubDelay(-0.1), cx);
                            }))
                            .child("-0.1s"),
                    )
                    .child(format!("延迟 {:+.1}s", tracks.sub_delay_secs))
                    .child(
                        div()
                            .id("sub-delay-plus")
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFF_FF1E)))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::AdjustSubDelay(0.1), cx);
                            }))
                            .child("+0.1s"),
                    ),
            );
            panel = panel.child(
                div()
                    .id("sub-add-ext")
                    .mt_1()
                    .h(px(26.0))
                    .px_2()
                    .rounded(px(5.0))
                    .bg(rgba(0xFFFF_FF18))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::AddSubtitleDialog, cx);
                        v.close_popover(cx);
                    }))
                    .child("加载外挂字幕..."),
            );
        }
        ActivePopover::Audio => {
            panel = panel.child(
                div()
                    .text_color(rgba(GlassTokens::TEXT_SECONDARY))
                    .child("音轨选择 (aid)"),
            );
            if tracks.audio_tracks.is_empty() {
                panel = panel.child(
                    div()
                        .text_color(rgba(GlassTokens::TEXT_SECONDARY))
                        .child("无可用音轨"),
                );
            } else {
                for t in &tracks.audio_tracks {
                    let tid = t.id;
                    let active = tracks.active_audio == Some(tid);
                    panel = panel.child(
                        div()
                            .id(("aud-opt", tid as usize))
                            .h(px(26.0))
                            .px_2()
                            .rounded(px(5.0))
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
                                v.dispatch_command(PlayerCommand::SetAudioTrack(Some(tid)), cx);
                                v.close_popover(cx);
                            }))
                            .child(t.label.clone())
                            .when(active, |d| d.child("✓")),
                    );
                }
            }
        }
        ActivePopover::None => {}
    }

    Some(panel)
}

pub fn render_hover_thumb_preview(
    view: &PlayerShellView,
    glass_hud: bool,
) -> Option<impl IntoElement> {
    let (cursor_x, secs, thumb) = view.hover_seek_preview()?;
    let card_w = 168.0f32;
    let left_px = (cursor_x - card_w * 0.5).max(16.0);
    let bottom_px = if glass_hud {
        16.0 + BOTTOM_BAR_HEIGHT_PX + 10.0
    } else {
        DANMAKU_BAR_HEIGHT_PX + BOTTOM_BAR_HEIGHT_PX + 10.0
    };
    Some(
        div()
            .id("seek-hover-preview")
            .absolute()
            .left(px(left_px))
            .bottom(px(bottom_px))
            .w(px(card_w))
            .rounded(px(8.0))
            .bg(rgba(0x1012_18EB))
            .border_1()
            .border_color(rgba(0xFFFF_FF28))
            .p_1()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .when_some(thumb, |card, image| {
                card.child(img(image).w(px(160.0)).h(px(90.0)).rounded(px(5.0)))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(rgba(GlassTokens::TEXT_PRIMARY))
                    .child(format_time_secs(secs)),
            ),
    )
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
