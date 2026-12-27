//! Pure GPUI single-page player shell bridging orthogonal [`ViewState`],
//! keyboard controls, dynamic video resize notifications, and `gpui_renderer_d3d11::video_layer`.

use crate::tokens::{GlassTokens, ThemeMode, ThemeTokens};
use gpui::{Context, FocusHandle, KeyDownEvent, Window, div, prelude::*, px, rgba};
use gpui_renderer_d3d11::video_layer::{
    self, AcquireFrameFn, GlassBlurRect, OnPresentedFn, VideoFrameState,
};
use loom_player_core::view_state::{EscAction, SidebarTab, ViewState};
use std::sync::Arc;

pub const TOP_BAR_HEIGHT_PX: f32 = 40.0;
pub const SIDEBAR_WIDTH_PX: f32 = 300.0;
pub const BOTTOM_BAR_HEIGHT_PX: f32 = 56.0;

pub type OnVideoResizeFn = Arc<dyn Fn(u32, u32) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerCommand {
    TogglePause,
    SeekRelative(f64),
    ToggleMute,
}

pub type OnCommandFn = Arc<dyn Fn(PlayerCommand) + Send + Sync>;

pub struct PlayerShellConfig {
    pub hwnd_raw: isize,
    pub media_title: String,
    pub adapter_name: String,
    pub initial_view_state: ViewState,
    pub theme_mode: ThemeMode,
    pub blur_enabled: bool,
    pub acquire_frame: AcquireFrameFn,
    pub on_presented: Option<OnPresentedFn>,
    pub on_video_resize: Option<OnVideoResizeFn>,
    pub on_command: Option<OnCommandFn>,
}

pub struct PlayerShellView {
    focus_handle: FocusHandle,
    hwnd_raw: isize,
    media_title: String,
    adapter_name: String,
    view_state: ViewState,
    theme_mode: ThemeMode,
    blur_enabled: bool,
    hud_visible: bool,
    acquire_frame: AcquireFrameFn,
    on_presented: Option<OnPresentedFn>,
    on_video_resize: Option<OnVideoResizeFn>,
    on_command: Option<OnCommandFn>,
    last_video_px: [u32; 2],
    last_viewport_w: f32,
    draws: u64,
}

