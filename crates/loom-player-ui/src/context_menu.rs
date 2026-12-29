//! Interactive mpv-inspired hierarchical right-click context menu.
//! Screenshot is intentionally NOT placed on the root menu; it appears under `工具`
//! only when `settings.screenshot_enabled` is `true`.

use crate::icons::{IconKind, svg_icon};
use crate::shell::{PlayerCommand, PlayerShellView};
use crate::tokens::{GlassTokens, RadiusTokens, ThemeMode};
use gpui::{Context, IntoElement, div, prelude::*, px, rgba};
use loom_player_core::presets::{HdrToneMappingPreset, InterpolationPreset, UpscalerPreset};
use loom_player_core::settings::{ControlBarStyle, MaterialStyle};
use loom_player_core::view_state::SidebarTab;

pub const CONTEXT_MENU_WIDTH_PX: f32 = 224.0;
pub const CONTEXT_SUBMENU_WIDTH_PX: f32 = 216.0;
const ROW_H_PX: f32 = 29.0;
const ROW_GAP_PX: f32 = 2.0;
const PAD_PX: f32 = 6.0;
const DIVIDER_BLOCK_PX: f32 = 9.0;
const QUIT_ROW_H_PX: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextSubmenu {
    Open,
    Playback,
    Navigate,
    Playlist,
    Enhance,
    Audio,
    Subtitle,
    Danmaku,
    View,
    Appearance,
    Tools,
}

impl ContextSubmenu {
    pub const ALL: &[Self] = &[
        Self::Open,
        Self::Playback,
        Self::Navigate,
        Self::Playlist,
        Self::Enhance,
        Self::Audio,
        Self::Subtitle,
        Self::Danmaku,
        Self::View,
        Self::Appearance,
        Self::Tools,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "打开",
            Self::Playback => "回放",
            Self::Navigate => "导航",
            Self::Playlist => "选集",
            Self::Enhance => "视频增强",
            Self::Audio => "音频",
            Self::Subtitle => "字幕",
            Self::Danmaku => "弹幕",
            Self::View => "查看与窗口",
            Self::Appearance => "外观",
            Self::Tools => "工具",
        }
    }
}

pub fn root_menu_height_px() -> f32 {
    let n = ContextSubmenu::ALL.len() as f32;
    PAD_PX * 2.0 + n * ROW_H_PX + n * ROW_GAP_PX + DIVIDER_BLOCK_PX + QUIT_ROW_H_PX
}

pub fn clamp_menu_origin(x: f32, y: f32, vp_w: f32, vp_h: f32) -> (f32, f32) {
    let h = root_menu_height_px();
    let cx = x.clamp(8.0, (vp_w - CONTEXT_MENU_WIDTH_PX - 8.0).max(8.0));
    let cy = y.clamp(8.0, (vp_h - h - 8.0).max(8.0));
    (cx, cy)
}

#[derive(Clone)]
enum SubAction {
    Cmd(PlayerCommand),
    ToggleWideSidebar,
    ToggleFullscreen,
    ToggleMiniOnTop,
    ToggleStats,
    OpenTab(SidebarTab),
    ToggleDanmaku,
    ToggleTheme,
    OpenSettings,
    CloseMenuOnly,
}

struct SubItem {
    label: String,
    shortcut: &'static str,
    checked: bool,
    action: SubAction,
}

