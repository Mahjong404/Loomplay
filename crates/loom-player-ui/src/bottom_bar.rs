//! Unified bottom control bar (`Classic` default / `Capsule` optional, identical across
//! windowed and fullscreen modes; 44px danmaku shortcut bar removed), interactive
//! SeekTimeline with hover thumb & dual-edge clamped thumbnail preview, Volume slider
//! popover, scrollable dual-subtitle popover, Speed/Audio popovers, Skip capsule,
//! and OSD Toast. All overlays expose logical rects for `blur_rects`.

use crate::icons::{IconKind, svg_icon};
use crate::shell::{ActivePopover, PlayerCommand, PlayerShellView};
use crate::tokens::{GlassTokens, LayoutTokens, RadiusTokens, ThemeTokens};
use crate::widgets::{anchored_slider, icon_button, text_pill};
use gpui::{
    Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, div, img, prelude::*, px,
    rgba,
};
use loom_player_core::playback::{format_time_readout, format_time_secs};
use loom_player_core::settings::ControlBarStyle;
use loom_player_core::view_state::{EffectiveMode, SidebarTab};

const SPEED_OPTIONS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];

pub fn bar_height_for(style: ControlBarStyle) -> f32 {
    match style {
        ControlBarStyle::Classic => LayoutTokens::CLASSIC_BAR_H,
        ControlBarStyle::Capsule => LayoutTokens::CAPSULE_BAR_H,
    }
}

pub fn bottom_bar_rect_logical(style: ControlBarStyle, avail_width: f32) -> (f32, f32, f32, f32) {
    let h = bar_height_for(style);
    match style {
        ControlBarStyle::Capsule => {
            let max_w = (avail_width - 48.0).max(200.0);
            let w = max_w.min(LayoutTokens::CAPSULE_MAX_W);
            let left = (avail_width - w) * 0.5;
            (left, w, LayoutTokens::CAPSULE_BOTTOM_OFFSET, h)
        }
        ControlBarStyle::Classic => (0.0, avail_width.max(120.0), 0.0, h),
    }
}

pub fn hover_thumb_rect_logical(
    view: &PlayerShellView,
    avail_width: f32,
    vp_h: f32,
) -> Option<(f32, f32, f32, f32)> {
    let (cursor_x, _, thumb) = view.hover_seek_preview()?;
    let card_w = 172.0f32;
    let card_h = if thumb.is_some() { 118.0 } else { 30.0 };
    let (_, _, bar_bottom, bar_h) = bottom_bar_rect_logical(view.control_bar_style(), avail_width);
    let bottom_px = bar_bottom + bar_h + 10.0;
    let left_px = (cursor_x - card_w * 0.5).clamp(12.0, (avail_width - card_w - 12.0).max(12.0));
    let top_px = (vp_h - bottom_px - card_h).max(LayoutTokens::TOP_BAR_H + 8.0);
    Some((left_px, top_px, card_w, card_h))
}

pub fn skip_capsule_rect_logical(
    view: &PlayerShellView,
    avail_width: f32,
    vp_h: f32,
) -> Option<(f32, f32, f32, f32, bool)> {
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
    let (_, _, bar_bottom, bar_h) = bottom_bar_rect_logical(view.control_bar_style(), avail_width);
    let w = if in_intro { 132.0 } else { 88.0 };
    let h = 30.0;
    let left = 20.0;
    let top = (vp_h - (bar_bottom + bar_h + 12.0) - h).max(LayoutTokens::TOP_BAR_H + 8.0);
    Some((left, top, w, h, in_intro))
}

