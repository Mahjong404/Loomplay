//! Right-hand three-tab sidebar (Playlist / Danmaku / Enhance), rendered as either a
//! 300px docked translucent panel (reflecting Win11 Acrylic / Mica + user opacity) or an
//! over-video Acrylic/Glass/Mica drawer.

use crate::icons::{IconKind, svg_icon};
use crate::shell::{PlayerCommand, PlayerShellView, TextInputTarget};
use crate::state::UpscalerLoadState;
use crate::tokens::{GlassTokens, LayoutTokens, RadiusTokens, ThemeTokens};
use crate::widgets::{anchored_slider, badge, section_card, status_dot, text_pill};
use gpui::{Context, IntoElement, Rgba, div, prelude::*, px, rgba};
use loom_player_core::playback::format_time_secs;
use loom_player_core::presets::{
    GpuPreference, HdrToneMappingPreset, InterpolationPreset, UpscalerPreset,
};
use loom_player_core::view_state::SidebarTab;

pub fn render_sidebar(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    drawer_visible: bool,
    vp_w: f32,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let panel_bg = if drawer_visible && view.blur_enabled() {
        rgba(0x0000_0000)
    } else if drawer_visible {
        let (_, panel, _, _) =
            GlassTokens::material_spec(view.material_style(), view.background_opacity());
        rgba(GlassTokens::rgba_u32(panel))
    } else {
        rgba(ThemeTokens::sidebar_bg(
            view.theme_mode(),
            view.material_style(),
            view.background_opacity(),
        ))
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
        rgba(GlassTokens::ACTIVE_BG)
    } else {
        rgba(theme.accent_selected)
    };
    let hover_bg = if drawer_visible {
        rgba(GlassTokens::HOVER_BG)
    } else {
        rgba(theme.bg_control_hover)
    };
    let input_bg = if drawer_visible {
        rgba(GlassTokens::INPUT_BG)
    } else {
        rgba(theme.bg_input)
    };
    let card_bg = if drawer_visible {
        rgba(0xFFFF_FF0C)
    } else {
        rgba(theme.bg_chip)
    };
    let track_bg = if drawer_visible {
        rgba(GlassTokens::TRACK_BG)
    } else {
        rgba(theme.bg_track)
    };
    let border = if drawer_visible {
        rgba(GlassTokens::BORDER_U32)
    } else {
        rgba(theme.border_subtle)
    };
    let warn_color = if drawer_visible {
        rgba(0xF1BC_77FF)
    } else {
        rgba(theme.state_blocked)
    };
    let active_tab = view.view_state().active_tab;

    let tab_btn = |id: &'static str, label: &'static str, tab: SidebarTab| {
        let is_active = active_tab == tab;
        div()
            .id(id)
            .flex_1()
            .h(px(30.0))
            .rounded(px(RadiusTokens::MD))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_xs()
            .text_color(if is_active { accent } else { text_secondary })
            .when(is_active, |d| d.bg(selected_bg))
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.set_active_tab(tab, cx);
            }))
            .child(label)
    };

    let mut root = div()
        .id("right-sidebar")
        .absolute()
        .top(px(LayoutTokens::TOP_BAR_H))
        .right_0()
        .bottom_0()
        .w(px(LayoutTokens::SIDEBAR_W))
        .bg(panel_bg)
        .border_l_1()
        .border_color(border)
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
            hover_bg,
            input_bg,
            track_bg,
            border,
        )),
        SidebarTab::Danmaku => root.child(render_danmaku_tab(
            view,
            cx,
            text_primary,
            text_secondary,
            accent,
            selected_bg,
            hover_bg,
            input_bg,
            card_bg,
            border,
        )),
        SidebarTab::Enhance => root.child(render_enhance_tab(
            view,
            cx,
            drawer_visible,
            vp_w,
            text_primary,
            text_secondary,
            accent,
            selected_bg,
            hover_bg,
            card_bg,
            track_bg,
            border,
            warn_color,
        )),
    };

    root
}

