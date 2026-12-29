//! Pure GPUI single-page player shell orchestrating simplified 3-mode [`ViewState`],
//! unified bottom bar (`Classic` default / `Capsule` optional, 44px danmaku bar removed),
//! three right-hand sidebars, interactive mpv-style context menu, lightweight settings modal,
//! PotPlayer 220ms left-click play/pause, full-overlay `blur_rects`, Bilibili shortcuts,
//! 2.5s HUD auto-hide, drag-to-seek, async thumbnail backfill, decoupled hold-2x timer +
//! focus-loss cancel, and `gpui_renderer_d3d11::video_layer`.

use crate::bottom_bar::{
    bar_height_for, bottom_bar_rect_logical, hover_thumb_rect_logical, osd_toast_rect_logical,
    popover_rect_logical, render_active_popover, render_bottom_controls,
    render_hover_thumb_preview, render_osd_toast, render_skip_capsule, skip_capsule_rect_logical,
};
use crate::context_menu::{
    CONTEXT_MENU_WIDTH_PX, ContextSubmenu, clamp_menu_origin, render_context_menu,
    root_menu_height_px, submenu_rect_logical,
};
use crate::icons::{IconKind, svg_icon};
use crate::settings_modal::{render_settings_modal, settings_modal_rect_logical};
use crate::sidebar::render_sidebar;
use crate::state::{
    ContinueWatchingHint, DanmakuUiState, EnhanceUiState, EpisodeEntry, TrackState,
};
use crate::tokens::{GlassTokens, LayoutTokens, RadiusTokens, ThemeMode, ThemeTokens};
use crate::top_bar::render_top_bar;
use gpui::{
    Context, ExternalPaths, FocusHandle, Image, ImageFormat, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollHandle, Subscription, Window, div,
    prelude::*, px, rgba,
};
use gpui_renderer_d3d11::video_layer::{
    self, AcquireFrameFn, GlassBlurRect, OnPresentedFn, VideoFrameState,
};
use loom_player_core::danmaku::DanmakuSettings;
use loom_player_core::playback::{
    ClickDisambiguator, DEFAULT_SEEK_STEP_SECS, HOLD_SPEED_THRESHOLD, HoldSpeedAction,
    HoldSpeedController, HudAutoHide, PlaybackSnapshot, SINGLE_CLICK_PAUSE_DELAY, clamp_speed,
    format_time_secs,
};
use loom_player_core::presets::{
    GpuPreference, HdrToneMappingPreset, InterpolationPreset, UpscalerPreset,
};
use loom_player_core::settings::{ControlBarStyle, MaterialStyle, clamp_background_opacity};
use loom_player_core::view_state::{EscAction, SidebarTab, ViewState};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const TOP_BAR_HEIGHT_PX: f32 = LayoutTokens::TOP_BAR_H;
pub const SIDEBAR_WIDTH_PX: f32 = LayoutTokens::SIDEBAR_W;
const OSD_TOAST_DURATION: Duration = Duration::from_millis(1800);
const DRAG_SEEK_THROTTLE: Duration = Duration::from_millis(65);
const THUMB_BUCKET_SECS: u64 = 2;

pub type OnVideoResizeFn = Arc<dyn Fn(u32, u32) + Send + Sync>;
pub type OnRequestThumbnailFn = Arc<dyn Fn(f64) -> Option<Arc<Vec<u8>>> + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerCommand {
    TogglePause,
    SeekRelative(f64),
    SeekAbsolute(f64),
    SetSpeed(f64),
    AdjustVolume(f64),
    SetVolume(f64),
    ToggleMute,
    FrameStep,
    FrameBackStep,
    Screenshot,
    SetMiniOnTop(bool),
    OpenVideoDialog,
    OpenFolderDialog,
    DropPaths(Vec<PathBuf>),
    PlayEpisode(PathBuf),
    NextEpisode,
    PrevEpisode,
    ToggleAutoNext,
    ToggleRememberPerVideo,
    LoadDanmakuDialog,
    UpdateDanmakuSettings(DanmakuSettings),
    SetPrimarySub(Option<i64>),
    SetSecondarySub(Option<i64>),
    AddSubtitleDialog,
    AdjustSubDelay(f64),
    SetAudioTrack(Option<i64>),
    SetUpscaler(UpscalerPreset),
    SetInterpolation(InterpolationPreset),
    SetHdrToneMapping(HdrToneMappingPreset),
    SetColorEq(i32, i32, i32, i32),
    MarkIntroEnd,
    MarkOutroStart,
    ClearSkipMarkers,
    SkipIntroNow,
    SkipOutroNow,
    ToggleAutoSkip,
    SetGpuPreference(GpuPreference),
    SetTheme(ThemeMode),
    SetMaterialStyle(MaterialStyle),
    SetBackgroundOpacity(f32),
    SetControlBarStyle(ControlBarStyle),
    SetLeftClickPause(bool),
    SetDoubleClickFullscreen(bool),
    SetReducedMotion(bool),
    SetScreenshotEnabled(bool),
    ContinueWatching(PathBuf, f64),
    Quit,
}