fn build_submenu_items(view: &PlayerShellView, sub: ContextSubmenu) -> Vec<SubItem> {
    let snap = view.snapshot();
    let tracks = view.track_state();
    let dm = view.danmaku_state();
    let enh = view.enhance_state();
    let mut items = Vec::new();
    match sub {
        ContextSubmenu::Open => {
            items.push(SubItem {
                label: "打开视频...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::OpenVideoDialog),
            });
            items.push(SubItem {
                label: "打开文件夹...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::OpenFolderDialog),
            });
            items.push(SubItem {
                label: "加载外挂字幕...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AddSubtitleDialog),
            });
            items.push(SubItem {
                label: "加载本地弹幕...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::LoadDanmakuDialog),
            });
        }
        ContextSubmenu::Playback => {
            items.push(SubItem {
                label: if snap.paused {
                    "继续播放".into()
                } else {
                    "暂停".into()
                },
                shortcut: "Space",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::TogglePause),
            });
            items.push(SubItem {
                label: "快进 5s".into(),
                shortcut: "→",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::SeekRelative(5.0)),
            });
            items.push(SubItem {
                label: "快退 5s".into(),
                shortcut: "←",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::SeekRelative(-5.0)),
            });
            items.push(SubItem {
                label: "下一帧 / 上一帧".into(),
                shortcut: ". / ,",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::FrameStep),
            });
            for spd in [0.5_f64, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
                items.push(SubItem {
                    label: format!("倍速 {spd:.2}×"),
                    shortcut: if (spd - 1.0).abs() < 0.01 { "Z" } else { "" },
                    checked: (snap.speed - spd).abs() < 0.02,
                    action: SubAction::Cmd(PlayerCommand::SetSpeed(spd)),
                });
            }
            items.push(SubItem {
                label: "自动连播".into(),
                shortcut: "",
                checked: view.auto_next(),
                action: SubAction::Cmd(PlayerCommand::ToggleAutoNext),
            });
        }
        ContextSubmenu::Navigate => {
            items.push(SubItem {
                label: "上一集".into(),
                shortcut: "[",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::PrevEpisode),
            });
            items.push(SubItem {
                label: "下一集".into(),
                shortcut: "]",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::NextEpisode),
            });
            items.push(SubItem {
                label: "跳过片头".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::SkipIntroNow),
            });
            items.push(SubItem {
                label: "跳过片尾".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::SkipOutroNow),
            });
            items.push(SubItem {
                label: "设当前为片头结束".into(),
                shortcut: "",
                checked: enh.intro_end_secs.is_some(),
                action: SubAction::Cmd(PlayerCommand::MarkIntroEnd),
            });
            items.push(SubItem {
                label: "设当前为片尾开始".into(),
                shortcut: "",
                checked: enh.outro_start_secs.is_some(),
                action: SubAction::Cmd(PlayerCommand::MarkOutroStart),
            });
            items.push(SubItem {
                label: "清除跳过标记".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::ClearSkipMarkers),
            });
            items.push(SubItem {
                label: "自动跳过片头/片尾".into(),
                shortcut: "",
                checked: enh.auto_skip,
                action: SubAction::Cmd(PlayerCommand::ToggleAutoSkip),
            });
        }
        ContextSubmenu::Playlist => {
            items.push(SubItem {
                label: "打开选集侧栏".into(),
                shortcut: "Alt+1",
                checked: false,
                action: SubAction::OpenTab(SidebarTab::Playlist),
            });
            items.push(SubItem {
                label: "切换目录...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::OpenFolderDialog),
            });
            for ep in view.episodes().iter().take(10) {
                let is_cur = view.current_episode_path() == Some(ep.path.as_path());
                let name = if ep.display_name.chars().count() > 22 {
                    let s: String = ep.display_name.chars().take(21).collect();
                    format!("{s}…")
                } else {
                    ep.display_name.clone()
                };
                items.push(SubItem {
                    label: name,
                    shortcut: "",
                    checked: is_cur,
                    action: SubAction::Cmd(PlayerCommand::PlayEpisode(ep.path.clone())),
                });
            }
        }
        ContextSubmenu::Enhance => {
            for (label, preset) in [
                ("超分：原生", UpscalerPreset::None),
                ("超分：动画轻度", UpscalerPreset::AnimeLight),
                ("超分：动画高清", UpscalerPreset::AnimeHigh),
                ("超分：ArtCNN", UpscalerPreset::ArtCnn),
                ("超分：CuNNy", UpscalerPreset::CuNny),
                ("超分：FSRCNNX", UpscalerPreset::Fsrcnnx),
            ] {
                items.push(SubItem {
                    label: label.into(),
                    shortcut: "",
                    checked: enh.upscaler == preset,
                    action: SubAction::Cmd(PlayerCommand::SetUpscaler(preset)),
                });
            }
            for (label, preset) in [
                ("插帧：关闭", InterpolationPreset::Off),
                ("插帧：电影", InterpolationPreset::Film),
                ("插帧：动画", InterpolationPreset::Anime),
                ("插帧：柔和线性", InterpolationPreset::SmoothLinear),
            ] {
                items.push(SubItem {
                    label: label.into(),
                    shortcut: "",
                    checked: enh.interpolation == preset,
                    action: SubAction::Cmd(PlayerCommand::SetInterpolation(preset)),
                });
            }
            items.push(SubItem {
                label: "HDR：自动 (auto)".into(),
                shortcut: "",
                checked: enh.hdr == HdrToneMappingPreset::AutoBt2390,
                action: SubAction::Cmd(PlayerCommand::SetHdrToneMapping(
                    HdrToneMappingPreset::AutoBt2390,
                )),
            });
            items.push(SubItem {
                label: "重置画面调色".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::SetColorEq(0, 0, 0, 0)),
            });
            items.push(SubItem {
                label: "打开增强侧栏".into(),
                shortcut: "Alt+3",
                checked: false,
                action: SubAction::OpenTab(SidebarTab::Enhance),
            });
        }
        ContextSubmenu::Audio => {
            items.push(SubItem {
                label: if snap.muted {
                    "取消静音".into()
                } else {
                    "静音".into()
                },
                shortcut: "M",
                checked: snap.muted,
                action: SubAction::Cmd(PlayerCommand::ToggleMute),
            });
            items.push(SubItem {
                label: "音量 +5%".into(),
                shortcut: "↑",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AdjustVolume(5.0)),
            });
            items.push(SubItem {
                label: "音量 -5%".into(),
                shortcut: "↓",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AdjustVolume(-5.0)),
            });
            for t in &tracks.audio_tracks {
                items.push(SubItem {
                    label: t.label.clone(),
                    shortcut: "",
                    checked: tracks.active_audio == Some(t.id),
                    action: SubAction::Cmd(PlayerCommand::SetAudioTrack(Some(t.id))),
                });
            }
        }
        ContextSubmenu::Subtitle => {
            items.push(SubItem {
                label: "关闭主字幕".into(),
                shortcut: "",
                checked: tracks.active_primary_sub.is_none(),
                action: SubAction::Cmd(PlayerCommand::SetPrimarySub(None)),
            });
            for t in tracks.sub_tracks.iter().take(6) {
                items.push(SubItem {
                    label: format!("主：{}", t.label),
                    shortcut: "",
                    checked: tracks.active_primary_sub == Some(t.id),
                    action: SubAction::Cmd(PlayerCommand::SetPrimarySub(Some(t.id))),
                });
            }
            items.push(SubItem {
                label: "关闭副字幕".into(),
                shortcut: "",
                checked: tracks.active_secondary_sub.is_none(),
                action: SubAction::Cmd(PlayerCommand::SetSecondarySub(None)),
            });
            items.push(SubItem {
                label: "字幕延迟 -0.1s".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AdjustSubDelay(-0.1)),
            });
            items.push(SubItem {
                label: "字幕延迟 +0.1s".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AdjustSubDelay(0.1)),
            });
            items.push(SubItem {
                label: "加载外挂字幕...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::AddSubtitleDialog),
            });
        }
        ContextSubmenu::Danmaku => {
            items.push(SubItem {
                label: if dm.settings.enabled {
                    "关闭弹幕".into()
                } else {
                    "开启弹幕".into()
                },
                shortcut: "D",
                checked: dm.settings.enabled,
                action: SubAction::ToggleDanmaku,
            });
            items.push(SubItem {
                label: "加载本地弹幕...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::Cmd(PlayerCommand::LoadDanmakuDialog),
            });
            let mut ao = dm.settings.clone();
            ao.anti_overlap = !ao.anti_overlap;
            items.push(SubItem {
                label: "防重叠泳道".into(),
                shortcut: "",
                checked: dm.settings.anti_overlap,
                action: SubAction::Cmd(PlayerCommand::UpdateDanmakuSettings(ao)),
            });
            items.push(SubItem {
                label: "打开弹幕侧栏".into(),
                shortcut: "Alt+2",
                checked: false,
                action: SubAction::OpenTab(SidebarTab::Danmaku),
            });
        }
        ContextSubmenu::View => {
            items.push(SubItem {
                label: "显示 / 隐藏侧栏".into(),
                shortcut: "W / T",
                checked: !view.view_state().sidebar_collapsed,
                action: SubAction::ToggleWideSidebar,
            });
            items.push(SubItem {
                label: if view.view_state().fullscreen {
                    "退出全屏".into()
                } else {
                    "真全屏".into()
                },
                shortcut: "F",
                checked: view.view_state().fullscreen,
                action: SubAction::ToggleFullscreen,
            });
            items.push(SubItem {
                label: "置顶小窗".into(),
                shortcut: "P",
                checked: view.view_state().mini_ontop,
                action: SubAction::ToggleMiniOnTop,
            });
            items.push(SubItem {
                label: "GPU 与渲染状态卡".into(),
                shortcut: "Ctrl+I",
                checked: enh.stats_expanded,
                action: SubAction::ToggleStats,
            });
        }
        ContextSubmenu::Appearance => {
            for mat in [
                MaterialStyle::Acrylic,
                MaterialStyle::Glass,
                MaterialStyle::Mica,
            ] {
                items.push(SubItem {
                    label: format!("材质：{}", mat.label()),
                    shortcut: "",
                    checked: view.material_style() == mat,
                    action: SubAction::Cmd(PlayerCommand::SetMaterialStyle(mat)),
                });
            }
            for style in [ControlBarStyle::Classic, ControlBarStyle::Capsule] {
                items.push(SubItem {
                    label: format!("底栏：{}", style.label()),
                    shortcut: "",
                    checked: view.control_bar_style() == style,
                    action: SubAction::Cmd(PlayerCommand::SetControlBarStyle(style)),
                });
            }
            items.push(SubItem {
                label: match view.theme_mode() {
                    ThemeMode::Dark => "切换到亮色主题".into(),
                    ThemeMode::Light => "切换到暗色主题".into(),
                },
                shortcut: "",
                checked: false,
                action: SubAction::ToggleTheme,
            });
        }
        ContextSubmenu::Tools => {
            items.push(SubItem {
                label: "设置...".into(),
                shortcut: "",
                checked: false,
                action: SubAction::OpenSettings,
            });
            // Screenshot is intentionally hidden unless enabled in Settings (default OFF).
            if view.screenshot_enabled() {
                items.push(SubItem {
                    label: "截图当前画面".into(),
                    shortcut: "S",
                    checked: false,
                    action: SubAction::Cmd(PlayerCommand::Screenshot),
                });
            }
            if items.is_empty() {
                items.push(SubItem {
                    label: "（无可用项）".into(),
                    shortcut: "",
                    checked: false,
                    action: SubAction::CloseMenuOnly,
                });
            }
        }
    }
    items
}