#[allow(clippy::too_many_arguments)]
fn render_playlist_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    text_primary: Rgba,
    text_secondary: Rgba,
    accent: Rgba,
    selected_bg: Rgba,
    hover_bg: Rgba,
    input_bg: Rgba,
    track_bg: Rgba,
    border: Rgba,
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
                .p_2()
                .child("打开视频或文件夹后自动聚合当前目录剧集"),
        );
    } else if indices.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .p_2()
                .child("没有匹配的剧集"),
        );
    } else {
        for idx in indices {
            let ep = &episodes[idx];
            let is_cur = current.is_some_and(|p| p == ep.path.as_path());
            let path = ep.path.clone();
            let pct = (ep.progress_ratio.clamp(0.0, 1.0) * 100.0).max(2.0);
            list = list.child(
                div()
                    .id(("ep-row", idx))
                    .relative()
                    .px(px(9.0))
                    .py(px(7.0))
                    .rounded(px(RadiusTokens::MD))
                    .cursor_pointer()
                    .when(is_cur, |d| d.bg(selected_bg))
                    .hover(move |s| s.bg(hover_bg))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .when(is_cur, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left(px(2.0))
                                .top(px(7.0))
                                .bottom(px(7.0))
                                .w(px(2.5))
                                .rounded(px(1.5))
                                .bg(accent),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .when(is_cur, |r| {
                                        r.child(svg_icon(IconKind::Play, 11.0, accent))
                                    })
                                    .when(!is_cur && ep.completed, |r| {
                                        r.child(svg_icon(IconKind::Check, 11.0, text_secondary))
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_color(if is_cur { accent } else { text_primary })
                                            .child(ep.display_name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .flex_shrink_0()
                                    .when(ep.has_external_sub, |r| {
                                        r.child(badge("字", selected_bg, text_secondary))
                                    })
                                    .when(ep.has_local_danmaku, |r| {
                                        r.child(badge("弹", selected_bg, accent))
                                    }),
                            ),
                    )
                    .when(ep.progress_ratio > 0.01, |row| {
                        row.child(
                            div()
                                .w_full()
                                .h(px(2.5))
                                .rounded(px(1.5))
                                .bg(track_bg)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(pct / 100.0))
                                        .rounded(px(1.5))
                                        .bg(accent),
                                ),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::PlayEpisode(path.clone()), cx);
                    })),
            );
        }
    }

    let filter_display = if filter_raw.is_empty() {
        if filter_active {
            "输入关键词… (Enter/Esc)".to_string()
        } else {
            "按名称筛选剧集…".to_string()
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
                        .py(px(3.0))
                        .rounded(px(RadiusTokens::SM))
                        .cursor_pointer()
                        .bg(selected_bg)
                        .hover(move |s| s.bg(hover_bg))
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_playlist_reversed(cx);
                        }))
                        .child(svg_icon(IconKind::Sort, 12.0, text_secondary))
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
                        .py(px(5.0))
                        .rounded(px(RadiusTokens::SM))
                        .bg(input_bg)
                        .border_1()
                        .border_color(if filter_active { accent } else { border })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_xs()
                        .text_color(if filter_raw.is_empty() {
                            text_secondary
                        } else {
                            text_primary
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.set_active_text_input(Some(TextInputTarget::PlaylistFilter), cx);
                        }))
                        .child(svg_icon(IconKind::Search, 12.0, text_secondary))
                        .child(div().min_w_0().overflow_hidden().child(filter_display)),
                )
                .when(!filter_raw.is_empty(), |row| {
                    row.child(
                        div()
                            .id("playlist-filter-clear")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(RadiusTokens::SM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.clear_playlist_filter(cx);
                            }))
                            .child(svg_icon(IconKind::Close, 12.0, text_secondary)),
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
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .text_color(if auto_next { accent } else { text_secondary })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::ToggleAutoNext, cx);
                        }))
                        .when(auto_next, |d| {
                            d.child(svg_icon(IconKind::Check, 12.0, accent))
                        })
                        .child("自动连播"),
                )
                .child(
                    div()
                        .id("playlist-open-folder-btn")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_color(text_secondary)
                        .hover(move |s| s.text_color(text_primary))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.dispatch_command(PlayerCommand::OpenFolderDialog, cx);
                        }))
                        .child(svg_icon(IconKind::Folder, 12.0, text_secondary))
                        .child("切换目录"),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_danmaku_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    text_primary: Rgba,
    text_secondary: Rgba,
    accent: Rgba,
    selected_bg: Rgba,
    hover_bg: Rgba,
    input_bg: Rgba,
    card_bg: Rgba,
    border: Rgba,
) -> impl IntoElement {
    let dm = view.danmaku_state();
    let cfg = dm.settings.clone();
    let kw_active = view.active_text_input() == Some(TextInputTarget::DanmakuKeyword);
    let kw_draft = view.danmaku_keyword_draft();
    let search_active = view.active_text_input() == Some(TextInputTarget::DanmakuSearch);
    let search_raw = view.danmaku_search();
    let search_lc = search_raw.trim().to_ascii_lowercase();
    let params_expanded = view.danmaku_params_expanded();

    let mut opacity_row = div().flex().items_center().gap_1();
    for &(id, label, val) in &[
        ("dm-op-40", "40%", 0.40f32),
        ("dm-op-70", "70%", 0.70),
        ("dm-op-85", "85%", 0.85),
        ("dm-op-100", "100%", 1.0),
    ] {
        let active = (cfg.opacity - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.opacity = val;
        opacity_row = opacity_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .flex_1()
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            })),
        );
    }

    let mut area_row = div().flex().items_center().gap_1();
    for &(id, label, val) in &[
        ("dm-area-25", "1/4", 0.25f32),
        ("dm-area-50", "1/2", 0.50),
        ("dm-area-75", "3/4", 0.75),
        ("dm-area-100", "全屏", 1.0),
    ] {
        let active = (cfg.area_ratio - val).abs() < 0.05;
        let mut next = cfg.clone();
        next.area_ratio = val;
        area_row = area_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .flex_1()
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
        font_row = font_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .flex_1()
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            })),
        );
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
        speed_row = speed_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .flex_1()
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next.clone()), cx);
            })),
        );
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
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(text_primary)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.remove_danmaku_keyword(idx, cx);
                }))
                .child(kw.clone())
                .child(svg_icon(IconKind::Close, 10.0, text_secondary)),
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
        .gap(px(2.0));
    if dm.timeline_entries.is_empty() {
        timeline = timeline.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .p_2()
                .child("尚未加载弹幕（支持 B 站 .xml 或手动指定 .ass，与双字幕完全隔离）"),
        );
    } else if filtered_tl.is_empty() {
        timeline = timeline.child(
            div()
                .text_xs()
                .text_color(text_secondary)
                .p_2()
                .child("没有匹配的弹幕内容"),
        );
    } else {
        for (idx, (ts, text)) in filtered_tl.into_iter().enumerate() {
            let jump_to = ts;
            timeline = timeline.child(
                div()
                    .id(("dm-tl", idx))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(text_secondary)
                    .hover(move |s| s.bg(hover_bg).text_color(text_primary))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::SeekAbsolute(jump_to), cx);
                    }))
                    .child(format!("[{}] {}", format_time_secs(ts), text)),
            );
        }
    }

    let kw_placeholder = if kw_draft.is_empty() {
        if kw_active {
            "输入屏蔽词按 Enter…".to_string()
        } else {
            "+ 添加屏蔽词…".to_string()
        }
    } else {
        format!("{kw_draft}▏")
    };
    let search_placeholder = if search_raw.is_empty() {
        if search_active {
            "搜索弹幕…".to_string()
        } else {
            "搜索弹幕时间轴…".to_string()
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
        // Header row: enable toggle + load local danmaku
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text_pill(
                        "dm-toggle-enabled",
                        if cfg.enabled {
                            "弹幕：开 (D)"
                        } else {
                            "弹幕：关 (D)"
                        },
                        cfg.enabled,
                        accent,
                        text_secondary,
                        selected_bg,
                        hover_bg,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch_command(
                            PlayerCommand::UpdateDanmakuSettings(toggle_enabled.clone()),
                            cx,
                        );
                    })),
                )
                .child(
                    text_pill(
                        "dm-load-btn",
                        "加载弹幕",
                        false,
                        accent,
                        text_primary,
                        selected_bg,
                        hover_bg,
                    )
                    .bg(card_bg)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.dispatch_command(PlayerCommand::LoadDanmakuDialog, cx);
                    })),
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
        // Compact collapsible parameter group (Option A: prioritizes timeline height)
        .child(
            section_card(card_bg, border)
                .child(
                    div()
                        .id("dm-params-toggle")
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_danmaku_params_expanded(cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(svg_icon(IconKind::Sliders, 12.0, accent))
                                .child("样式与屏蔽参数"),
                        )
                        .child(svg_icon(
                            if params_expanded {
                                IconKind::ChevronDown
                            } else {
                                IconKind::ChevronRight
                            },
                            12.0,
                            text_secondary,
                        )),
                )
                .when(params_expanded, |card| {
                    card.child(div().text_xs().text_color(text_secondary).child("不透明度"))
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
                                    text_pill(
                                        "dm-anti-overlap",
                                        "防重叠",
                                        cfg.anti_overlap,
                                        accent,
                                        text_secondary,
                                        selected_bg,
                                        hover_bg,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::UpdateDanmakuSettings(
                                                    anti_overlap.clone(),
                                                ),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    text_pill(
                                        "dm-blk-scroll",
                                        "蔽滚动",
                                        cfg.block_scroll,
                                        accent,
                                        text_secondary,
                                        selected_bg,
                                        hover_bg,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::UpdateDanmakuSettings(
                                                    block_scroll.clone(),
                                                ),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    text_pill(
                                        "dm-blk-top",
                                        "蔽顶部",
                                        cfg.block_top,
                                        accent,
                                        text_secondary,
                                        selected_bg,
                                        hover_bg,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::UpdateDanmakuSettings(
                                                    block_top.clone(),
                                                ),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    text_pill(
                                        "dm-blk-bot",
                                        "蔽底部",
                                        cfg.block_bottom,
                                        accent,
                                        text_secondary,
                                        selected_bg,
                                        hover_bg,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::UpdateDanmakuSettings(
                                                    block_bottom.clone(),
                                                ),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    text_pill(
                                        "dm-blk-col",
                                        "蔽彩色",
                                        cfg.block_color,
                                        accent,
                                        text_secondary,
                                        selected_bg,
                                        hover_bg,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::UpdateDanmakuSettings(
                                                    block_color.clone(),
                                                ),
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
                                .rounded(px(RadiusTokens::SM))
                                .bg(input_bg)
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
                                    v.set_active_text_input(
                                        Some(TextInputTarget::DanmakuKeyword),
                                        cx,
                                    );
                                }))
                                .child(kw_placeholder),
                        )
                        .when(!cfg.keyword_filters.is_empty(), |col| col.child(kw_chips))
                }),
        )
        // Timeline search + full scroll area
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("dm-search-box")
                        .flex_1()
                        .px_2()
                        .py(px(5.0))
                        .rounded(px(RadiusTokens::SM))
                        .bg(input_bg)
                        .border_1()
                        .border_color(if search_active { accent } else { border })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_xs()
                        .text_color(if search_raw.is_empty() {
                            text_secondary
                        } else {
                            text_primary
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.set_active_text_input(Some(TextInputTarget::DanmakuSearch), cx);
                        }))
                        .child(svg_icon(IconKind::Search, 12.0, text_secondary))
                        .child(search_placeholder),
                )
                .when(!search_raw.is_empty(), |row| {
                    row.child(
                        div()
                            .id("dm-search-clear")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(RadiusTokens::SM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.clear_danmaku_search(cx);
                            }))
                            .child(svg_icon(IconKind::Close, 12.0, text_secondary)),
                    )
                }),
        )
        .child(timeline)
}

