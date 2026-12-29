//! Lightweight centered Settings modal (gear button / right-click `工具 ▸ 设置...`).
//! Houses Material (`Acrylic` / `Glass` / `Mica`), ELYTerminal-style adjustable
//! background opacity (`0.40–0.98`), unified Control Bar style (`Classic` / `Capsule`),
//! Screenshot toggle (default OFF), Left-click pause, Double-click fullscreen,
//! Reduced motion, and GPU preference.

use crate::icons::{IconKind, svg_icon};
use crate::shell::{PlayerCommand, PlayerShellView};
use crate::tokens::{GlassTokens, RadiusTokens, ThemeMode};
use crate::widgets::{anchored_slider, text_pill, toggle_row};
use gpui::{Context, IntoElement, div, prelude::*, px, rgba};
use loom_player_core::presets::GpuPreference;
use loom_player_core::settings::{
    ControlBarStyle, LOW_CONTRAST_OPACITY_THRESHOLD, MAX_BACKGROUND_OPACITY,
    MIN_BACKGROUND_OPACITY, MaterialStyle,
};

pub const SETTINGS_MODAL_W_PX: f32 = 440.0;
pub const SETTINGS_MODAL_H_PX: f32 = 528.0;

pub fn settings_modal_rect_logical(vp_w: f32, vp_h: f32) -> (f32, f32, f32, f32) {
    let w = SETTINGS_MODAL_W_PX.min((vp_w - 32.0).max(280.0));
    let h = SETTINGS_MODAL_H_PX.min((vp_h - 48.0).max(260.0));
    let x = ((vp_w - w) * 0.5).max(8.0);
    let y = ((vp_h - h) * 0.5).max(8.0);
    (x, y, w, h)
}

