//! Right-hand three-tab sidebar (Playlist / Danmaku / Enhance), rendered as either a
//! 300px docked solid panel or a frosted-glass overlay drawer.

use crate::shell::{
    PlayerCommand, PlayerShellView, SIDEBAR_WIDTH_PX, TOP_BAR_HEIGHT_PX, TextInputTarget,
};
use crate::state::UpscalerLoadState;
use crate::tokens::{GlassTokens, ThemeTokens};
use gpui::{Context, IntoElement, div, prelude::*, px, rgba};
use loom_player_core::playback::format_time_secs;
use loom_player_core::presets::{
    GpuPreference, HdrToneMappingPreset, InterpolationPreset, UpscalerPreset,
};
use loom_player_core::view_state::SidebarTab;

pub fn render_sidebar(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    drawer_visible: bool,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let panel_bg = if drawer_visible && view.blur_enabled() {
        rgba(0x0000_0000)
    } else if drawer_visible {
        rgba(0x1012_18CC)
    } else {
        rgba(theme.bg_surface)
    };
    let text_primary = if drawer_visible {
        rgba(GlassTokens::TEXT_PRIMARY)
    } else {
        rgba(theme.text_primary)
    };
    let text_secondary = if drawer_visible {
        rgba(GlassTokens::TEXT_SECONDARY)
    } else {
        rgba(theme.text_secondary)
    };
    let accent = if drawer_visible {
        rgba(GlassTokens::ACCENT)
    } else {
        rgba(theme.accent_primary)
    };
    let selected_bg = if drawer_visible {
        rgba(0xFFFF_FF22)
    } else {
        rgba(theme.accent_selected)
    };
    let border = rgba(theme.border_subtle);
    let active_tab = view.view_state().active_tab;

    let tab_btn = |id: &'static str, label: &'static str, tab: SidebarTab| {
        let is_active = active_tab == tab;
        div()
            .id(id)
            .flex_1()
            .h(px(30.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_xs()
            .text_color(if is_active { accent } else { text_secondary })
            .when(is_active, |d| d.bg(selected_bg))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.set_active_tab(tab, cx);
            }))
            .child(label)
    };

    let mut root = div()
        .id("right-sidebar")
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
        .gap_3()
        .text_color(text_primary)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .pb_2()
                .border_b_1()
                .border_color(border)
                .child(tab_btn("tab-playlist", "选集", SidebarTab::Playlist))
                .child(tab_btn("tab-danmaku", "弹幕", SidebarTab::Danmaku))
                .child(tab_btn("tab-enhance", "增强", SidebarTab::Enhance)),
        );

    root = match active_tab {
        SidebarTab::Playlist => root.child(render_playlist_tab(
            view,
            cx,
            text_primary,
            text_secondary,
            accent,
            selected_bg,
            border,
        )),
        SidebarTab::Danmaku => root.child(render_danmaku_tab(
            view,
            cx,
            text_primary,
            text_secondary,
            accent,
            selected_bg,
            border,
        )),
        SidebarTab::Enhance => root.child(render_enhance_tab(
            view,
            cx,
            text_primary,
            text_secondary,
            accent,
            selected_bg,
            border,
        )),
    };

    root
}