pub type OnCommandFn = Arc<dyn Fn(PlayerCommand) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivePopover {
    #[default]
    None,
    Speed,
    Volume,
    Subtitle,
    Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputTarget {
    PlaylistFilter,
    DanmakuKeyword,
    DanmakuSearch,
}

pub struct PlayerShellConfig {
    pub hwnd_raw: isize,
    pub media_title: String,
    pub adapter_name: String,
    pub adapter_luid: String,
    pub initial_view_state: ViewState,
    pub theme_mode: ThemeMode,
    pub material_style: MaterialStyle,
    pub background_opacity: f32,
    pub control_bar_style: ControlBarStyle,
    pub blur_enabled: bool,
    pub screenshot_enabled: bool,
    pub left_click_pause: bool,
    pub double_click_fullscreen: bool,
    pub reduced_motion: bool,
    pub initial_toast: Option<String>,
    pub continue_watching: Option<ContinueWatchingHint>,
    pub acquire_frame: AcquireFrameFn,
    pub on_presented: Option<OnPresentedFn>,
    pub on_video_resize: Option<OnVideoResizeFn>,
    pub on_command: Option<OnCommandFn>,
    pub on_request_thumbnail: Option<OnRequestThumbnailFn>,
}

pub struct PlayerShellView {
    focus_handle: FocusHandle,
    _activation_sub: Subscription,
    _blur_sub: Subscription,
    hwnd_raw: isize,
    media_title: String,
    adapter_name: String,
    view_state: ViewState,
    theme_mode: ThemeMode,
    material_style: MaterialStyle,
    background_opacity: f32,
    control_bar_style: ControlBarStyle,
    blur_enabled: bool,
    screenshot_enabled: bool,
    left_click_pause: bool,
    double_click_fullscreen: bool,
    reduced_motion: bool,
    snapshot: PlaybackSnapshot,
    tracks: TrackState,
    danmaku: DanmakuUiState,
    enhance: EnhanceUiState,
    episodes: Vec<EpisodeEntry>,
    current_episode: Option<PathBuf>,
    playlist_reversed: bool,
    playlist_filter: String,
    playlist_scroll: ScrollHandle,
    danmaku_keyword_draft: String,
    danmaku_search: String,
    danmaku_params_expanded: bool,
    danmaku_scroll: ScrollHandle,
    enhance_scroll: ScrollHandle,
    active_text_input: Option<TextInputTarget>,
    auto_next: bool,
    continue_watching: Option<ContinueWatchingHint>,
    active_popover: ActivePopover,
    context_menu: Option<(f32, f32)>,
    context_submenu: Option<ContextSubmenu>,
    settings_modal_open: bool,
    show_remaining_time: bool,
    timeline_hovered: bool,
    is_seeking: bool,
    drag_seek_secs: Option<f64>,
    drag_seek_geom: (f32, f32, f64),
    last_drag_seek_at: Option<Instant>,
    hover_seek_preview: Option<(f32, f64, Option<Arc<Image>>)>,
    hud_auto_hide: HudAutoHide,
    hold_speed: HoldSpeedController,
    hold_speed_epoch: u64,
    click_disambig: ClickDisambiguator,
    osd_toast: Option<(String, Instant)>,
    acquire_frame: AcquireFrameFn,
    on_presented: Option<OnPresentedFn>,
    on_video_resize: Option<OnVideoResizeFn>,
    on_command: Option<OnCommandFn>,
    on_request_thumbnail: Option<OnRequestThumbnailFn>,
    last_video_px: [u32; 2],
    last_viewport_w: f32,
    last_viewport_h: f32,
    last_maximized: bool,
    draws: u64,
}

impl PlayerShellView {
    pub fn new(config: PlayerShellConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let activation_sub = cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() {
                view.cancel_transient_interactions(cx);
            }
        });
        let blur_sub = cx.on_blur(&focus_handle, window, |view, _window, cx| {
            view.cancel_transient_interactions(cx);
        });
        let enhance = EnhanceUiState {
            adapter_luid: config.adapter_luid,
            ..Default::default()
        };
        let osd_toast = config
            .initial_toast
            .map(|msg| (msg, Instant::now() + Duration::from_secs(5)));
        Self {
            focus_handle,
            _activation_sub: activation_sub,
            _blur_sub: blur_sub,
            hwnd_raw: config.hwnd_raw,
            media_title: config.media_title,
            adapter_name: config.adapter_name,
            view_state: config.initial_view_state,
            theme_mode: config.theme_mode,
            material_style: config.material_style,
            background_opacity: clamp_background_opacity(config.background_opacity),
            control_bar_style: config.control_bar_style,
            blur_enabled: config.blur_enabled,
            screenshot_enabled: config.screenshot_enabled,
            left_click_pause: config.left_click_pause,
            double_click_fullscreen: config.double_click_fullscreen,
            reduced_motion: config.reduced_motion,
            snapshot: PlaybackSnapshot::default(),
            tracks: TrackState::default(),
            danmaku: DanmakuUiState::default(),
            enhance,
            episodes: Vec::new(),
            current_episode: None,
            playlist_reversed: false,
            playlist_filter: String::new(),
            playlist_scroll: ScrollHandle::new(),
            danmaku_keyword_draft: String::new(),
            danmaku_search: String::new(),
            danmaku_params_expanded: false,
            danmaku_scroll: ScrollHandle::new(),
            enhance_scroll: ScrollHandle::new(),
            active_text_input: None,
            auto_next: true,
            continue_watching: config.continue_watching,
            active_popover: ActivePopover::None,
            context_menu: None,
            context_submenu: None,
            settings_modal_open: false,
            show_remaining_time: false,
            timeline_hovered: false,
            is_seeking: false,
            drag_seek_secs: None,
            drag_seek_geom: (16.0, 200.0, 0.0),
            last_drag_seek_at: None,
            hover_seek_preview: None,
            hud_auto_hide: HudAutoHide::default(),
            hold_speed: HoldSpeedController::default(),
            hold_speed_epoch: 0,
            click_disambig: ClickDisambiguator::default(),
            osd_toast,
            acquire_frame: config.acquire_frame,
            on_presented: config.on_presented,
            on_video_resize: config.on_video_resize,
            on_command: config.on_command,
            on_request_thumbnail: config.on_request_thumbnail,
            last_video_px: [0, 0],
            last_viewport_w: 1280.0,
            last_viewport_h: 720.0,
            last_maximized: false,
            draws: 0,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub fn media_title(&self) -> &str {
        &self.media_title
    }

    pub fn set_media_title(&mut self, title: impl Into<String>, cx: &mut Context<Self>) {
        self.media_title = title.into();
        cx.notify();
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_mode
    }

    pub fn material_style(&self) -> MaterialStyle {
        self.material_style
    }

    pub fn background_opacity(&self) -> f32 {
        self.background_opacity
    }

    pub fn control_bar_style(&self) -> ControlBarStyle {
        self.control_bar_style
    }

    pub fn blur_enabled(&self) -> bool {
        self.blur_enabled
    }

    pub fn screenshot_enabled(&self) -> bool {
        self.screenshot_enabled
    }

    pub fn left_click_pause(&self) -> bool {
        self.left_click_pause
    }

    pub fn double_click_fullscreen(&self) -> bool {
        self.double_click_fullscreen
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub fn view_state(&self) -> ViewState {
        self.view_state
    }

    pub fn snapshot(&self) -> &PlaybackSnapshot {
        &self.snapshot
    }

    pub fn displayed_position_secs(&self) -> f64 {
        self.drag_seek_secs.unwrap_or(self.snapshot.position_secs)
    }

    pub fn is_seeking(&self) -> bool {
        self.is_seeking
    }

    pub fn track_state(&self) -> &TrackState {
        &self.tracks
    }

    pub fn danmaku_state(&self) -> &DanmakuUiState {
        &self.danmaku
    }

    pub fn enhance_state(&self) -> &EnhanceUiState {
        &self.enhance
    }

    pub fn episodes(&self) -> &[EpisodeEntry] {
        &self.episodes
    }

    pub fn current_episode_path(&self) -> Option<&Path> {
        self.current_episode.as_deref()
    }

    pub fn playlist_reversed(&self) -> bool {
        self.playlist_reversed
    }

    pub fn playlist_filter(&self) -> &str {
        &self.playlist_filter
    }

    pub fn playlist_scroll(&self) -> &ScrollHandle {
        &self.playlist_scroll
    }

    pub fn danmaku_keyword_draft(&self) -> &str {
        &self.danmaku_keyword_draft
    }

    pub fn danmaku_search(&self) -> &str {
        &self.danmaku_search
    }

    pub fn danmaku_params_expanded(&self) -> bool {
        self.danmaku_params_expanded
    }

    pub fn toggle_danmaku_params_expanded(&mut self, cx: &mut Context<Self>) {
        self.danmaku_params_expanded = !self.danmaku_params_expanded;
        cx.notify();
    }

    pub fn danmaku_scroll(&self) -> &ScrollHandle {
        &self.danmaku_scroll
    }

    pub fn enhance_scroll(&self) -> &ScrollHandle {
        &self.enhance_scroll
    }

    pub fn active_text_input(&self) -> Option<TextInputTarget> {
        self.active_text_input
    }

    pub fn set_active_text_input(
        &mut self,
        target: Option<TextInputTarget>,
        cx: &mut Context<Self>,
    ) {
        self.active_text_input = target;
        cx.notify();
    }

    pub fn clear_playlist_filter(&mut self, cx: &mut Context<Self>) {
        self.playlist_filter.clear();
        if self.active_text_input == Some(TextInputTarget::PlaylistFilter) {
            self.active_text_input = None;
        }
        cx.notify();
    }

    pub fn clear_danmaku_search(&mut self, cx: &mut Context<Self>) {
        self.danmaku_search.clear();
        if self.active_text_input == Some(TextInputTarget::DanmakuSearch) {
            self.active_text_input = None;
        }
        cx.notify();
    }

    pub fn remove_danmaku_keyword(&mut self, idx: usize, cx: &mut Context<Self>) {
        let mut next = self.danmaku.settings.clone();
        if idx < next.keyword_filters.len() {
            next.keyword_filters.remove(idx);
            self.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next), cx);
        }
    }

    pub fn auto_next(&self) -> bool {
        self.auto_next
    }

    pub fn active_popover(&self) -> ActivePopover {
        self.active_popover
    }

    pub fn context_submenu(&self) -> Option<ContextSubmenu> {
        self.context_submenu
    }

    pub fn set_context_submenu(&mut self, sub: Option<ContextSubmenu>, cx: &mut Context<Self>) {
        if self.context_submenu != sub {
            self.context_submenu = sub;
            cx.notify();
        }
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.is_some() || self.context_submenu.is_some() {
            self.context_menu = None;
            self.context_submenu = None;
            cx.notify();
        }
    }

    pub fn settings_modal_open(&self) -> bool {
        self.settings_modal_open
    }

    pub fn toggle_settings_modal(&mut self, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.context_menu = None;
        self.context_submenu = None;
        self.active_popover = ActivePopover::None;
        self.settings_modal_open = !self.settings_modal_open;
        cx.notify();
    }

    pub fn close_settings_modal(&mut self, cx: &mut Context<Self>) {
        if self.settings_modal_open {
            self.settings_modal_open = false;
            cx.notify();
        }
    }

    pub fn show_remaining_time(&self) -> bool {
        self.show_remaining_time
    }

    pub fn timeline_hovered(&self) -> bool {
        self.timeline_hovered
    }

    pub fn hover_seek_preview(&self) -> Option<(f32, f64, Option<Arc<Image>>)> {
        self.hover_seek_preview.clone()
    }

    pub fn update_timeline_hover_pos(&mut self, x_px: f32, secs: f64, cx: &mut Context<Self>) {
        let img = self
            .on_request_thumbnail
            .as_ref()
            .and_then(|f| f(secs))
            .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, (*bytes).clone())));
        self.hover_seek_preview = Some((x_px, secs, img));
        self.hud_auto_hide.bump(Instant::now());
        cx.notify();
    }

    /// Backfills a newly extracted thumbnail image into an already-visible stationary hover card.
    pub fn on_thumbnail_ready(
        &mut self,
        path: &Path,
        bucket_secs: u64,
        png_bytes: Arc<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        if self.current_episode.as_deref() != Some(path) {
            return;
        }
        let Some((x_px, secs, _)) = self.hover_seek_preview else {
            return;
        };
        let hovered_bucket =
            ((secs.max(0.0).floor() as u64) / THUMB_BUCKET_SECS) * THUMB_BUCKET_SECS;
        if hovered_bucket == bucket_secs {
            let img = Arc::new(Image::from_bytes(ImageFormat::Png, (*png_bytes).clone()));
            self.hover_seek_preview = Some((x_px, secs, Some(img)));
            cx.notify();
        }
    }

    pub fn begin_seek_drag(
        &mut self,
        raw_x: f32,
        bar_left_x: f32,
        track_w: f32,
        duration_secs: f64,
        cx: &mut Context<Self>,
    ) {
        if duration_secs <= 0.0 {
            return;
        }
        self.is_seeking = true;
        self.drag_seek_geom = (bar_left_x, track_w.max(1.0), duration_secs);
        let ratio = ((raw_x - bar_left_x) / track_w.max(1.0)).clamp(0.0, 1.0);
        let secs = f64::from(ratio) * duration_secs;
        self.drag_seek_secs = Some(secs);
        self.last_drag_seek_at = Some(Instant::now());
        self.update_timeline_hover_pos(raw_x, secs, cx);
        self.dispatch_command(PlayerCommand::SeekAbsolute(secs), cx);
    }

    pub fn update_seek_drag(&mut self, raw_x: f32, cx: &mut Context<Self>) {
        if !self.is_seeking {
            return;
        }
        let (bar_left_x, track_w, duration_secs) = self.drag_seek_geom;
        if duration_secs <= 0.0 {
            return;
        }
        let ratio = ((raw_x - bar_left_x) / track_w.max(1.0)).clamp(0.0, 1.0);
        let secs = f64::from(ratio) * duration_secs;
        self.drag_seek_secs = Some(secs);
        self.update_timeline_hover_pos(raw_x, secs, cx);
        let now = Instant::now();
        if self
            .last_drag_seek_at
            .is_none_or(|t| now.saturating_duration_since(t) >= DRAG_SEEK_THROTTLE)
        {
            self.last_drag_seek_at = Some(now);
            if let Some(cb) = &self.on_command {
                cb(PlayerCommand::SeekAbsolute(secs));
            }
        }
    }

    pub fn end_seek_drag(&mut self, cx: &mut Context<Self>) {
        if !self.is_seeking {
            return;
        }
        self.is_seeking = false;
        self.last_drag_seek_at = None;
        if let Some(secs) = self.drag_seek_secs.take() {
            self.snapshot.position_secs = secs;
            self.dispatch_command(PlayerCommand::SeekAbsolute(secs), cx);
        }
        if !self.timeline_hovered {
            self.hover_seek_preview = None;
        }
        cx.notify();
    }

    fn cancel_transient_interactions(&mut self, cx: &mut Context<Self>) {
        self.hold_speed_epoch = self.hold_speed_epoch.wrapping_add(1);
        self.click_disambig.cancel();
        if let HoldSpeedAction::RestoreSpeed(spd) = self.hold_speed.cancel() {
            self.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
        }
        if self.is_seeking {
            self.end_seek_drag(cx);
        }
    }

    fn check_hold_speed_timer(&mut self, expected_epoch: u64, cx: &mut Context<Self>) {
        if self.hold_speed_epoch != expected_epoch {
            return;
        }
        if let HoldSpeedAction::EnterTempSpeed(spd) = self.hold_speed.check_hold(Instant::now()) {
            self.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
        }
    }

    pub fn last_video_px(&self) -> [u32; 2] {
        self.last_video_px
    }

    pub fn draws(&self) -> u64 {
        self.draws
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_ui_state(
        &mut self,
        next: PlaybackSnapshot,
        tracks: TrackState,
        danmaku: DanmakuUiState,
        mut enhance: EnhanceUiState,
        episodes: Vec<EpisodeEntry>,
        current_episode: Option<PathBuf>,
        auto_next: bool,
        media_title: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let mut changed = false;

        if self.osd_toast.as_ref().is_some_and(|(_, exp)| now >= *exp) {
            self.osd_toast = None;
            changed = true;
        }

        enhance.stats_expanded = self.enhance.stats_expanded;
        enhance.gpu_restart_hint = self.enhance.gpu_restart_hint || enhance.gpu_restart_hint;

        let episode_changed = self.current_episode != current_episode;
        if self.snapshot != next {
            self.snapshot = next;
            changed = true;
        }
        if self.tracks != tracks {
            self.tracks = tracks;
            changed = true;
        }
        if self.danmaku != danmaku {
            self.danmaku = danmaku;
            changed = true;
        }
        if self.enhance != enhance {
            self.enhance = enhance;
            changed = true;
        }
        if self.episodes != episodes {
            self.episodes = episodes;
            changed = true;
        }
        if episode_changed {
            self.current_episode = current_episode;
            changed = true;
            if let Some(ref cur) = self.current_episode {
                let mut indices: Vec<usize> = (0..self.episodes.len()).collect();
                if self.playlist_reversed {
                    indices.reverse();
                }
                if let Some(vis_ix) = indices.iter().position(|&i| self.episodes[i].path == *cur) {
                    self.playlist_scroll.scroll_to_item(vis_ix);
                }
            }
        }
        if self.auto_next != auto_next {
            self.auto_next = auto_next;
            changed = true;
        }
        if let Some(title) = media_title
            && self.media_title != title
        {
            self.media_title = title;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.osd_toast = Some((msg.into(), Instant::now() + OSD_TOAST_DURATION));
        cx.notify();
    }

    pub fn dispatch_command(&mut self, cmd: PlayerCommand, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        if matches!(cmd, PlayerCommand::Screenshot) && !self.screenshot_enabled {
            self.show_toast("截图功能已在设置中关闭", cx);
            return;
        }
        if let Some(cb) = &self.on_command {
            cb(cmd.clone());
        }
        match cmd {
            PlayerCommand::TogglePause => {
                self.snapshot.paused = !self.snapshot.paused;
                self.show_toast(
                    if self.snapshot.paused {
                        "已暂停"
                    } else {
                        "继续播放"
                    },
                    cx,
                );
            }
            PlayerCommand::SeekRelative(secs) => {
                let sign = if secs >= 0.0 { "+" } else { "" };
                self.show_toast(format!("跳转 {sign}{secs:.0}s"), cx);
            }
            PlayerCommand::SetSpeed(spd) => {
                self.snapshot.speed = clamp_speed(spd);
                if !self.hold_speed.is_holding_temp_speed() {
                    self.show_toast(format!("倍速 {:.2}×", self.snapshot.speed), cx);
                }
            }
            PlayerCommand::AdjustVolume(delta) => {
                self.snapshot.volume_pct =
                    loom_player_core::playback::clamp_volume(self.snapshot.volume_pct + delta);
                self.show_toast(format!("音量 {:.0}%", self.snapshot.volume_pct), cx);
            }
            PlayerCommand::SetVolume(vol) => {
                self.snapshot.volume_pct = loom_player_core::playback::clamp_volume(vol);
                cx.notify();
            }
            PlayerCommand::ToggleMute => {
                self.snapshot.muted = !self.snapshot.muted;
                self.show_toast(
                    if self.snapshot.muted {
                        "已静音"
                    } else {
                        "取消静音"
                    },
                    cx,
                );
            }
            PlayerCommand::Screenshot => self.show_toast("已保存截图", cx),
            PlayerCommand::SetGpuPreference(pref) => {
                self.enhance.gpu_preference = pref;
                self.enhance.gpu_restart_hint = true;
                self.show_toast("GPU 偏好已保存（重启生效）", cx);
            }
            PlayerCommand::SetTheme(mode) => {
                self.theme_mode = mode;
                cx.notify();
            }
            PlayerCommand::SetMaterialStyle(mat) => {
                self.material_style = mat;
                self.background_opacity = mat.default_opacity();
                self.show_toast(format!("已切换材质：{}", mat.label()), cx);
            }
            PlayerCommand::SetBackgroundOpacity(val) => {
                self.background_opacity = clamp_background_opacity(val);
                cx.notify();
            }
            PlayerCommand::SetControlBarStyle(style) => {
                self.control_bar_style = style;
                self.show_toast(format!("底栏样式：{}", style.label()), cx);
            }
            PlayerCommand::SetLeftClickPause(enabled) => {
                self.left_click_pause = enabled;
                cx.notify();
            }
            PlayerCommand::SetDoubleClickFullscreen(enabled) => {
                self.double_click_fullscreen = enabled;
                cx.notify();
            }
            PlayerCommand::SetReducedMotion(enabled) => {
                self.reduced_motion = enabled;
                cx.notify();
            }
            PlayerCommand::SetScreenshotEnabled(enabled) => {
                self.screenshot_enabled = enabled;
                self.show_toast(
                    if enabled {
                        "已启用截图功能 (S)"
                    } else {
                        "已关闭截图功能"
                    },
                    cx,
                );
            }
            PlayerCommand::SetColorEq(b, co, s, g) => {
                self.enhance.brightness = b;
                self.enhance.contrast = co;
                self.enhance.saturation = s;
                self.enhance.gamma = g;
                cx.notify();
            }
            PlayerCommand::ToggleAutoNext => {
                self.auto_next = !self.auto_next;
                cx.notify();
            }
            PlayerCommand::ToggleAutoSkip => {
                self.enhance.auto_skip = !self.enhance.auto_skip;
                cx.notify();
            }
            PlayerCommand::ToggleRememberPerVideo => {
                self.enhance.remember_per_video_prefs = !self.enhance.remember_per_video_prefs;
                cx.notify();
            }
            PlayerCommand::MarkIntroEnd => self.show_toast("已标记片头结束点", cx),
            PlayerCommand::MarkOutroStart => self.show_toast("已标记片尾开始点", cx),
            PlayerCommand::ClearSkipMarkers => self.show_toast("已清除跳过区间", cx),
            PlayerCommand::UpdateDanmakuSettings(cfg) => {
                self.danmaku.settings = cfg;
                cx.notify();
            }
            _ => cx.notify(),
        }
    }

    pub fn set_active_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        self.view_state.active_tab = tab;
        self.active_text_input = None;
        cx.notify();
    }

    pub fn open_sidebar_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.active_text_input = None;
        self.view_state.activate_tab(tab, self.last_viewport_w);
        cx.notify();
    }

    pub fn toggle_danmaku_enabled(&mut self, cx: &mut Context<Self>) {
        let mut next = self.danmaku.settings.clone();
        next.enabled = !next.enabled;
        let label = if next.enabled {
            "弹幕已开启"
        } else {
            "弹幕已关闭"
        };
        self.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next), cx);
        self.show_toast(label, cx);
    }

    pub fn toggle_playlist_reversed(&mut self, cx: &mut Context<Self>) {
        self.playlist_reversed = !self.playlist_reversed;
        cx.notify();
    }

    pub fn toggle_stats_card(&mut self, cx: &mut Context<Self>) {
        self.enhance.stats_expanded = !self.enhance.stats_expanded;
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = match self.theme_mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.dispatch_command(PlayerCommand::SetTheme(next), cx);
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.active_text_input = None;
        self.view_state.toggle_sidebar(self.last_viewport_w);
        cx.notify();
    }

    pub fn toggle_remaining_time(&mut self, cx: &mut Context<Self>) {
        self.show_remaining_time = !self.show_remaining_time;
        cx.notify();
    }

    pub fn set_timeline_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.timeline_hovered != hovered {
            self.timeline_hovered = hovered;
            if !hovered && !self.is_seeking {
                self.hover_seek_preview = None;
            }
            self.hud_auto_hide.bump(Instant::now());
            cx.notify();
        }
    }

    pub fn toggle_popover(&mut self, pop: ActivePopover, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.context_menu = None;
        self.context_submenu = None;
        self.active_popover = if self.active_popover == pop {
            ActivePopover::None
        } else {
            pop
        };
        cx.notify();
    }

    pub fn close_popover(&mut self, cx: &mut Context<Self>) {
        self.active_popover = ActivePopover::None;
        cx.notify();
    }

    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.active_text_input = None;
        self.context_menu = None;
        self.context_submenu = None;
        let was_mini = self.view_state.mini_ontop;
        self.view_state.toggle_fullscreen();
        if was_mini && !self.view_state.mini_ontop {
            self.dispatch_command(PlayerCommand::SetMiniOnTop(false), cx);
        }
        window.toggle_fullscreen();
        cx.notify();
    }

    pub fn toggle_mini_ontop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hud_auto_hide.bump(Instant::now());
        self.active_text_input = None;
        self.context_menu = None;
        self.context_submenu = None;
        let was_fs = self.view_state.fullscreen;
        self.view_state.toggle_mini_ontop();
        if was_fs && !self.view_state.fullscreen {
            window.toggle_fullscreen();
        }
        self.dispatch_command(PlayerCommand::SetMiniOnTop(self.view_state.mini_ontop), cx);
        cx.notify();
    }

    fn handle_text_input_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.active_text_input else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.active_text_input = None;
            cx.notify();
            return true;
        }
        if key == "enter" {
            if target == TextInputTarget::DanmakuKeyword {
                let trimmed = self.danmaku_keyword_draft.trim().to_string();
                if !trimmed.is_empty() {
                    let mut next = self.danmaku.settings.clone();
                    if !next.keyword_filters.iter().any(|k| k == &trimmed) {
                        next.keyword_filters.push(trimmed);
                        self.dispatch_command(PlayerCommand::UpdateDanmakuSettings(next), cx);
                    }
                }
                self.danmaku_keyword_draft.clear();
            }
            self.active_text_input = None;
            cx.notify();
            return true;
        }
        let buf = match target {
            TextInputTarget::PlaylistFilter => &mut self.playlist_filter,
            TextInputTarget::DanmakuKeyword => &mut self.danmaku_keyword_draft,
            TextInputTarget::DanmakuSearch => &mut self.danmaku_search,
        };
        if key == "backspace" {
            buf.pop();
            cx.notify();
            return true;
        }
        if !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && let Some(ch) = &event.keystroke.key_char
            && !ch.chars().any(char::is_control)
        {
            buf.push_str(ch);
            cx.notify();
            return true;
        }
        true
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        self.hud_auto_hide.bump(now);

        if self.handle_text_input_key(event, cx) {
            return;
        }

        let key = event.keystroke.key.as_str();
        let alt = event.keystroke.modifiers.alt;
        let ctrl = event.keystroke.modifiers.control;

        if ctrl && key == "q" {
            self.dispatch_command(PlayerCommand::Quit, cx);
            window.remove_window();
            return;
        }

        if ctrl && key == "i" {
            self.enhance.stats_expanded = !self.enhance.stats_expanded;
            self.open_sidebar_tab(SidebarTab::Enhance, cx);
            return;
        }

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
            "space" | "k" => self.dispatch_command(PlayerCommand::TogglePause, cx),
            "left" => {
                self.dispatch_command(PlayerCommand::SeekRelative(-DEFAULT_SEEK_STEP_SECS), cx)
            }
            "right" => {
                let first_press = !event.is_held && !self.hold_speed.is_holding_temp_speed();
                if let HoldSpeedAction::EnterTempSpeed(spd) =
                    self.hold_speed
                        .on_right_down(now, self.snapshot.speed, event.is_held)
                {
                    self.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
                } else if first_press {
                    self.hold_speed_epoch = self.hold_speed_epoch.wrapping_add(1);
                    let epoch = self.hold_speed_epoch;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(HOLD_SPEED_THRESHOLD + Duration::from_millis(5))
                            .await;
                        let _ = this.update(cx, |v, cx| v.check_hold_speed_timer(epoch, cx));
                    })
                    .detach();
                }
            }
            "up" => self.dispatch_command(PlayerCommand::AdjustVolume(5.0), cx),
            "down" => self.dispatch_command(PlayerCommand::AdjustVolume(-5.0), cx),
            "m" => self.dispatch_command(PlayerCommand::ToggleMute, cx),
            "d" => self.toggle_danmaku_enabled(cx),
            "pageup" | "[" => self.dispatch_command(PlayerCommand::PrevEpisode, cx),
            "pagedown" | "]" => self.dispatch_command(PlayerCommand::NextEpisode, cx),
            "c" => self.dispatch_command(
                PlayerCommand::SetSpeed(clamp_speed(self.snapshot.speed + 0.25)),
                cx,
            ),
            "x" => self.dispatch_command(
                PlayerCommand::SetSpeed(clamp_speed(self.snapshot.speed - 0.25)),
                cx,
            ),
            "z" => self.dispatch_command(PlayerCommand::SetSpeed(1.0), cx),
            "," => self.dispatch_command(PlayerCommand::FrameBackStep, cx),
            "." => self.dispatch_command(PlayerCommand::FrameStep, cx),
            "s" => self.dispatch_command(PlayerCommand::Screenshot, cx),
            "w" | "t" => self.toggle_sidebar(cx),
            "f" => self.toggle_fullscreen(window, cx),
            "p" => self.toggle_mini_ontop(window, cx),
            "escape" => {
                let ctx_open = self.context_menu.is_some();
                let popover_open = self.active_popover != ActivePopover::None;
                match self.view_state.consume_escape(
                    self.settings_modal_open,
                    ctx_open,
                    popover_open,
                ) {
                    EscAction::CloseModal => self.settings_modal_open = false,
                    EscAction::CloseContextMenu => {
                        self.context_menu = None;
                        self.context_submenu = None;
                    }
                    EscAction::ClosePopover => self.active_popover = ActivePopover::None,
                    EscAction::ExitFullscreen => window.toggle_fullscreen(),
                    EscAction::ExitMiniOnTop => {
                        self.dispatch_command(PlayerCommand::SetMiniOnTop(false), cx);
                    }
                    _ => {}
                }
                cx.notify();
            }
            _ => {}
        }
    }

    fn handle_key_up(&mut self, event: &KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "right" {
            self.hold_speed_epoch = self.hold_speed_epoch.wrapping_add(1);
            match self.hold_speed.on_right_up() {
                HoldSpeedAction::RestoreSpeed(spd) => {
                    self.dispatch_command(PlayerCommand::SetSpeed(spd), cx);
                }
                HoldSpeedAction::SeekForward(secs) => {
                    self.dispatch_command(PlayerCommand::SeekRelative(secs), cx);
                }
                _ => {}
            }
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
        let now = Instant::now();
        let vp = window.viewport_size();
        let scale = window.scale_factor();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);
        self.last_viewport_w = vp_w;
        self.last_viewport_h = vp_h;
        let is_max = window.is_maximized();
        if is_max != self.last_maximized {
            self.last_maximized = is_max;
            // Re-sync DWM corner preference on maximize/restore via window command hook if needed.
        }
        let vw_px = (vp_w * scale).max(2.0);
        let vh_px = (vp_h * scale).max(2.0);

        let glass_hud = self.view_state.uses_video_glass_hud();
        let sidebar_docked = self.view_state.is_sidebar_docked(vp_w);
        let drawer_visible = !sidebar_docked && self.view_state.drawer_open;
        let pinned_hud = drawer_visible
            || self.active_popover != ActivePopover::None
            || self.context_menu.is_some()
            || self.settings_modal_open
            || self.timeline_hovered
            || self.is_seeking;
        let hud_visible =
            self.hud_auto_hide
                .is_hud_visible(now, glass_hud, self.snapshot.paused, pinned_hud);

        let is_capsule = self.control_bar_style == ControlBarStyle::Capsule;
        let (vx, vy, vw, vh) = if glass_hud {
            (0.0, 0.0, vw_px, vh_px)
        } else {
            let top = TOP_BAR_HEIGHT_PX * scale;
            let side = if sidebar_docked {
                SIDEBAR_WIDTH_PX * scale
            } else {
                0.0
            };
            let bottom = if is_capsule {
                0.0
            } else {
                bar_height_for(self.control_bar_style) * scale
            };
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

        let avail_w = if glass_hud {
            vp_w.max(120.0)
        } else if sidebar_docked {
            (vp_w - SIDEBAR_WIDTH_PX).max(120.0)
        } else {
            vp_w.max(120.0)
        };

        let osd_text = if self.hold_speed.is_holding_temp_speed() {
            Some("» 2.0× 临时倍速".to_string())
        } else if self.enhance.shader_compiling {
            Some("正在首次编译着色器（完成后自动写入缓存）…".to_string())
        } else {
            self.osd_toast
                .as_ref()
                .filter(|(_, exp)| now < *exp)
                .map(|(msg, _)| msg.clone())
        };

        let (tint_bar, tint_panel, mat_border, mat_params) =
            GlassTokens::material_spec(self.material_style, self.background_opacity);
        let (cap_left, cap_w, cap_bottom, bar_h) =
            bottom_bar_rect_logical(self.control_bar_style, avail_w);

        // Register ALL visible floating surfaces in `blur_rects` (E4 locked decision).
        // When `hud_visible == false` (2.5s auto-hide), `blur_rects` is strictly empty (0 GPU cost).
        let mut blur_rects = Vec::new();
        if self.blur_enabled && hud_visible {
            if glass_hud {
                blur_rects.push(GlassBlurRect {
                    rect: [0.0, 0.0, vw_px, TOP_BAR_HEIGHT_PX * scale],
                    radius: 0.0,
                    tint: tint_bar,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if glass_hud || is_capsule {
                blur_rects.push(GlassBlurRect {
                    rect: [
                        cap_left * scale,
                        vh_px - (cap_bottom + bar_h) * scale,
                        cap_w.max(2.0) * scale,
                        bar_h * scale,
                    ],
                    radius: if is_capsule {
                        RadiusTokens::CAPSULE * scale
                    } else {
                        0.0
                    },
                    tint: tint_bar,
                    border: mat_border,
                    material_params: mat_params,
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
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if let Some((lx, ty, w, h)) = hover_thumb_rect_logical(self, avail_w, vp_h) {
                blur_rects.push(GlassBlurRect {
                    rect: [lx * scale, ty * scale, w * scale, h * scale],
                    radius: 8.0 * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if let Some((lx, ty, w, h, _)) = skip_capsule_rect_logical(self, avail_w, vp_h) {
                blur_rects.push(GlassBlurRect {
                    rect: [lx * scale, ty * scale, w * scale, h * scale],
                    radius: 15.0 * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if let Some((lx, ty, w, h)) = popover_rect_logical(self, avail_w, vp_h) {
                blur_rects.push(GlassBlurRect {
                    rect: [lx * scale, ty * scale, w * scale, h * scale],
                    radius: RadiusTokens::LG * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if let Some((mx, my)) = self.context_menu {
                let (cx0, cy0) = clamp_menu_origin(mx, my, vp_w, vp_h);
                blur_rects.push(GlassBlurRect {
                    rect: [
                        cx0 * scale,
                        cy0 * scale,
                        CONTEXT_MENU_WIDTH_PX * scale,
                        root_menu_height_px() * scale,
                    ],
                    radius: RadiusTokens::MENU * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
                if let Some(sub) = self.context_submenu {
                    let (sx, sy, sw, sh) = submenu_rect_logical(self, cx0, cy0, sub, vp_w, vp_h);
                    blur_rects.push(GlassBlurRect {
                        rect: [sx * scale, sy * scale, sw * scale, sh * scale],
                        radius: RadiusTokens::MENU * scale,
                        tint: tint_panel,
                        border: mat_border,
                        material_params: mat_params,
                    });
                }
            }
            if let Some(ref msg) = osd_text {
                let (tx, ty, tw, th) = osd_toast_rect_logical(msg, avail_w);
                blur_rects.push(GlassBlurRect {
                    rect: [tx * scale, ty * scale, tw * scale, th * scale],
                    radius: 15.0 * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
                });
            }
            if self.settings_modal_open {
                let (mx, my, mw, mh) = settings_modal_rect_logical(vp_w, vp_h);
                blur_rects.push(GlassBlurRect {
                    rect: [mx * scale, my * scale, mw * scale, mh * scale],
                    radius: RadiusTokens::MENU * scale,
                    tint: tint_panel,
                    border: mat_border,
                    material_params: mat_params,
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
        let canvas_bottom = if glass_hud || is_capsule {
            0.0
        } else {
            bar_height_for(self.control_bar_style)
        };
        let empty_bg = ThemeTokens::chrome_bg(
            self.theme_mode,
            self.material_style,
            self.background_opacity,
        );
        let continue_hint = self.continue_watching.clone();
        let ctx_menu_origin = self
            .context_menu
            .map(|(x, y)| clamp_menu_origin(x, y, vp_w, vp_h));

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(Self::handle_key_up))
            .on_drop(cx.listener(|v, paths: &ExternalPaths, _, cx| {
                let list: Vec<PathBuf> = paths.paths().to_vec();
                if !list.is_empty() {
                    v.dispatch_command(PlayerCommand::DropPaths(list), cx);
                }
            }))
            .on_mouse_move(cx.listener(|v, ev: &MouseMoveEvent, _, cx| {
                v.hud_auto_hide.bump(Instant::now());
                if v.is_seeking {
                    v.update_seek_drag(f32::from(ev.position.x), cx);
                } else if v.view_state.uses_video_glass_hud() {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _: &MouseUpEvent, _, cx| {
                    if v.is_seeking {
                        v.end_seek_drag(cx);
                    }
                }),
            )
            .size_full()
            .relative()
            .child(
                div()
                    .id("video-canvas-surface")
                    .absolute()
                    .top(px(if glass_hud { 0.0 } else { TOP_BAR_HEIGHT_PX }))
                    .left_0()
                    .right(px(if sidebar_docked {
                        SIDEBAR_WIDTH_PX
                    } else {
                        0.0
                    }))
                    .bottom(px(canvas_bottom))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|v, ev: &MouseDownEvent, _, cx| {
                            v.hud_auto_hide.bump(Instant::now());
                            v.click_disambig.cancel();
                            v.active_text_input = None;
                            v.active_popover = ActivePopover::None;
                            v.context_menu =
                                Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                            v.context_submenu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, ev: &MouseDownEvent, window, cx| {
                            v.hud_auto_hide.bump(Instant::now());
                            let dismissed_overlay = v.active_text_input.is_some()
                                || v.context_menu.is_some()
                                || v.active_popover != ActivePopover::None;
                            v.active_text_input = None;
                            v.context_menu = None;
                            v.context_submenu = None;
                            if v.active_popover != ActivePopover::None {
                                v.active_popover = ActivePopover::None;
                            }
                            if dismissed_overlay {
                                v.click_disambig.cancel();
                                cx.notify();
                                return;
                            }
                            if ev.click_count >= 2 {
                                v.click_disambig.cancel();
                                if v.double_click_fullscreen {
                                    v.toggle_fullscreen(window, cx);
                                } else if v.snapshot.has_media {
                                    v.dispatch_command(PlayerCommand::TogglePause, cx);
                                }
                                return;
                            }
                            if v.left_click_pause && v.snapshot.has_media {
                                let epoch = v.click_disambig.schedule_single();
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(SINGLE_CLICK_PAUSE_DELAY)
                                        .await;
                                    let _ = this.update(cx, |view, cx| {
                                        if view.click_disambig.fire_if_matching(epoch) {
                                            view.dispatch_command(PlayerCommand::TogglePause, cx);
                                        }
                                    });
                                })
                                .detach();
                            }
                            cx.notify();
                        }),
                    )
                    .when(!self.snapshot.has_media, |canvas| {
                        canvas
                            .bg(rgba(empty_bg))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .child(
                                div()
                                    .px(px(32.0))
                                    .py(px(28.0))
                                    .rounded(px(16.0))
                                    .bg(rgba(theme.bg_chip))
                                    .border_1()
                                    .border_color(rgba(theme.border_subtle))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .w(px(44.0))
                                            .h(px(44.0))
                                            .rounded(px(12.0))
                                            .bg(rgba(theme.accent_selected))
                                            .border_1()
                                            .border_color(rgba(theme.border_active))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(svg_icon(
                                                IconKind::Play,
                                                20.0,
                                                rgba(theme.accent_primary),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .text_color(rgba(theme.text_primary))
                                            .child("Loomplay"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgba(theme.text_secondary))
                                            .child("拖放视频 / 文件夹 / 字幕 / 弹幕到此处"),
                                    )
                                    .child(
                                        div()
                                            .mt_1()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .id("empty-open-video")
                                                    .px_4()
                                                    .py(px(7.0))
                                                    .rounded(px(8.0))
                                                    .bg(rgba(theme.accent_selected))
                                                    .border_1()
                                                    .border_color(rgba(theme.border_active))
                                                    .cursor_pointer()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .text_xs()
                                                    .text_color(rgba(theme.text_primary))
                                                    .hover(move |s| {
                                                        s.bg(rgba(theme.bg_control_hover))
                                                    })
                                                    .on_click(cx.listener(|v, _, _, cx| {
                                                        v.dispatch_command(
                                                            PlayerCommand::OpenVideoDialog,
                                                            cx,
                                                        );
                                                    }))
                                                    .child(svg_icon(
                                                        IconKind::Play,
                                                        12.0,
                                                        rgba(theme.accent_primary),
                                                    ))
                                                    .child("打开视频"),
                                            )
                                            .child(
                                                div()
                                                    .id("empty-open-folder")
                                                    .px_4()
                                                    .py(px(7.0))
                                                    .rounded(px(8.0))
                                                    .bg(rgba(theme.bg_surface))
                                                    .border_1()
                                                    .border_color(rgba(theme.border_subtle))
                                                    .cursor_pointer()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .text_xs()
                                                    .text_color(rgba(theme.text_primary))
                                                    .hover(move |s| {
                                                        s.bg(rgba(theme.bg_control_hover))
                                                    })
                                                    .on_click(cx.listener(|v, _, _, cx| {
                                                        v.dispatch_command(
                                                            PlayerCommand::OpenFolderDialog,
                                                            cx,
                                                        );
                                                    }))
                                                    .child(svg_icon(
                                                        IconKind::Folder,
                                                        12.0,
                                                        rgba(theme.text_secondary),
                                                    ))
                                                    .child("打开文件夹"),
                                            ),
                                    ),
                            )
                            .when_some(continue_hint, |c, hint| {
                                let p = hint.path.clone();
                                let pos = hint.position_secs;
                                c.child(
                                    div()
                                        .id("empty-continue-watching")
                                        .px_3()
                                        .py(px(5.0))
                                        .rounded(px(14.0))
                                        .bg(rgba(theme.bg_chip))
                                        .border_1()
                                        .border_color(rgba(theme.border_subtle))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(rgba(theme.accent_primary))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.dispatch_command(
                                                PlayerCommand::ContinueWatching(p.clone(), pos),
                                                cx,
                                            );
                                        }))
                                        .child(format!(
                                            "继续观看：{} ({})",
                                            hint.display_name,
                                            format_time_secs(pos)
                                        )),
                                )
                            })
                    }),
            )
            .when(hud_visible, |root| {
                root.child(render_top_bar(self, window, cx, glass_hud, sidebar_docked))
            })
            .when(sidebar_docked || drawer_visible, |root| {
                root.child(render_sidebar(self, cx, drawer_visible, vp_w))
            })
            .when(hud_visible, |root| {
                root.child(render_bottom_controls(
                    self,
                    cx,
                    glass_hud,
                    sidebar_docked,
                    avail_w,
                ))
            })
            .when_some(
                render_hover_thumb_preview(self, avail_w, vp_h),
                |root, card| root.child(card),
            )
            .when_some(render_skip_capsule(self, cx, avail_w, vp_h), |root, cap| {
                root.child(cap)
            })
            .when_some(
                render_active_popover(self, cx, avail_w, vp_h),
                |root, pop| root.child(pop),
            )
            .when_some(ctx_menu_origin, |root, (cx0, cy0)| {
                root.child(render_context_menu(self, cx, cx0, cy0, vp_w, vp_h))
            })
            .when_some(osd_text, |root, msg| {
                root.child(render_osd_toast(self, &msg, avail_w))
            })
            .when(self.settings_modal_open, |root| {
                root.child(render_settings_modal(self, cx, vp_w, vp_h))
            })
    }
}