pub fn render_settings_modal(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    vp_w: f32,
    vp_h: f32,
) -> impl IntoElement {
    let (mx, my, mw, mh) = settings_modal_rect_logical(vp_w, vp_h);
    let fg = rgba(GlassTokens::TEXT_PRIMARY);
    let sub = rgba(GlassTokens::TEXT_SECONDARY);
    let accent = rgba(GlassTokens::ACCENT);
    let sel_bg = rgba(GlassTokens::ACTIVE_BG);
    let hover_bg = rgba(GlassTokens::HOVER_BG);
    let track_bg = rgba(GlassTokens::TRACK_BG);
    let warn_fg = rgba(0xF1BC_77FF);
    let blur = view.blur_enabled();
    let opacity = view.background_opacity();
    let slider_w = (mw - 120.0).max(120.0);
    let slider_origin_x = mx + 18.0;

    let fallback_bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) = GlassTokens::material_spec(view.material_style(), opacity);
        rgba(GlassTokens::rgba_u32(panel))
    };

    let mat_row = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            text_pill(
                "set-mat-acrylic",
                "亚克力",
                view.material_style() == MaterialStyle::Acrylic,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetMaterialStyle(MaterialStyle::Acrylic), cx);
            })),
        )
        .child(
            text_pill(
                "set-mat-glass",
                "毛玻璃",
                view.material_style() == MaterialStyle::Glass,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetMaterialStyle(MaterialStyle::Glass), cx);
            })),
        )
        .child(
            text_pill(
                "set-mat-mica",
                "云母",
                view.material_style() == MaterialStyle::Mica,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetMaterialStyle(MaterialStyle::Mica), cx);
            })),
        );

    let bar_row = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            text_pill(
                "set-bar-classic",
                "经典（默认）",
                view.control_bar_style() == ControlBarStyle::Classic,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(
                    PlayerCommand::SetControlBarStyle(ControlBarStyle::Classic),
                    cx,
                );
            })),
        )
        .child(
            text_pill(
                "set-bar-capsule",
                "胶囊",
                view.control_bar_style() == ControlBarStyle::Capsule,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(
                    PlayerCommand::SetControlBarStyle(ControlBarStyle::Capsule),
                    cx,
                );
            })),
        );

    let theme_row = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            text_pill(
                "set-theme-dark",
                "暗色",
                view.theme_mode() == ThemeMode::Dark,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetTheme(ThemeMode::Dark), cx);
            })),
        )
        .child(
            text_pill(
                "set-theme-light",
                "亮色",
                view.theme_mode() == ThemeMode::Light,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetTheme(ThemeMode::Light), cx);
            })),
        );

    let gpu_row = div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            text_pill(
                "set-gpu-auto",
                "自动",
                view.enhance_state().gpu_preference == GpuPreference::Auto,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetGpuPreference(GpuPreference::Auto), cx);
            })),
        )
        .child(
            text_pill(
                "set-gpu-dgpu",
                "独显",
                view.enhance_state().gpu_preference == GpuPreference::Discrete,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetGpuPreference(GpuPreference::Discrete), cx);
            })),
        )
        .child(
            text_pill(
                "set-gpu-igpu",
                "核显",
                view.enhance_state().gpu_preference == GpuPreference::Integrated,
                accent,
                sub,
                sel_bg,
                hover_bg,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.dispatch_command(
                    PlayerCommand::SetGpuPreference(GpuPreference::Integrated),
                    cx,
                );
            })),
        );

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000_0055))
        .on_click(cx.listener(|v, _, _, cx| {
            v.close_settings_modal(cx);
        }))
        .child(
            div()
                .id("settings-modal-card")
                .absolute()
                .left(px(mx))
                .top(px(my))
                .w(px(mw))
                .h(px(mh))
                .rounded(px(RadiusTokens::MENU))
                .bg(fallback_bg)
                .when(!blur, |d| {
                    d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
                })
                .on_click(|_, _, _| {})
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .text_color(fg)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pb(px(8.0))
                        .border_b_1()
                        .border_color(rgba(GlassTokens::DIVIDER))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_sm()
                                .child(svg_icon(IconKind::Settings, 16.0, accent))
                                .child("设置"),
                        )
                        .child(
                            div()
                                .id("settings-close-btn")
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(RadiusTokens::MD))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.close_settings_modal(cx);
                                }))
                                .child(svg_icon(IconKind::Close, 14.0, sub)),
                        ),
                )
                .child(
                    div()
                        .id("settings-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(sub).child("窗口与 HUD 材质"))
                                .child(mat_row),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div()
                                                .text_color(sub)
                                                .child("背景透明度（同步外框与 HUD）"),
                                        )
                                        .child(
                                            div()
                                                .text_color(accent)
                                                .child(format!("{:.0}%", opacity * 100.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(anchored_slider(
                                            "set-opacity-slider",
                                            opacity,
                                            MIN_BACKGROUND_OPACITY,
                                            MAX_BACKGROUND_OPACITY,
                                            slider_origin_x,
                                            slider_w,
                                            track_bg,
                                            accent,
                                            |v, val, cx| {
                                                v.dispatch_command(
                                                    PlayerCommand::SetBackgroundOpacity(val),
                                                    cx,
                                                );
                                            },
                                            cx,
                                        ))
                                        .child(
                                            text_pill(
                                                "set-opacity-reset",
                                                "默认",
                                                false,
                                                accent,
                                                sub,
                                                sel_bg,
                                                hover_bg,
                                            )
                                            .on_click(
                                                cx.listener(|v, _, _, cx| {
                                                    let def = v.material_style().default_opacity();
                                                    v.dispatch_command(
                                                        PlayerCommand::SetBackgroundOpacity(def),
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        ),
                                )
                                .when(opacity < LOW_CONTRAST_OPACITY_THRESHOLD, |col| {
                                    col.child(
                                        div()
                                            .text_xs()
                                            .text_color(warn_fg)
                                            .child("低透明度可能影响亮画面可读性（推荐 >= 76%）"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(sub).child("统一底栏样式"))
                                .child(bar_row),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(sub).child("界面主题"))
                                .child(theme_row),
                        )
                        .child(div().h(px(1.0)).bg(rgba(GlassTokens::DIVIDER)))
                        .child(toggle_row(
                            "set-left-click-pause",
                            "单击视频播放 / 暂停（220ms 防抖）",
                            view.left_click_pause(),
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(
                                    PlayerCommand::SetLeftClickPause(!v.left_click_pause()),
                                    cx,
                                );
                            },
                            cx,
                        ))
                        .child(toggle_row(
                            "set-dblclick-fs",
                            "双击视频切换真全屏",
                            view.double_click_fullscreen(),
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(
                                    PlayerCommand::SetDoubleClickFullscreen(
                                        !v.double_click_fullscreen(),
                                    ),
                                    cx,
                                );
                            },
                            cx,
                        ))
                        .child(toggle_row(
                            "set-reduced-motion",
                            "减少动态效果",
                            view.reduced_motion(),
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(
                                    PlayerCommand::SetReducedMotion(!v.reduced_motion()),
                                    cx,
                                );
                            },
                            cx,
                        ))
                        .child(toggle_row(
                            "set-auto-next",
                            "自动连播下一集",
                            view.auto_next(),
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleAutoNext, cx);
                            },
                            cx,
                        ))
                        .child(toggle_row(
                            "set-auto-skip",
                            "自动跳过已标记片头 / 片尾",
                            view.enhance_state().auto_skip,
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleAutoSkip, cx);
                            },
                            cx,
                        ))
                        .child(toggle_row(
                            "set-remember-video",
                            "记住单视频音轨 / 字幕 / 跳过区间",
                            view.enhance_state().remember_per_video_prefs,
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleRememberPerVideo, cx);
                            },
                            cx,
                        ))
                        .child(div().h(px(1.0)).bg(rgba(GlassTokens::DIVIDER)))
                        .child(toggle_row(
                            "set-screenshot-enabled",
                            "启用截图功能（默认关闭，S 键与工具子菜单）",
                            view.screenshot_enabled(),
                            fg,
                            accent,
                            track_bg,
                            hover_bg,
                            |v, _, cx| {
                                v.dispatch_command(
                                    PlayerCommand::SetScreenshotEnabled(!v.screenshot_enabled()),
                                    cx,
                                );
                            },
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(sub).child("GPU 选卡偏好（重启生效）"))
                                .child(gpu_row),
                        )
                        .when(view.enhance_state().gpu_restart_hint, |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(accent)
                                    .child("已保存 GPU 偏好，下次启动生效"),
                            )
                        }),
                ),
        )
}