fn render_playlist_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    text_primary: gpui::Rgba,
    text_secondary: gpui::Rgba,
    accent: gpui::Rgba,
    selected_bg: gpui::Rgba,
    border: gpui::Rgba,
) -> impl IntoElement {
    let episodes = view.episodes();
    let current = view.current_episode_path();
    let reversed = view.playlist_reversed();
    let auto_next = view.auto_next();
    let filter_raw = view.playlist_filter();
    let filter_lc = filter_raw.trim().to_ascii_lowercase();
    let filter_active = view.active_text_input() == Some(TextInputTarget::PlaylistFilter);

    let mut indices: Vec<usize> = (0..episodes.len())
        .filter(|&i| {
            filter_lc.is_empty()
                || episodes[i]
                    .display_name
                    .to_ascii_lowercase()
                    .contains(&filter_lc)
        })
        .collect();
    if reversed {
        indices.reverse();
    }

    let mut list = div()
        .id("playlist-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(view.playlist_scroll())
        .flex()
        .flex_col()
        .gap_1();

    if episodes.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("打开视频或文件夹后自动聚合当前目录剧集"),
        );
    } else if indices.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("没有匹配的剧集"),
        );
    } else {
        for idx in indices {
            let ep = &episodes[idx];
            let is_cur = current.is_some_and(|p| p == ep.path.as_path());
            let path = ep.path.clone();
            let prefix = if is_cur {
                "▶ "
            } else if ep.completed {
                "✓ "
            } else {
                ""
            };
            let mut tags = String::new();
            if ep.has_external_sub {
                tags.push_str(" [字]");
            }
            if ep.has_local_danmaku {
                tags.push_str(" [弹]");
            }
            list = list.child(
                div()
                    .id(("ep-row", idx))
                    .px_2()
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(is_cur, |d| d.bg(selected_bg))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::PlayEpisode(path.clone()), cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(if is_cur { accent } else { text_primary })
                            .child(format!("{prefix}{}{tags}", ep.display_name)),
                    )
                    .when(ep.progress_ratio > 0.01, |row| {
                        let w = (240.0 * ep.progress_ratio.clamp(0.0, 1.0)).max(4.0);
                        row.child(
                            div()
                                .w_full()
                                .h(px(2.0))
                                .rounded(px(1.0))
                                .bg(rgba(0xFFFF_FF20))
                                .child(div().h_full().w(px(w)).bg(accent)),
                        )
                    }),
            );
        }
    }

    let filter_display = if filter_raw.is_empty() {
        if filter_active {
            "输入剧集关键词… (Enter/Esc 退出)".to_string()
        } else {
            "点击按名称筛选剧集…".to_string()
        }
    } else if filter_active {
        format!("{filter_raw}▏")
    } else {
        filter_raw.to_string()
    };

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(text_secondary)
                .child(format!("共 {} 话", episodes.len()))
                .child(
                    div()
                        .id("playlist-sort-btn")
                        .px_2()
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(selected_bg)
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_playlist_reversed(cx);
                        }))
                        .child(if reversed { "倒序" } else { "正序" }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("playlist-filter-box")
                        .flex_1()
                        .px_2()
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0x0000_0028))
                        .border_1()
                        .border_color(if filter_active { accent } else { border })
                        .cursor_pointer()
                        .text_xs()
                        .text_color(if filter_raw.is_empty() {
                            text_secondary
                        } else {
                            text_primary
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.set_active_text_input(Some(TextInputTarget::PlaylistFilter), cx);
                        }))
                        .child(filter_display),
                )
                .when(!filter_raw.is_empty(), |row| {
                    row.child(
                        div()
                            .id("playlist-filter-clear")
                            .px_2()
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(text_secondary)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.clear_playlist_filter(cx);
                            }))
                            .child("✕"),
                    )
                }),
        )
        .child(list)
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(
                    div()
                        .id("playlist-autonext-btn")
                        .cursor_pointer()
                        .text_color(if auto_next { accent } else { text_secondary })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::ToggleAutoNext, cx);
                        }))
                        .child(if auto_next {
                            "☑ 自动连播"
                        } else {
                            "☐ 自动连播"
                        }),
                )
                .child(
                    div()
                        .id("playlist-open-folder-btn")
                        .cursor_pointer()
                        .text_color(text_secondary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::OpenFolderDialog, cx);
                        }))
                        .child("切换目录"),
                ),
        )
}