impl PlayerShellView {
    pub fn new(config: PlayerShellConfig, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            hwnd_raw: config.hwnd_raw,
            media_title: config.media_title,
            adapter_name: config.adapter_name,
            view_state: config.initial_view_state,
            theme_mode: config.theme_mode,
            blur_enabled: config.blur_enabled,
            hud_visible: true,
            acquire_frame: config.acquire_frame,
            on_presented: config.on_presented,
            on_video_resize: config.on_video_resize,
            on_command: config.on_command,
            last_video_px: [0, 0],
            last_viewport_w: 1280.0,
            draws: 0,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub fn view_state(&self) -> ViewState {
        self.view_state
    }

    pub fn view_state_mut(&mut self) -> &mut ViewState {
        &mut self.view_state
    }

    pub fn draws(&self) -> u64 {
        self.draws
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let alt = event.keystroke.modifiers.alt;

        if alt {
            let tab = match key {
                "1" => Some(SidebarTab::Playlist),
                "2" => Some(SidebarTab::Danmaku),
                "3" => Some(SidebarTab::Enhance),
                _ => None,
            };
            if let Some(tab) = tab {
                self.view_state.activate_tab(tab, self.last_viewport_w);
                cx.notify();
                return;
            }
        }

        match key {
            "space" | "k" => {
                if let Some(cb) = &self.on_command {
                    cb(PlayerCommand::TogglePause);
                }
            }
            "left" => {
                if let Some(cb) = &self.on_command {
                    cb(PlayerCommand::SeekRelative(-5.0));
                }
            }
            "right" => {
                if let Some(cb) = &self.on_command {
                    cb(PlayerCommand::SeekRelative(5.0));
                }
            }
            "m" => {
                if let Some(cb) = &self.on_command {
                    cb(PlayerCommand::ToggleMute);
                }
            }
            "w" => {
                self.view_state.toggle_wide();
                cx.notify();
            }
            "t" => {
                let was_fs = self.view_state.fullscreen;
                self.view_state.toggle_window_fill();
                if was_fs && !self.view_state.fullscreen {
                    window.toggle_fullscreen();
                }
                cx.notify();
            }
            "f" => {
                self.view_state.toggle_fullscreen();
                window.toggle_fullscreen();
                cx.notify();
            }
            "p" => {
                let was_fs = self.view_state.fullscreen;
                self.view_state.toggle_mini_ontop();
                if was_fs && !self.view_state.fullscreen {
                    window.toggle_fullscreen();
                }
                cx.notify();
            }
            "escape" => {
                if self.view_state.consume_escape(false, false) == EscAction::ExitFullscreen {
                    window.toggle_fullscreen();
                }
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Drop for PlayerShellView {
    fn drop(&mut self) {
        video_layer::set_video_frame(self.hwnd_raw, None);
        video_layer::remove_window_device(self.hwnd_raw);
    }
}

impl Render for PlayerShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draws += 1;
        let vp = window.viewport_size();
        let scale = window.scale_factor();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);
        self.last_viewport_w = vp_w;
        let vw_px = (vp_w * scale).max(2.0);
        let vh_px = (vp_h * scale).max(2.0);

        let glass_hud = self.view_state.uses_video_glass_hud();
        let sidebar_docked = self.view_state.is_sidebar_docked(vp_w);
        let drawer_visible = !sidebar_docked && self.view_state.drawer_open;

        let (vx, vy, vw, vh) = if glass_hud {
            (0.0, 0.0, vw_px, vh_px)
        } else {
            let top = TOP_BAR_HEIGHT_PX * scale;
            let side = if sidebar_docked {
                SIDEBAR_WIDTH_PX * scale
            } else {
                0.0
            };
            let bottom = BOTTOM_BAR_HEIGHT_PX * scale;
            (
                0.0,
                top,
                (vw_px - side).max(2.0),
                (vh_px - top - bottom).max(2.0),
            )
        };

        let target_px = [vw.round().max(2.0) as u32, vh.round().max(2.0) as u32];
        if target_px != self.last_video_px {
            self.last_video_px = target_px;
            if let Some(cb) = &self.on_video_resize {
                cb(target_px[0], target_px[1]);
            }
        }

        let mut blur_rects = Vec::new();
        if self.blur_enabled && self.hud_visible {
            if glass_hud {
                blur_rects.push(GlassBlurRect {
                    rect: [0.0, 0.0, vw_px, TOP_BAR_HEIGHT_PX * scale],
                    radius: 0.0,
                    tint: GlassTokens::TINT_BAR,
                    border: GlassTokens::BORDER,
                });
                blur_rects.push(GlassBlurRect {
                    rect: [
                        24.0 * scale,
                        vh_px - (16.0 + BOTTOM_BAR_HEIGHT_PX) * scale,
                        (vw_px - 48.0 * scale).max(2.0),
                        BOTTOM_BAR_HEIGHT_PX * scale,
                    ],
                    radius: 12.0 * scale,
                    tint: GlassTokens::TINT_BAR,
                    border: GlassTokens::BORDER,
                });
            }
            if drawer_visible {
                blur_rects.push(GlassBlurRect {
                    rect: [
                        (vw_px - SIDEBAR_WIDTH_PX * scale).max(0.0),
                        TOP_BAR_HEIGHT_PX * scale,
                        SIDEBAR_WIDTH_PX * scale,
                        (vh_px - TOP_BAR_HEIGHT_PX * scale).max(2.0),
                    ],
                    radius: 0.0,
                    tint: GlassTokens::TINT_PANEL,
                    border: GlassTokens::BORDER,
                });
            }
        }

        video_layer::set_video_frame(
            self.hwnd_raw,
            Some(VideoFrameState {
                acquire_frame: self.acquire_frame.clone(),
                on_presented: self.on_presented.clone(),
                video_rect: [vx, vy, vw, vh],
                video_radius: 0.0,
                blur_rects,
            }),
        );

        let theme = ThemeTokens::for_mode(self.theme_mode);
        let hud_text_primary = if glass_hud {
            rgba(GlassTokens::TEXT_PRIMARY)
        } else {
            rgba(theme.text_primary)
        };
        let hud_text_secondary = if glass_hud {
            rgba(GlassTokens::TEXT_SECONDARY)
        } else {
            rgba(theme.text_secondary)
        };
        let hud_accent = if glass_hud {
            rgba(GlassTokens::ACCENT)
        } else {
            rgba(theme.accent_primary)
        };
        let bar_bg = if glass_hud && self.blur_enabled {
            rgba(0x0000_0000)
        } else if glass_hud {
            rgba(0x1012_18CC)
        } else {
            rgba(theme.bg_window)
        };
        let border = rgba(theme.border_subtle);
        let active_tab_label = match self.view_state.active_tab {
            SidebarTab::Playlist => "选集（同目录自动聚合）",
            SidebarTab::Danmaku => "弹幕（osd-overlay 无冲突层）",
            SidebarTab::Enhance => "增强（着色器 / 插帧 / HDR）",
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .size_full()
            .relative()
            .text_color(hud_text_primary)
            .when(self.hud_visible, |root| {
                root.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(TOP_BAR_HEIGHT_PX))
                        .bg(bar_bg)
                        .when(!glass_hud, |d| d.border_b_1().border_color(border))
                        .px_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_sm().child(self.media_title.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(hud_text_secondary)
                                        .child(self.adapter_name.clone()),
                                ),
                        )
                        .child(div().text_xs().text_color(hud_accent).child(
                            if glass_hud && self.blur_enabled {
                                "E3-V2 · 毛玻璃开"
                            } else {
                                "E3-V2 · 实色表层"
                            },
                        )),
                )
            })
            .when(sidebar_docked || drawer_visible, |root| {
                let panel_bg = if drawer_visible && self.blur_enabled {
                    rgba(0x0000_0000)
                } else if drawer_visible {
                    rgba(0x1012_18CC)
                } else {
                    rgba(theme.bg_surface)
                };
                let panel_text = if drawer_visible {
                    rgba(GlassTokens::TEXT_SECONDARY)
                } else {
                    rgba(theme.text_secondary)
                };
                let panel_accent = if drawer_visible {
                    rgba(GlassTokens::ACCENT)
                } else {
                    rgba(theme.accent_primary)
                };
                root.child(
                    div()
                        .absolute()
                        .top(px(TOP_BAR_HEIGHT_PX))
                        .right_0()
                        .bottom_0()
                        .w(px(SIDEBAR_WIDTH_PX))
                        .bg(panel_bg)
                        .when(!drawer_visible, |d| d.border_l_1().border_color(border))
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(panel_accent)
                                .child("选集  |  弹幕  |  增强"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(panel_text)
                                .child(active_tab_label),
                        ),
                )
            })
            .when(self.hud_visible, |root| {
                root.child(
                    div()
                        .absolute()
                        .bottom(if glass_hud { px(16.0) } else { px(0.0) })
                        .left(if glass_hud { px(24.0) } else { px(0.0) })
                        .right(if glass_hud {
                            px(24.0)
                        } else if sidebar_docked {
                            px(SIDEBAR_WIDTH_PX)
                        } else {
                            px(0.0)
                        })
                        .h(px(BOTTOM_BAR_HEIGHT_PX))
                        .when(glass_hud && !self.blur_enabled, |d| {
                            d.rounded(px(12.0)).border_1().border_color(border)
                        })
                        .when(!glass_hud, |d| d.border_t_1().border_color(border))
                        .bg(bar_bg)
                        .px_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().child("▶ 播放  |  弹幕开"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(hud_text_secondary)
                                .child("增强  字幕  音轨  倍速  音量  全屏"),
                        ),
                )
            })
    }
}