pub fn popover_rect_logical(
    view: &PlayerShellView,
    avail_width: f32,
    vp_h: f32,
) -> Option<(f32, f32, f32, f32)> {
    let pop = view.active_popover();
    if pop == ActivePopover::None {
        return None;
    }
    let (bar_left, bar_w, bar_bottom, bar_h) =
        bottom_bar_rect_logical(view.control_bar_style(), avail_width);
    let bar_right = bar_left + bar_w;
    let (panel_w, panel_h, offset_from_right) = match pop {
        ActivePopover::Subtitle => {
            let max_h =
                (vp_h - LayoutTokens::TOP_BAR_H - bar_bottom - bar_h - 32.0).clamp(160.0, 340.0);
            let rows = (view.track_state().sub_tracks.len() * 2 + 2) as f32;
            let est_h = (130.0 + rows * 26.0).min(max_h);
            (236.0, est_h, 198.0)
        }
        ActivePopover::Audio => {
            let rows = view.track_state().audio_tracks.len().max(1) as f32;
            (214.0, (44.0 + rows * 28.0).min(260.0), 162.0)
        }
        ActivePopover::Speed => (116.0, 12.0 + SPEED_OPTIONS.len() as f32 * 28.0, 126.0),
        ActivePopover::Volume => (208.0, 78.0, 72.0),
        ActivePopover::None => return None,
    };
    let left = (bar_right - offset_from_right - panel_w * 0.5)
        .clamp(12.0, (avail_width - panel_w - 12.0).max(12.0));
    let top = (vp_h - (bar_bottom + bar_h + 8.0) - panel_h).max(LayoutTokens::TOP_BAR_H + 8.0);
    Some((left, top, panel_w, panel_h))
}

pub fn osd_toast_rect_logical(text: &str, avail_width: f32) -> (f32, f32, f32, f32) {
    let char_count = text.chars().count() as f32;
    let w = (char_count * 10.5 + 34.0).clamp(112.0, (avail_width - 48.0).max(140.0));
    let h = 30.0;
    let x = ((avail_width - w) * 0.5).max(12.0);
    let y = LayoutTokens::TOP_BAR_H + 14.0;
    (x, y, w, h)
}