pub fn submenu_rect_logical(
    view: &PlayerShellView,
    root_x: f32,
    root_y: f32,
    sub: ContextSubmenu,
    vp_w: f32,
    vp_h: f32,
) -> (f32, f32, f32, f32) {
    let idx = ContextSubmenu::ALL
        .iter()
        .position(|&s| s == sub)
        .unwrap_or(0) as f32;
    let items_len = build_submenu_items(view, sub).len().max(1) as f32;
    let sub_h = PAD_PX * 2.0 + items_len * ROW_H_PX + (items_len - 1.0) * ROW_GAP_PX;
    let right_candidate = root_x + CONTEXT_MENU_WIDTH_PX + 4.0;
    let sub_x = if right_candidate + CONTEXT_SUBMENU_WIDTH_PX + 8.0 <= vp_w {
        right_candidate
    } else {
        (root_x - CONTEXT_SUBMENU_WIDTH_PX - 4.0).max(8.0)
    };
    let desired_y = root_y + PAD_PX + idx * (ROW_H_PX + ROW_GAP_PX);
    let sub_y = desired_y.clamp(8.0, (vp_h - sub_h - 8.0).max(8.0));
    (sub_x, sub_y, CONTEXT_SUBMENU_WIDTH_PX, sub_h)
}

pub fn render_context_menu(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    root_x: f32,
    root_y: f32,
    vp_w: f32,
    vp_h: f32,
) -> impl IntoElement {
    let fg = rgba(GlassTokens::TEXT_PRIMARY);
    let sub_fg = rgba(GlassTokens::TEXT_SECONDARY);
    let accent = rgba(GlassTokens::ACCENT);
    let active_sub = view.context_submenu();
    let blur = view.blur_enabled();
    let fallback_bg = if blur {
        rgba(0x0000_0000)
    } else {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    };

    let mut root_panel = div()
        .id("context-menu-root")
        .absolute()
        .left(px(root_x))
        .top(px(root_y))
        .w(px(CONTEXT_MENU_WIDTH_PX))
        .h(px(root_menu_height_px()))
        .rounded(px(RadiusTokens::MENU))
        .bg(fallback_bg)
        .when(!blur, |d| {
            d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
        })
        .p(px(PAD_PX))
        .flex()
        .flex_col()
        .gap(px(ROW_GAP_PX));

    for (idx, &sub) in ContextSubmenu::ALL.iter().enumerate() {
        let is_open = active_sub == Some(sub);
        root_panel = root_panel.child(
            div()
                .id(("ctx-root-row", idx))
                .h(px(ROW_H_PX))
                .px(px(12.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .text_xs()
                .text_color(if is_open { accent } else { fg })
                .when(is_open, |d| d.bg(rgba(GlassTokens::HOVER_BG)))
                .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                .on_hover(cx.listener(move |v, hovered: &bool, _, cx| {
                    if *hovered {
                        v.set_context_submenu(Some(sub), cx);
                    }
                }))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.set_context_submenu(Some(sub), cx);
                }))
                .child(sub.label())
                .child(svg_icon(
                    IconKind::ChevronRight,
                    13.0,
                    if is_open { accent } else { sub_fg },
                )),
        );
    }

    root_panel = root_panel
        .child(
            div()
                .my(px(3.0))
                .mx(px(8.0))
                .h(px(1.0))
                .bg(rgba(GlassTokens::DIVIDER)),
        )
        .child(
            div()
                .id("ctx-row-quit")
                .h(px(QUIT_ROW_H_PX))
                .px(px(12.0))
                .rounded(px(8.0))
                .bg(rgba(GlassTokens::MENU_HIGHLIGHT))
                .border_1()
                .border_color(rgba(GlassTokens::MENU_HIGHLIGHT_BORDER))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .text_xs()
                .text_color(fg)
                .hover(|s| s.bg(rgba(0x2867_A8CC)))
                .on_click(cx.listener(|v, _, window, cx| {
                    v.close_context_menu(cx);
                    v.dispatch_command(PlayerCommand::Quit, cx);
                    window.remove_window();
                }))
                .child("退出")
                .child(div().text_xs().text_color(sub_fg).child("Ctrl+Q")),
        );

    let mut layer = div().size_full().absolute().inset_0().child(root_panel);

    if let Some(sub) = active_sub {
        let items = build_submenu_items(view, sub);
        let (sx, sy, sw, sh) = submenu_rect_logical(view, root_x, root_y, sub, vp_w, vp_h);
        let mut sub_panel = div()
            .id("context-menu-sub")
            .absolute()
            .left(px(sx))
            .top(px(sy))
            .w(px(sw))
            .h(px(sh))
            .rounded(px(RadiusTokens::MENU))
            .bg(fallback_bg)
            .when(!blur, |d| {
                d.border_1().border_color(rgba(GlassTokens::BORDER_U32))
            })
            .p(px(PAD_PX))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP_PX));

        for (i, item) in items.into_iter().enumerate() {
            let act = item.action;
            let checked = item.checked;
            sub_panel = sub_panel.child(
                div()
                    .id(("ctx-sub-row", i))
                    .h(px(ROW_H_PX))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(if checked { accent } else { fg })
                    .hover(|s| s.bg(rgba(GlassTokens::HOVER_BG)))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.close_context_menu(cx);
                        match act.clone() {
                            SubAction::Cmd(cmd) => v.dispatch_command(cmd, cx),
                            SubAction::ToggleWideSidebar => v.toggle_sidebar(cx),
                            SubAction::ToggleFullscreen => v.toggle_fullscreen(window, cx),
                            SubAction::ToggleMiniOnTop => v.toggle_mini_ontop(window, cx),
                            SubAction::ToggleStats => {
                                v.toggle_stats_card(cx);
                                v.open_sidebar_tab(SidebarTab::Enhance, cx);
                            }
                            SubAction::OpenTab(tab) => v.open_sidebar_tab(tab, cx),
                            SubAction::ToggleDanmaku => v.toggle_danmaku_enabled(cx),
                            SubAction::ToggleTheme => v.toggle_theme(cx),
                            SubAction::OpenSettings => v.toggle_settings_modal(cx),
                            SubAction::CloseMenuOnly => {}
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .overflow_hidden()
                            .child(div().w(px(14.0)).flex_shrink_0().when(checked, |d| {
                                d.child(svg_icon(IconKind::Check, 13.0, accent))
                            }))
                            .child(item.label),
                    )
                    .when(!item.shortcut.is_empty(), |r| {
                        r.child(div().text_xs().text_color(sub_fg).child(item.shortcut))
                    }),
            );
        }

        layer = layer.child(sub_panel);
    }

    layer
}