#[allow(clippy::too_many_arguments)]
fn render_enhance_tab(
    view: &PlayerShellView,
    cx: &mut Context<PlayerShellView>,
    drawer_visible: bool,
    vp_w: f32,
    text_primary: Rgba,
    text_secondary: Rgba,
    accent: Rgba,
    selected_bg: Rgba,
    hover_bg: Rgba,
    card_bg: Rgba,
    track_bg: Rgba,
    border: Rgba,
    warn_color: Rgba,
) -> impl IntoElement {
    let theme = ThemeTokens::for_mode(view.theme_mode());
    let enh = view.enhance_state();
    let dst = view.last_video_px();
    let ok_color = if drawer_visible {
        rgba(0x81D7_AFFF)
    } else {
        rgba(theme.state_done)
    };
    let work_color = if drawer_visible {
        rgba(0x80C6_EDFF)
    } else {
        rgba(theme.state_working)
    };
    let err_color = if drawer_visible {
        rgba(0xF496_A6FF)
    } else {
        rgba(theme.state_error)
    };

    let (scale_hint, dot_color) = match &enh.upscaler_state {
        UpscalerLoadState::Off => ("原生渲染（无超分 Pass）".to_string(), text_secondary),
        UpscalerLoadState::MissingFiles(files) => {
            let first = files.first().map(String::as_str).unwrap_or("*.glsl");
            (format!("缺少着色器：{first}"), warn_color)
        }
        UpscalerLoadState::LoadFailed(err) => (format!("加载失败：{err}"), err_color),
        UpscalerLoadState::Loaded => {
            if !enh.upscaler.requires_upscale_threshold() {
                ("已加载自定义着色器".to_string(), ok_color)
            } else if let Some((sw, sh)) = enh.video_src_size {
                let min_r = enh.upscaler.min_scale_ratio();
                let ratio = (f64::from(dst[0]) / f64::from(sw.max(1)))
                    .min(f64::from(dst[1]) / f64::from(sh.max(1)));
                if enh.upscaler.is_upscale_pass_active(sw, sh, dst[0], dst[1]) {
                    (
                        format!("满足放大条件（{ratio:.2}× > {min_r:.1}×）"),
                        ok_color,
                    )
                } else {
                    (format!("等待放大（{ratio:.2}× ≤ {min_r:.1}×）"), work_color)
                }
            } else {
                ("待播放后判定缩放倍率".to_string(), work_color)
            }
        }
    };

    let mut up_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in [
        ("enh-up-none", "原生", UpscalerPreset::None),
        ("enh-up-a4km", "动画轻度", UpscalerPreset::AnimeLight),
        ("enh-up-a4kul", "动画高清", UpscalerPreset::AnimeHigh),
        ("enh-up-artcnn", "ArtCNN", UpscalerPreset::ArtCnn),
        ("enh-up-cunny", "CuNNy", UpscalerPreset::CuNny),
        ("enh-up-fsrcnnx", "FSRCNNX", UpscalerPreset::Fsrcnnx),
    ] {
        let active = enh.upscaler == preset;
        let chosen = preset.clone();
        up_row = up_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetUpscaler(chosen.clone()), cx);
            })),
        );
    }

    let mut int_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in [
        ("enh-int-off", "关闭", InterpolationPreset::Off),
        ("enh-int-film", "电影", InterpolationPreset::Film),
        ("enh-int-anime", "动画", InterpolationPreset::Anime),
        ("enh-int-lin", "柔和线性", InterpolationPreset::SmoothLinear),
    ] {
        let active = enh.interpolation == preset;
        int_row = int_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetInterpolation(preset), cx);
            })),
        );
    }

    let mut hdr_row = div().flex().flex_wrap().gap_1();
    for (id, label, preset) in [
        ("enh-hdr-bt", "自动", HdrToneMappingPreset::AutoBt2390),
        ("enh-hdr-sp", "spline", HdrToneMappingPreset::Spline),
        ("enh-hdr-ha", "hable", HdrToneMappingPreset::Hable),
        ("enh-hdr-cl", "clip", HdrToneMappingPreset::Clip),
    ] {
        let active = enh.hdr == preset;
        hdr_row = hdr_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetHdrToneMapping(preset), cx);
            })),
        );
    }

    let mut gpu_row = div().flex().items_center().gap_1();
    for (id, label, pref) in [
        ("enh-gpu-auto", "自动", GpuPreference::Auto),
        ("enh-gpu-dgpu", "独显", GpuPreference::Discrete),
        ("enh-gpu-igpu", "核显", GpuPreference::Integrated),
    ] {
        let active = enh.gpu_preference == pref;
        gpu_row = gpu_row.child(
            text_pill(
                id,
                label,
                active,
                accent,
                text_secondary,
                selected_bg,
                hover_bg,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.dispatch_command(PlayerCommand::SetGpuPreference(pref), cx);
            })),
        );
    }

    // Sidebar right-anchored: left = vp_w - 300; padding = 12; card padding = 10; label col = 40
    let sidebar_left = vp_w - LayoutTokens::SIDEBAR_W;
    let eq_origin_x = sidebar_left + 12.0 + 10.0 + 44.0;
    let eq_track_w = (LayoutTokens::SIDEBAR_W - 24.0 - 20.0 - 44.0 - 32.0).max(80.0);
    let b = enh.brightness;
    let co = enh.contrast;
    let sa = enh.saturation;
    let ga = enh.gamma;

    let eq_row = |id: &'static str,
                  label: &'static str,
                  val: i32,
                  field: u8,
                  cx: &mut Context<PlayerShellView>| {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_xs()
            .child(div().w(px(38.0)).text_color(text_secondary).child(label))
            .child(anchored_slider(
                id,
                val as f32,
                -50.0,
                50.0,
                eq_origin_x,
                eq_track_w,
                track_bg,
                accent,
                move |v, raw, cx| {
                    let nv = raw.round() as i32;
                    let cmd = match field {
                        0 => PlayerCommand::SetColorEq(nv, co, sa, ga),
                        1 => PlayerCommand::SetColorEq(b, nv, sa, ga),
                        2 => PlayerCommand::SetColorEq(b, co, nv, ga),
                        _ => PlayerCommand::SetColorEq(b, co, sa, nv),
                    };
                    v.dispatch_command(cmd, cx);
                },
                cx,
            ))
            .child(
                div()
                    .w(px(26.0))
                    .text_color(text_primary)
                    .child(format!("{val:+}")),
            )
    };

    let skip_summary = format!(
        "片头 {} · 片尾 {}",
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
            section_card(card_bg, border)
                .child(
                    div()
                        .text_xs()
                        .text_color(text_primary)
                        .child("超分预设（2× 互斥）"),
                )
                .child(up_row)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .text_color(text_secondary)
                        .child(status_dot(dot_color))
                        .child(scale_hint),
                ),
        )
        .child(
            section_card(card_bg, border)
                .child(
                    div()
                        .text_xs()
                        .text_color(text_primary)
                        .child("插帧与帧同步"),
                )
                .child(int_row)
                .child(
                    div()
                        .pt_1()
                        .border_t_1()
                        .border_color(border)
                        .text_xs()
                        .text_color(text_primary)
                        .child("HDR 色调映射"),
                )
                .child(hdr_row),
        )
        .child(
            section_card(card_bg, border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(div().text_color(text_primary).child("画面调色"))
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
                .child(eq_row("eq-bright", "亮度", b, 0, cx))
                .child(eq_row("eq-contrast", "对比度", co, 1, cx))
                .child(eq_row("eq-sat", "饱和度", sa, 2, cx))
                .child(eq_row("eq-gamma", "伽马", ga, 3, cx)),
        )
        .child(
            section_card(card_bg, border)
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
                            text_pill(
                                "enh-mark-intro",
                                "设片头结束",
                                false,
                                accent,
                                text_secondary,
                                selected_bg,
                                hover_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::MarkIntroEnd, cx);
                            })),
                        )
                        .child(
                            text_pill(
                                "enh-mark-outro",
                                "设片尾开始",
                                false,
                                accent,
                                text_secondary,
                                selected_bg,
                                hover_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::MarkOutroStart, cx);
                            })),
                        )
                        .child(
                            text_pill(
                                "enh-clear-skip",
                                "清除",
                                false,
                                accent,
                                text_secondary,
                                selected_bg,
                                hover_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ClearSkipMarkers, cx);
                            })),
                        )
                        .child(
                            text_pill(
                                "enh-auto-skip",
                                "自动跳过",
                                enh.auto_skip,
                                accent,
                                text_secondary,
                                selected_bg,
                                hover_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleAutoSkip, cx);
                            })),
                        )
                        .child(
                            text_pill(
                                "enh-remember-video",
                                "记住单视频偏好",
                                enh.remember_per_video_prefs,
                                accent,
                                text_secondary,
                                selected_bg,
                                hover_bg,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.dispatch_command(PlayerCommand::ToggleRememberPerVideo, cx);
                            })),
                        ),
                ),
        )
        .when_some(enh.cross_adapter_warning.clone(), |col, msg| {
            col.child(
                section_card(card_bg, warn_color)
                    .child(div().text_xs().text_color(warn_color).child(msg)),
            )
        })
        .when_some(enh.config_warning.clone(), |col, msg| {
            col.child(
                section_card(card_bg, warn_color)
                    .child(div().text_xs().text_color(warn_color).child(msg)),
            )
        })
        .child(
            section_card(card_bg, border)
                .child(
                    div()
                        .id("enh-stats-toggle")
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(text_primary)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.toggle_stats_card(cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(svg_icon(IconKind::Info, 12.0, accent))
                                .child("GPU 与渲染状态卡 (Ctrl+I)"),
                        )
                        .child(svg_icon(
                            if enh.stats_expanded {
                                IconKind::ChevronDown
                            } else {
                                IconKind::ChevronRight
                            },
                            12.0,
                            text_secondary,
                        )),
                )
                .when(enh.stats_expanded, |card| {
                    let snap = view.snapshot();
                    card.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .text_xs()
                            .text_color(text_secondary)
                            .child(format!("GPU：{}", view.adapter_name()))
                            .child(format!("LUID：{}", enh.adapter_luid))
                            .child(format!(
                                "硬解：{} · 帧率：{:.1}",
                                snap.hwdec.as_deref().unwrap_or("none"),
                                enh.est_vf_fps.unwrap_or(0.0),
                            ))
                            .child(format!(
                                "掉帧：{} · 延迟：{}",
                                enh.frame_drops, enh.vo_delayed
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