pub fn render_bottom_controls(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    glass_hud: bool,
    sidebar_docked: bool,
    avail_width: f32,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let snap = view.snapshot();
    let enh = view.enhance_state();
    let dm = view.danmaku_state();
    let mode = view.view_state().effective_mode();
    let is_mini = mode == EffectiveMode::MiniOnTop;
    let style = view.control_bar_style();
    let is_capsule = style == ControlBarStyle::Capsule;

    let use_glass_colors = glass_hud || is_capsule;
    let text_primary = if use_glass_colors {
        rgba(GlassTokens::TEXT_PRIMARY)
    } else {
        rgba(theme.text_primary)
    };
    let text_secondary = if use_glass_colors {
        rgba(GlassTokens::TEXT_SECONDARY)
    } else {
        rgba(theme.text_secondary)
    };
    let accent = if use_glass_colors {
        rgba(GlassTokens::ACCENT)
    } else {
        rgba(theme.accent_primary)
    };
    let hover_bg = if use_glass_colors {
        rgba(GlassTokens::HOVER_BG)
    } else {
        rgba(theme.bg_control_hover)
    };
    let active_bg = if use_glass_colors {
        rgba(GlassTokens::ACTIVE_BG)
    } else {
        rgba(theme.accent_selected)
    };
    let track_bg = if use_glass_colors {
        rgba(GlassTokens::TRACK_BG)
    } else {
        rgba(theme.bg_track)
    };
    let bar_bg = if (glass_hud || is_capsule) && view.blur_enabled() {
        rgba(0x0000_0000)
    } else if is_capsule || glass_hud {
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
    let border = if use_glass_colors {
        rgba(GlassTokens::BORDER_U32)
    } else {
        rgba(theme.border_subtle)
    };

    let (cap_left, cap_w, cap_bottom, bar_h) = bottom_bar_rect_logical(style, avail_width);
    let pad_x = if is_capsule { 18.0 } else { 16.0 };
    let track_w = (cap_w - pad_x * 2.0).max(40.0);
    let displayed_pos = view.displayed_position_secs();
    let progress = if snap.duration_secs > 0.0 {
        (displayed_pos / snap.duration_secs).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let fill_w = (track_w * progress).clamp(0.0, track_w);
    let bar_left_x = cap_left + pad_x;
    let duration_secs = snap.duration_secs;
    let time_label = format_time_readout(
        displayed_pos,
        snap.duration_secs,
        view.show_remaining_time(),
    );
    let track_h = if view.reduced_motion() {
        4.0
    } else if view.timeline_hovered() || view.is_seeking() {
        6.0
    } else {
        3.0
    };
    let thumb_sz = if view.reduced_motion() {
        8.0
    } else if view.timeline_hovered() || view.is_seeking() {
        12.0
    } else {
        8.0
    };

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
    let skip_color = if use_glass_colors {
        rgba(0xF1BC_7788)
    } else {
        rgba(theme.skip_marker)
    };
    let has_multi_ep = view.episodes().len() > 1;
    let speed_label = if (snap.speed - snap.speed.round()).abs() < 0.01 {
        format!("{:.1}×", snap.speed)
    } else {
        format!("{:.2}×", snap.speed)
    };

    div()
        .id("bottom-control-bar")
        .absolute()
        .bottom(px(cap_bottom))
        .left(px(cap_left))
        .w(px(cap_w))
        .h(px(bar_h))
        .when(is_capsule, |d| d.rounded(px(RadiusTokens::CAPSULE)))
        .when(is_capsule && !view.blur_enabled(), |d| {
            d.border_1().border_color(border)
        })
        .when(!is_capsule && !glass_hud, |d| {
            d.border_t_1().border_color(border)
        })
        .bg(bar_bg)
        .text_color(text_primary)
        .px(px(pad_x))
        .pt(px(if is_capsule { 6.0 } else { 4.0 }))
        .pb(px(if is_capsule { 7.0 } else { 4.0 }))
        .flex()
        .flex_col()
        .justify_between()
        // Seek timeline with thumb dot & intro/outro highlight markers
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
                        .bg(track_bg)
                        .relative()
                        .when_some(intro_w, |bar, iw| {
                            bar.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(iw))
                                    .rounded(px(3.0))
                                    .bg(skip_color),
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
                                    .rounded(px(3.0))
                                    .bg(skip_color),
                            )
                        })
                        .child(div().h_full().w(px(fill_w)).rounded(px(3.0)).bg(accent))
                        .child(
                            div()
                                .absolute()
                                .left(px((fill_w - thumb_sz * 0.5)
                                    .clamp(0.0, (track_w - thumb_sz).max(0.0))))
                                .top(px((track_h - thumb_sz) * 0.5))
                                .w(px(thumb_sz))
                                .h(px(thumb_sz))
                                .rounded(px(thumb_sz * 0.5))
                                .bg(if use_glass_colors {
                                    rgba(0xF5F7_FAFF)
                                } else {
                                    accent
                                }),
                        ),
                ),
        )
        // Control row (identical structure in Classic & Capsule across windowed & fullscreen)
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
                            icon_button(
                                "btn-play-pause",
                                if snap.paused {
                                    IconKind::Play
                                } else {
                                    IconKind::Pause
                                },
                                16.0,
                                false,
                                accent,
                                text_primary,
                                hover_bg,
                                active_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::TogglePause, cx);
                            })),
                        )
                        .when(has_multi_ep && !is_mini, |row| {
                            row.child(
                                icon_button(
                                    "btn-next-ep",
                                    IconKind::NextEp,
                                    16.0,
                                    false,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.dispatch_command(PlayerCommand::NextEpisode, cx);
                                    },
                                )),
                            )
                        })
                        .child(
                            div()
                                .id("btn-time-readout")
                                .h(px(LayoutTokens::CONTROL_H))
                                .px(px(7.0))
                                .rounded(px(RadiusTokens::MD))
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
                                icon_button(
                                    "btn-danmaku-toggle",
                                    IconKind::Danmaku,
                                    16.0,
                                    dm.settings.enabled,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_danmaku_enabled(cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "btn-enhance-quick",
                                    IconKind::Enhance,
                                    16.0,
                                    view.view_state().active_tab == SidebarTab::Enhance
                                        && (sidebar_docked || view.view_state().drawer_open),
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.open_sidebar_tab(SidebarTab::Enhance, cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "btn-subtitles",
                                    IconKind::Subtitle,
                                    16.0,
                                    view.active_popover() == ActivePopover::Subtitle,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Subtitle, cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "btn-audio",
                                    IconKind::Audio,
                                    16.0,
                                    view.active_popover() == ActivePopover::Audio,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Audio, cx);
                                    },
                                )),
                            )
                            .child(
                                text_pill(
                                    "btn-speed",
                                    speed_label,
                                    view.active_popover() == ActivePopover::Speed,
                                    accent,
                                    text_secondary,
                                    active_bg,
                                    hover_bg,
                                )
                                .h(px(LayoutTokens::CONTROL_H))
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Speed, cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "btn-volume",
                                    if snap.muted {
                                        IconKind::Muted
                                    } else {
                                        IconKind::Volume
                                    },
                                    16.0,
                                    view.active_popover() == ActivePopover::Volume,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_popover(ActivePopover::Volume, cx);
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "btn-sidebar-toggle",
                                    IconKind::Sidebar,
                                    16.0,
                                    !view.view_state().sidebar_collapsed && !glass_hud,
                                    accent,
                                    text_secondary,
                                    hover_bg,
                                    active_bg,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.toggle_sidebar(cx);
                                    },
                                )),
                            )
                        })
                        .child(
                            icon_button(
                                "btn-mini",
                                IconKind::Pin,
                                15.0,
                                is_mini,
                                accent,
                                text_secondary,
                                hover_bg,
                                active_bg,
                            )
                            .on_click(cx.listener(
                                |v, _, window, cx| {
                                    v.toggle_mini_ontop(window, cx);
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                "btn-fullscreen",
                                if view.view_state().fullscreen {
                                    IconKind::ExitFullscreen
                                } else {
                                    IconKind::Fullscreen
                                },
                                16.0,
                                view.view_state().fullscreen,
                                accent,
                                text_secondary,
                                hover_bg,
                                active_bg,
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

pub fn render_skip_capsule(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    avail_width: f32,
    vp_h: f32,
) -> Option<impl IntoElement> {
    let (left, top, w, h, in_intro) = skip_capsule_rect_logical(view, avail_width, vp_h)?;
    let enh = view.enhance_state();
    let blur = view.blur_enabled();
    let label = if in_intro {
        format!(
            "跳过片头 ({})",
            format_time_secs(enh.intro_end_secs.unwrap_or(0.0))
        )
    } else {
        "跳过片尾".to_string()
    };
    let bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    };

    Some(
        div()
            .id("skip-interval-capsule")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded(px(15.0))
            .bg(bg)
            .when(!blur, |d| {
                d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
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
    avail_width: f32,
    vp_h: f32,
) -> Option<impl IntoElement> {
    let pop = view.active_popover();
    let (left, top, panel_w, panel_h) = popover_rect_logical(view, avail_width, vp_h)?;
    let snap = view.snapshot();
    let tracks = view.track_state();
    let blur = view.blur_enabled();
    let fg = rgba(GlassTokens::TEXT_PRIMARY);
    let sub = rgba(GlassTokens::TEXT_SECONDARY);
    let accent = rgba(GlassTokens::ACCENT);
    let bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    };

    let mut panel = div()
        .id("control-popover")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(panel_w))
        .h(px(panel_h))
        .rounded(px(RadiusTokens::LG))
        .bg(bg)
        .when(!blur, |d| {
            d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
        })
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .text_xs()
        .text_color(fg);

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
                        .text_color(if active { accent } else { fg })
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
                            v.close_popover(cx);
                        }))
                        .child(format!("{spd:.2}×"))
                        .when(active, |d| d.child(svg_icon(IconKind::Check, 13.0, accent))),
                );
            }
        }
        ActivePopover::Volume => {
            let slider_w = (panel_w - 24.0).max(80.0);
            let origin_x = left + 12.0;
            panel = panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("vol-mute-toggle")
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::ToggleMute, cx);
                                }))
                                .child(svg_icon(
                                    if snap.muted {
                                        IconKind::Muted
                                    } else {
                                        IconKind::Volume
                                    },
                                    14.0,
                                    if snap.muted { sub } else { accent },
                                ))
                                .child(if snap.muted { "已静音" } else { "音量" }),
                        )
                        .child(
                            div()
                                .text_color(accent)
                                .child(format!("{:.0}%", snap.volume_pct)),
                        ),
                )
                .child(div().px_1().child(anchored_slider(
                    "vol-drag-slider",
                    snap.volume_pct as f32,
                    0.0,
                    150.0,
                    origin_x,
                    slider_w,
                    rgba(GlassTokens::TRACK_BG),
                    accent,
                    |v, val, cx| {
                        v.dispatch_command(PlayerCommand::SetVolume(f64::from(val)), cx);
                    },
                    cx,
                )))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(sub)
                        .px_1()
                        .child("0%")
                        .child("100%")
                        .child("150%"),
                );
        }
        ActivePopover::Subtitle => {
            let mut list = div()
                .id("subtitle-popover-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_color(sub).child("主字幕 (sid)"))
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
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetPrimarySub(None), cx);
                        }))
                        .child("关闭主字幕")
                        .when(tracks.active_primary_sub.is_none(), |d| {
                            d.child(svg_icon(IconKind::Check, 13.0, accent))
                        }),
                );
            for t in &tracks.sub_tracks {
                let tid = t.id;
                let active = tracks.active_primary_sub == Some(tid);
                list = list.child(
                    div()
                        .id(("sub-pri", tid as usize))
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_color(if active { accent } else { fg })
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetPrimarySub(Some(tid)), cx);
                        }))
                        .child(div().min_w_0().overflow_hidden().child(t.label.clone()))
                        .when(active, |d| d.child(svg_icon(IconKind::Check, 13.0, accent))),
                );
            }
            list = list
                .child(
                    div()
                        .mt_1()
                        .pt_1()
                        .border_t_1()
                        .border_color(rgba(GlassTokens::DIVIDER))
                        .text_color(sub)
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
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetSecondarySub(None), cx);
                        }))
                        .child("关闭副字幕")
                        .when(tracks.active_secondary_sub.is_none(), |d| {
                            d.child(svg_icon(IconKind::Check, 13.0, accent))
                        }),
                );
            for t in &tracks.sub_tracks {
                let tid = t.id;
                let active = tracks.active_secondary_sub == Some(tid);
                list = list.child(
                    div()
                        .id(("sub-sec", tid as usize))
                        .h(px(24.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_color(if active { accent } else { fg })
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetSecondarySub(Some(tid)), cx);
                        }))
                        .child(div().min_w_0().overflow_hidden().child(t.label.clone()))
                        .when(active, |d| d.child(svg_icon(IconKind::Check, 13.0, accent))),
                );
            }
            panel = panel
                .child(list)
                .child(
                    div()
                        .pt_1()
                        .border_t_1()
                        .border_color(rgba(GlassTokens::DIVIDER))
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
                                .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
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
                                .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::AdjustSubDelay(0.1), cx);
                                }))
                                .child("+0.1s"),
                        ),
                )
                .child(
                    div()
                        .id("sub-add-ext")
                        .h(px(26.0))
                        .px_2()
                        .rounded(px(6.0))
                        .bg(rgba(GlassTokens::ACTIVE_BG))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::AddSubtitleDialog, cx);
                            v.close_popover(cx);
                        }))
                        .child("加载外挂字幕..."),
                );
        }
        ActivePopover::Audio => {
            panel = panel.child(div().text_color(sub).child("音轨选择 (aid)"));
            if tracks.audio_tracks.is_empty() {
                panel = panel.child(div().text_color(sub).child("无可用音轨"));
            } else {
                for t in &tracks.audio_tracks {
                    let tid = t.id;
                    let active = tracks.active_audio == Some(tid);
                    panel = panel.child(
                        div()
                            .id(("aud-opt", tid as usize))
                            .h(px(26.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .text_color(if active { accent } else { fg })
                            .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::SetAudioTrack(Some(tid)), cx);
                                v.close_popover(cx);
                            }))
                            .child(div().min_w_0().overflow_hidden().child(t.label.clone()))
                            .when(active, |d| d.child(svg_icon(IconKind::Check, 13.0, accent))),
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
    avail_width: f32,
    vp_h: f32,
) -> Option<impl IntoElement> {
    let (left, top, card_w, card_h) = hover_thumb_rect_logical(view, avail_width, vp_h)?;
    let (_, secs, thumb) = view.hover_seek_preview()?;
    let blur = view.blur_enabled();
    let bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    };
    Some(
        div()
            .id("seek-hover-preview")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(card_w))
            .h(px(card_h))
            .rounded(px(8.0))
            .bg(bg)
            .when(!blur, |d| {
                d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
            })
            .p(px(5.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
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

pub fn render_osd_toast(view: &PlayerShellView, text: &str, avail_width: f32) -> impl IntoElement {
    let (x, y, w, h) = osd_toast_rect_logical(text, avail_width);
    let blur = view.blur_enabled();
    let bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    };
    div()
        .id("osd-toast")
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(15.0))
        .bg(bg)
        .when(!blur, |d| {
            d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
        })
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(rgba(GlassTokens::TEXT_PRIMARY))
        .child(text.to_string())
}