fn render_danmaku_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    text_primary: gpui::Rgba,
    text_secondary: gpui::Rgba,
    accent: gpui::Rgba,
    selected_bg: gpui::Rgba,
    border: gpui::Rgba,
) -> impl IntoElement {
    let dm = view.danmaku_state();
    let cfg = dm.settings.clone();
    let kw_active = view.active_text_input() == Some(TextInputTarget::DanmakuKeyword);
    let kw_draft = view.danmaku_keyword_draft();
    let search_active = view.active_text_input() == Some(TextInputTarget::DanmakuSearch);
    let search_raw = view.danmaku_search();
    let search_lc = search_raw.trim().to_ascii_lowercase();

    let pill = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px_2()
            .py(px(3.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .text_xs()
            .text_color(if active { accent } else { text_secondary })
            .when(active, |d| d.bg(selected_bg))
            .child(label)
    };

    let mut opacity_row = div().flex().items_center().gap_1();
    for &(label, val) in &[
        ("40%", 0.40f32),
        ("70%", 0.70),
        ("85%", 0.85),
        ("100%", 1.0),
    ] {
        let active = (cfg.opacity - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.opacity = val;
        opacity_row = opacity_row.child(
            pill(
                match label {
                    "40%" => "dm-op-40",
                    "70%" => "dm-op-70",
                    "85%" => "dm-op-85",
                    _ => "dm-op-100",
                },
                label,
                active,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            })),
        );
    }

    let mut area_row = div().flex().items_center().gap_1();
    for &(label, val) in &[
        ("1/4", 0.25f32),
        ("1/2", 0.50),
        ("3/4", 0.75),
        ("全屏", 1.0),
    ] {
        let active = (cfg.area_ratio - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.area_ratio = val;
        area_row = area_row.child(
            pill(
                match label {
                    "1/4" => "dm-area-25",
                    "1/2" => "dm-area-50",
                    "3/4" => "dm-area-75",
                    _ => "dm-area-100",
                },
                label,
                active,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            })),
        );
    }

    let mut font_row = div().flex().items_center().gap_1();
    for &(id, label, val) in &[
        ("dm-fs-75", "0.75×", 0.75f32),
        ("dm-fs-100", "1.0×", 1.0),
        ("dm-fs-125", "1.25×", 1.25),
        ("dm-fs-150", "1.5×", 1.5),
    ] {
        let active = (cfg.font_scale - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.font_scale = val;
        font_row = font_row.child(pill(id, label, active).on_click(cx.listener(
            move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            },
        )));
    }

    let mut speed_row = div().flex().items_center().gap_1();
    for &(id, label, val) in &[
        ("dm-spd-75", "慢", 0.75f32),
        ("dm-spd-100", "适中", 1.0),
        ("dm-spd-125", "较快", 1.25),
        ("dm-spd-150", "极快", 1.5),
    ] {
        let active = (cfg.speed_multiplier - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.speed_multiplier = val;
        speed_row = speed_row.child(pill(id, label, active).on_click(cx.listener(
            move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            },
        )));
    }

    let mut block_scroll = cfg.clone();
    block_scroll.block_scroll = !cfg.block_scroll;
    let mut block_top = cfg.clone();
    block_top.block_top = !cfg.block_top;
    let mut block_bottom = cfg.clone();
    block_bottom.block_bottom = !cfg.block_bottom;
    let mut block_color = cfg.clone();
    block_color.block_color = !cfg.block_color;
    let mut anti_overlap = cfg.clone();
    anti_overlap.anti_overlap = !cfg.anti_overlap;
    let mut toggle_enabled = cfg.clone();
    toggle_enabled.enabled = !cfg.enabled;

    let mut kw_chips = div().flex().flex_wrap().gap_1();
    for (idx, kw) in cfg.keyword_filters.iter().enumerate() {
        kw_chips = kw_chips.child(
            div()
                .id(("dm-kw-chip", idx))
                .px_2()
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(selected_bg)
                .cursor_pointer()
                .text_xs()
                .text_color(text_primary)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.remove_danmaku_keyword(idx, cx);
                }))
                .child(format!("{kw} ✕")),
        );
    }

    let filtered_tl: Vec<(f64, &str)> = dm
        .timeline_entries
        .iter()
        .filter(|(_, text)| search_lc.is_empty() || text.to_ascii_lowercase().contains(&search_lc))
        .take(200)
        .map(|(ts, text)| (*ts, text.as_str()))
        .collect();

    let mut timeline = div()
        .id("danmaku-timeline-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(view.danmaku_scroll())
        .flex()
        .flex_col()
        .gap_1();
    if dm.timeline_entries.is_empty() {
        timeline = timeline.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("尚未加载弹幕（支持 B 站 .xml 或手动指定 .ass，绝不与双字幕冲突）"),
        );
    } else if filtered_tl.is_empty() {
        timeline = timeline.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("没有匹配的弹幕内容"),
        );
    } else {
        for (idx, (ts, text)) in filtered_tl.into_iter().enumerate() {
            let jump_to = ts;
            timeline = timeline.child(
                div()
                    .id(("dm-tl", idx))
                    .px_1()
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(text_secondary)
                    .hover(|s| s.bg(rgba(0xFFFF_FF18)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::SeekAbsolute(jump_to), cx);
                    }))
                    .child(format!("[{}] {}", format_time_secs(ts), text)),
            );
        }
    }

    let kw_placeholder = if kw_draft.is_empty() {
        if kw_active {
            "输入屏蔽词后按 Enter 添加…".to_string()
        } else {
            "+ 添加屏蔽关键词…".to_string()
        }
    } else {
        format!("{kw_draft}▏")
    };
    let search_placeholder = if search_raw.is_empty() {
        if search_active {
            "搜索弹幕时间轴…".to_string()
        } else {
            "点击搜索弹幕时间轴…".to_string()
        }
    } else if search_active {
        format!("{search_raw}▏")
    } else {
        search_raw.to_string()
    };

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    pill(
                        "dm-toggle-enabled",
                        if cfg.enabled {
                            "弹幕：开 (D)"
                        } else {
                            "弹幕：关 (D)"
                        },
                        cfg.enabled,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(
                            PlayerCommand::UpdateDanmakuSettings(toggle_enabled.clone()),
                            cx,
                        );
                    })),
                )
                .child(
                    div()
                        .id("dm-load-btn")
                        .px_2()
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .bg(selected_bg)
                        .cursor_pointer()
                        .text_xs()
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::LoadDanmakuDialog, cx);
                        }))
                        .child("加载弹幕"),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child(match &dm.source_label {
                    Some(src) => format!("{src} · {} 条", dm.total_count),
                    None => "未加载本地弹幕".to_string(),
                }),
        )
        .child(div().text_xs().text_color(text_secondary).child("不透明度"))
        .child(opacity_row)
        .child(div().text_xs().text_color(text_secondary).child("显示区域"))
        .child(area_row)
        .child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("字号 / 速度"),
        )
        .child(font_row)
        .child(speed_row)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    pill("dm-anti-overlap", "防重叠", cfg.anti_overlap).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.dispatch_command(
                                PlayerCommand::UpdateDanmakuSettings(anti_overlap.clone()),
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    pill("dm-blk-scroll", "蔽滚动", cfg.block_scroll).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.dispatch_command(
                                PlayerCommand::UpdateDanmakuSettings(block_scroll.clone()),
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    pill("dm-blk-top", "蔽顶部", cfg.block_top).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.dispatch_command(
                                PlayerCommand::UpdateDanmakuSettings(block_top.clone()),
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    pill("dm-blk-bot", "蔽底部", cfg.block_bottom).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.dispatch_command(
                                PlayerCommand::UpdateDanmakuSettings(block_bottom.clone()),
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    pill("dm-blk-col", "蔽彩色", cfg.block_color).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.dispatch_command(
                                PlayerCommand::UpdateDanmakuSettings(block_color.clone()),
                                cx,
                            );
                        },
                    )),
                ),
        )
        .child(
            div()
                .id("dm-kw-input")
                .px_2()
                .py(px(4.0))
                .rounded(px(5.0))
                .bg(rgba(0x0000_0028))
                .border_1()
                .border_color(if kw_active { accent } else { border })
                .cursor_pointer()
                .text_xs()
                .text_color(if kw_draft.is_empty() {
                    text_secondary
                } else {
                    text_primary
                })
                .on_click(cx.listener(|v, _, _, cx| {
                    v.set_active_text_input(Some(TextInputTarget::DanmakuKeyword), cx);
                }))
                .child(kw_placeholder),
        )
        .when(!cfg.keyword_filters.is_empty(), |col| col.child(kw_chips))
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("dm-search-box")
                        .flex_1()
                        .px_2()
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(rgba(0x0000_0028))
                        .border_1()
                        .border_color(if search_active { accent } else { border })
                        .cursor_pointer()
                        .text_xs()
                        .text_color(if search_raw.is_empty() {
                            text_secondary
                        } else {
                            text_primary
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.set_active_text_input(Some(TextInputTarget::DanmakuSearch), cx);
                        }))
                        .child(search_placeholder),
                )
                .when(!search_raw.is_empty(), |row| {
                    row.child(
                        div()
                            .id("dm-search-clear")
                            .px_2()
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(text_secondary)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.clear_danmaku_search(cx);
                            }))
                            .child("✕"),
                    )
                }),
        )
        .child(timeline)
}

fn render_enhance_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    text_primary: gpui::Rgba,
    text_secondary: gpui::Rgba,
    accent: gpui::Rgba,
    selected_bg: gpui::Rgba,
    border: gpui::Rgba,
) -> impl IntoElement {
    let enh = view.enhance_state();
    let dst = view.last_video_px();
    let warn_color = rgba(0xF59E_0BFF);

    let (scale_hint, is_warn) = match &enh.upscaler_state {
        UpscalerLoadState::Off => ("当前状态：原生渲染（无超分 Pass）".to_string(), false),
        UpscalerLoadState::MissingFiles(files) => {
            let first = files.first().map(String::as_str).unwrap_or("*.glsl");
            (
                format!("缺少着色器资源：{first}（请放入 shaders/ 目录）"),
                true,
            )
        }
        UpscalerLoadState::LoadFailed(err) => (format!("着色器加载失败：{err}"), true),
        UpscalerLoadState::Loaded => {
            if !enh.upscaler.requires_upscale_threshold() {
                ("已加载自定义着色器".to_string(), false)
            } else if let Some((sw, sh)) = enh.video_src_size {
                let min_r = enh.upscaler.min_scale_ratio();
                let ratio = (f64::from(dst[0]) / f64::from(sw.max(1)))
                    .min(f64::from(dst[1]) / f64::from(sh.max(1)));
                if enh.upscaler.is_upscale_pass_active(sw, sh, dst[0], dst[1]) {
                    (
                        format!("已加载着色器 · 满足放大条件（{ratio:.2}× > {min_r:.1}×）"),
                        false,
                    )
                } else {
                    (
                        format!("已加载着色器 · 等待放大（{ratio:.2}× ≤ {min_r:.1}×）"),
                        false,
                    )
                }
            } else {
                ("已加载着色器 · 待播放视频后判定缩放倍率".to_string(), false)
            }
        }
    };

    let pill = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px_2()
            .py(px(3.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .text_xs()
            .text_color(if active { accent } else { text_secondary })
            .when(active, |d| d.bg(selected_bg))
            .child(label)
    };

    let upscalers = [
        ("enh-up-none", "原生", UpscalerPreset::None),
        ("enh-up-a4km", "动画轻度", UpscalerPreset::AnimeLight),
        ("enh-up-a4kul", "动画高清", UpscalerPreset::AnimeHigh),
        ("enh-up-artcnn", "ArtCNN", UpscalerPreset::ArtCnn),
        ("enh-up-cunny", "CuNNy", UpscalerPreset::CuNny),
        ("enh-up-fsrcnnx", "FSRCNNX", UpscalerPreset::Fsrcnnx),
    ];
    let mut up_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in upscalers {
        let active = enh.upscaler == preset;
        let chosen = preset.clone();
        up_row = up_row.child(
            pill(id, label, active).on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetUpscaler(chosen.clone()), cx);
            })),
        );
    }

    let interps = [
        ("enh-int-off", "关闭", InterpolationPreset::Off),
        ("enh-int-film", "电影", InterpolationPreset::Film),
        ("enh-int-anime", "动画", InterpolationPreset::Anime),
        ("enh-int-lin", "柔和线性", InterpolationPreset::SmoothLinear),
    ];
    let mut int_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in interps {
        let active = enh.interpolation == preset;
        int_row = int_row.child(pill(id, label, active).on_click(cx.listener(
            move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetInterpolation(preset), cx);
            },
        )));
    }

    let hdrs = [
        (
            "enh-hdr-bt",
            "自动 (auto)",
            HdrToneMappingPreset::AutoBt2390,
        ),
        ("enh-hdr-sp", "spline", HdrToneMappingPreset::Spline),
        ("enh-hdr-ha", "hable", HdrToneMappingPreset::Hable),
        ("enh-hdr-cl", "clip", HdrToneMappingPreset::Clip),
    ];
    let mut hdr_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in hdrs {
        let active = enh.hdr == preset;
        hdr_row = hdr_row.child(pill(id, label, active).on_click(cx.listener(
            move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetHdrToneMapping(preset), cx);
            },
        )));
    }

    let gpus = [
        ("enh-gpu-auto", "自动", GpuPreference::Auto),
        ("enh-gpu-dgpu", "独显", GpuPreference::Discrete),
        ("enh-gpu-igpu", "核显", GpuPreference::Integrated),
    ];
    let mut gpu_row = div().flex().items_center().gap_1();
    for (id, label, pref) in gpus {
        let active = enh.gpu_preference == pref;
        gpu_row = gpu_row.child(pill(id, label, active).on_click(cx.listener(
            move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetGpuPreference(pref), cx);
            },
        )));
    }

    let skip_summary = format!(
        "片头：{} · 片尾：{}",
        enh.intro_end_secs
            .map(format_time_secs)
            .unwrap_or_else(|| "未设".into()),
        enh.outro_start_secs
            .map(format_time_secs)
            .unwrap_or_else(|| "未设".into()),
    );

    div()
        .id("enhance-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(view.enhance_scroll())
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("超分预设（2× 互斥防过载）"),
        )
        .child(up_row)
        .child(
            div()
                .text_xs()
                .text_color(if is_warn { warn_color } else { accent })
                .child(scale_hint),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("插帧与帧同步（幂等元组）"),
        )
        .child(int_row)
        .child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .child("HDR 色调映射"),
        )
        .child(hdr_row)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(text_secondary)
                .child(format!(
                    "调色 亮{} 对{} 饱{} 伽{}",
                    enh.brightness, enh.contrast, enh.saturation, enh.gamma
                ))
                .child(
                    div()
                        .id("enh-eq-reset")
                        .cursor_pointer()
                        .text_color(accent)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::SetColorEq(0, 0, 0, 0), cx);
                        }))
                        .child("重置"),
                ),
        )
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary)
                        .child(skip_summary),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            pill("enh-mark-intro", "设片头结束", false).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::MarkIntroEnd, cx);
                                },
                            )),
                        )
                        .child(
                            pill("enh-mark-outro", "设片尾开始", false).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.dispatch_command(PlayerCommand::MarkOutroStart, cx);
                                },
                            )),
                        )
                        .child(pill("enh-clear-skip", "清除", false).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ClearSkipMarkers, cx);
                            },
                        )))
                        .child(
                            pill(
                                "enh-auto-skip",
                                if enh.auto_skip {
                                    "☑ 自动跳过"
                                } else {
                                    "☐ 自动跳过"
                                },
                                enh.auto_skip,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleAutoSkip, cx);
                            })),
                        )
                        .child(
                            pill(
                                "enh-remember-video",
                                if enh.remember_per_video_prefs {
                                    "☑ 记住单视频轨道/跳过"
                                } else {
                                    "☐ 记住单视频轨道/跳过"
                                },
                                enh.remember_per_video_prefs,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleRememberPerVideo, cx);
                            })),
                        ),
                ),
        )
        .when_some(enh.cross_adapter_warning.clone(), |col, msg| {
            col.child(div().text_xs().text_color(warn_color).child(msg))
        })
        .when_some(enh.config_warning.clone(), |col, msg| {
            col.child(div().text_xs().text_color(warn_color).child(msg))
        })
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id("enh-stats-toggle")
                        .cursor_pointer()
                        .text_xs()
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_stats_card(cx);
                        }))
                        .child(if enh.stats_expanded {
                            "▾ GPU 与渲染状态卡 (Ctrl+I)"
                        } else {
                            "▸ GPU 与渲染状态卡 (Ctrl+I)"
                        }),
                )
                .when(enh.stats_expanded, |card| {
                    let snap = view.snapshot();
                    card.child(
                        div()
                            .p_2()
                            .rounded(px(6.0))
                            .bg(rgba(0x0000_0030))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_xs()
                            .text_color(text_secondary)
                            .child(format!(
                                "GPU：{} ({})",
                                view.adapter_name(),
                                enh.adapter_luid
                            ))
                            .child(format!(
                                "硬解：{} · 帧率：{:.1} · 掉帧：{} · 延迟：{}",
                                snap.hwdec.as_deref().unwrap_or("none"),
                                enh.est_vf_fps.unwrap_or(0.0),
                                enh.frame_drops,
                                enh.vo_delayed
                            ))
                            .child("GPU 偏好（重启生效）：")
                            .child(gpu_row)
                            .when(enh.gpu_restart_hint, |c| {
                                c.child(
                                    div()
                                        .text_color(accent)
                                        .child("已保存 GPU 偏好，下次启动生效"),
                                )
                            }),
                    )
                }),
        )
}
