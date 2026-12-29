//! Application-level playback controller coordinating `MpvEngine`, `HistoryStore`,
//! `DanmakuScheduler` (`osd-overlay`), cached same-directory playlist metadata,
//! natural EOF auto-next, per-video track restoration, and safe config persistence.

use loom_mpv::engine::{MpvEngine, UpscalerApplyOutcome};
use loom_mpv::thumbnail::ThumbnailService;
use loom_mpv::window_win32::{
    SavedWindowRect, apply_mini_ontop, pick_danmaku_file_dialog, pick_folder_dialog,
    pick_subtitle_file_dialog, pick_video_file_dialog,
};
use loom_player_core::danmaku::{
    DanmakuScheduler, DanmakuSettings, parse_ass_danmaku, parse_bilibili_xml,
};
use loom_player_core::history::{
    AutoSkipGuard, HistoryEntry, HistoryStore, SkipOutroOutcome, is_ratio_completed, path_hash_hex,
    resolve_skip_outro,
};
use loom_player_core::playback::PlaybackSnapshot;
use loom_player_core::playlist::{
    ExternalFileKind, classify_external_file, is_supported_video, scan_directory_episodes,
};
use loom_player_core::presets::UpscalerPreset;
use loom_player_core::settings::{Settings, ThemePreference};
use loom_player_ui::shell::PlayerCommand;
use loom_player_ui::state::{
    ContinueWatchingHint, DanmakuUiState, EnhanceUiState, EpisodeEntry, TrackItem, TrackState,
    UpscalerLoadState,
};
use loom_player_ui::tokens::ThemeMode;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

static SCREENSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct UiSyncBundle {
    pub snapshot: PlaybackSnapshot,
    pub tracks: TrackState,
    pub danmaku: DanmakuUiState,
    pub enhance: EnhanceUiState,
    pub episodes: Vec<EpisodeEntry>,
    pub current_episode: Option<PathBuf>,
    pub auto_next: bool,
    pub media_title: Option<String>,
}

/// Directory-scan cached episode metadata (eliminates per-tick SHA-256 + disk stat storms).
#[derive(Debug, Clone)]
pub struct CachedEpisode {
    pub path: PathBuf,
    pub path_hash: String,
    pub display_name: String,
    pub has_external_sub: bool,
    pub has_local_danmaku: bool,
}

#[derive(Debug, Clone)]
struct PendingTrackRestore {
    path: PathBuf,
    audio_track: Option<i64>,
    primary_sub: Option<i64>,
    secondary_sub: Option<i64>,
}

pub struct PlayerController {
    pub data_root: PathBuf,
    pub shader_dirs: Vec<PathBuf>,
    pub settings_path: PathBuf,
    pub settings: Settings,
    pub settings_persist_blocked: bool,
    pub history_path: PathBuf,
    pub history: HistoryStore,
    pub history_persist_blocked: bool,
    pub thumbnails: ThumbnailService,
    pub episodes: Vec<CachedEpisode>,
    pub current_episode: Option<PathBuf>,
    pub rewatching_current: bool,
    eof_handled_for: Option<PathBuf>,
    pending_track_restore: Option<PendingTrackRestore>,
    pub auto_next: bool,
    pub auto_skip_guard: AutoSkipGuard,
    pub danmaku: DanmakuScheduler,
    pub danmaku_settings: DanmakuSettings,
    pub danmaku_source_label: Option<String>,
    danmaku_timeline_cache: Arc<Vec<(f64, String)>>,
    /// Last payload confirmed delivered (`Ok(())`) to mpv `osd-overlay`.
    pub last_danmaku_payload: Option<String>,
    pub enhance: EnhanceUiState,
    pub saved_mini_rect: Option<SavedWindowRect>,
    pub sub_delay_secs: f64,
    pub screenshot_include_subtitles: bool,
}

impl PlayerController {
    pub fn new(
        data_root: PathBuf,
        shaders_dir: PathBuf,
        adapter_luid: String,
        settings: Settings,
        settings_load_error: Option<String>,
    ) -> Self {
        let settings_path = data_root.join("settings.toml");
        let history_path = data_root.join("history.json");
        let hist_outcome = HistoryStore::load_safe(&history_path);
        let history_persist_blocked = hist_outcome.load_error.is_some();
        let settings_persist_blocked = settings_load_error.is_some();

        let config_warning = match (settings_load_error, hist_outcome.load_error) {
            (Some(_), Some(_)) => {
                Some("配置文件与历史记录解析失败，已保留原文件未覆盖".to_string())
            }
            (Some(_), None) => Some("settings.toml 解析失败，已保留原文件未覆盖".to_string()),
            (None, Some(_)) => Some("history.json 解析失败，已保留原文件未覆盖".to_string()),
            (None, None) => None,
        };

        let mut shader_dirs = vec![shaders_dir];
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let exe_shaders = dir.join("shaders");
            if !shader_dirs.contains(&exe_shaders) {
                shader_dirs.push(exe_shaders);
            }
        }

        let enhance = EnhanceUiState {
            adapter_luid,
            gpu_preference: settings.gpu_preference,
            auto_skip: settings.auto_skip_intervals,
            remember_per_video_prefs: settings.remember_per_video_prefs,
            config_warning,
            ..Default::default()
        };
        let auto_next = settings.auto_next;
        let danmaku_settings = settings.danmaku.clone();
        let screenshot_include_subtitles = settings.screenshot_include_subtitles;
        let thumbnails = ThumbnailService::new(Some(data_root.clone()));

        Self {
            data_root,
            shader_dirs,
            settings_path,
            settings,
            settings_persist_blocked,
            history_path,
            history: hist_outcome.store,
            history_persist_blocked,
            thumbnails,
            episodes: Vec::new(),
            current_episode: None,
            rewatching_current: false,
            eof_handled_for: None,
            pending_track_restore: None,
            auto_next,
            auto_skip_guard: AutoSkipGuard::default(),
            danmaku: DanmakuScheduler::default(),
            danmaku_settings,
            danmaku_source_label: None,
            danmaku_timeline_cache: Arc::new(Vec::new()),
            last_danmaku_payload: None,
            enhance,
            saved_mini_rect: None,
            sub_delay_secs: 0.0,
            screenshot_include_subtitles,
        }
    }

    pub fn persist_settings(&self) {
        if self.settings_persist_blocked {
            return;
        }
        let _ = self.settings.save_atomic(&self.settings_path);
    }

    pub fn request_thumbnail(&self, secs: f64) -> Option<Arc<Vec<u8>>> {
        let path = self.current_episode.as_ref()?;
        self.thumbnails.lookup_or_request(path, secs)
    }

    pub fn continue_watching_hint(&self) -> Option<ContinueWatchingHint> {
        self.history
            .latest_continue_watching(|p| p.is_file())
            .map(|e| ContinueWatchingHint {
                path: PathBuf::from(&e.original_path),
                display_name: e.display_name.clone(),
                position_secs: e.position_secs,
            })
    }

    fn now_epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn path_matches_active(active: &str, expected: &Path) -> bool {
        active.eq_ignore_ascii_case(&expected.to_string_lossy())
    }

    fn is_current_loaded_in_mpv(&self, engine: &MpvEngine) -> bool {
        let Some(ref cur) = self.current_episode else {
            return false;
        };
        engine
            .active_path()
            .is_some_and(|active| Self::path_matches_active(&active, cur))
    }

    pub fn needs_fast_danmaku_tick(&self, engine: &MpvEngine) -> bool {
        self.danmaku_settings.enabled && !self.danmaku.is_empty() && !engine.is_paused()
    }

    pub fn apply_upscaler_preset(&mut self, engine: &MpvEngine, preset: UpscalerPreset) {
        self.enhance.upscaler = preset.clone();
        match engine.apply_upscaler(&preset, &self.shader_dirs) {
            Ok(UpscalerApplyOutcome::Off) => {
                self.enhance.upscaler_state = UpscalerLoadState::Off;
            }
            Ok(UpscalerApplyOutcome::Loaded { .. }) => {
                self.enhance.upscaler_state = UpscalerLoadState::Loaded;
            }
            Ok(UpscalerApplyOutcome::MissingFiles { missing }) => {
                self.enhance.upscaler_state = UpscalerLoadState::MissingFiles(missing);
            }
            Err(err) => {
                self.enhance.upscaler_state = UpscalerLoadState::LoadFailed(format!("{err:#}"));
            }
        }
    }

    pub fn persist_current_episode(&mut self, engine: &MpvEngine, force_completed: Option<bool>) {
        if self.history_persist_blocked {
            return;
        }
        let Some(path) = self.current_episode.clone() else {
            return;
        };
        // Never overwrite new episode history with a stale playback position before mpv loads it.
        if !self.is_current_loaded_in_mpv(engine) {
            return;
        }
        let key = path_hash_hex(&path);
        let pos = engine.playback_time().unwrap_or(0.0);
        let dur = engine.duration().unwrap_or(0.0);
        let prev = self.history.entries.get(&key);
        let completed = match force_completed {
            Some(true) => {
                self.rewatching_current = false;
                true
            }
            Some(false) => false,
            None => {
                if is_ratio_completed(pos, dur) {
                    self.rewatching_current = false;
                    true
                } else if self.rewatching_current {
                    false
                } else {
                    prev.is_some_and(|e| e.completed)
                }
            }
        };
        let display_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        let remember = self.settings.remember_per_video_prefs;
        let entry = HistoryEntry {
            original_path: path.to_string_lossy().into_owned(),
            display_name,
            last_played_at: Self::now_epoch_ms(),
            position_secs: pos,
            duration_secs: dur,
            completed,
            intro_end_secs: if remember {
                self.enhance.intro_end_secs
            } else {
                None
            },
            outro_start_secs: if remember {
                self.enhance.outro_start_secs
            } else {
                None
            },
            audio_track: if remember {
                engine.audio_track_id()
            } else {
                None
            },
            primary_sub: if remember {
                engine.primary_sub_id()
            } else {
                None
            },
            secondary_sub: if remember {
                engine.secondary_sub_id()
            } else {
                None
            },
            shader_preset: if remember {
                Some(self.enhance.upscaler.clone())
            } else {
                None
            },
        };
        self.history.entries.insert(key, entry);
        let _ = self.history.save_atomic(&self.history_path);
    }

    fn cache_directory_episodes(paths: Vec<PathBuf>) -> Vec<CachedEpisode> {
        paths
            .into_iter()
            .map(|p| {
                let path_hash = path_hash_hex(&p);
                let display_name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.to_string_lossy().into_owned());
                let has_external_sub = has_companion_subtitle(&p);
                let has_local_danmaku = find_companion_danmaku(&p).is_some();
                CachedEpisode {
                    path: p,
                    path_hash,
                    display_name,
                    has_external_sub,
                    has_local_danmaku,
                }
            })
            .collect()
    }

    pub fn open_media_file(
        &mut self,
        engine: &MpvEngine,
        path: PathBuf,
        resume_override: Option<f64>,
    ) {
        if !path.is_file() {
            return;
        }
        self.persist_current_episode(engine, None);

        // Pass `start=<secs>` directly to `loadfile` first; only mutate state/history if accepted.
        if engine.load_file_at(&path, resume_override).is_err() {
            return;
        }

        if let Some(parent) = path.parent()
            && let Ok(eps) = scan_directory_episodes(parent)
            && !eps.is_empty()
        {
            self.episodes = Self::cache_directory_episodes(eps);
        }
        self.current_episode = Some(path.clone());
        self.eof_handled_for = None;
        self.auto_skip_guard = AutoSkipGuard::default();

        // Restore per-video markers, upscaler preset, and queue track restoration once mpv loads.
        let key = path_hash_hex(&path);
        let saved = self.history.entries.get(&key).cloned();
        let was_completed = saved.as_ref().is_some_and(|e| e.completed);
        // Reopening a completed episode from the start resets `completed` so rewatch tracks cleanly.
        self.rewatching_current = resume_override.is_none() && was_completed;
        if self.rewatching_current
            && !self.history_persist_blocked
            && let Some(entry) = self.history.entries.get_mut(&key)
        {
            entry.completed = false;
            entry.position_secs = 0.0;
            let _ = self.history.save_atomic(&self.history_path);
        }

        if self.settings.remember_per_video_prefs
            && let Some(ref e) = saved
        {
            self.enhance.intro_end_secs = e.intro_end_secs;
            self.enhance.outro_start_secs = e.outro_start_secs;
            if let Some(ref preset) = e.shader_preset {
                self.apply_upscaler_preset(engine, preset.clone());
            }
            if e.audio_track.is_some() || e.primary_sub.is_some() || e.secondary_sub.is_some() {
                self.pending_track_restore = Some(PendingTrackRestore {
                    path: path.clone(),
                    audio_track: e.audio_track,
                    primary_sub: e.primary_sub,
                    secondary_sub: e.secondary_sub,
                });
            } else {
                self.pending_track_restore = None;
            }
        } else {
            self.enhance.intro_end_secs = None;
            self.enhance.outro_start_secs = None;
            self.pending_track_restore = None;
        }

        // Auto-load companion local danmaku (`.xml` or `*.danmaku.ass`), leaving same-name `.ass`
        // strictly to mpv external subtitles.
        self.danmaku.clear();
        self.danmaku_source_label = None;
        self.danmaku_timeline_cache = Arc::new(Vec::new());
        if engine.set_danmaku_overlay("").is_ok() {
            self.last_danmaku_payload = Some(String::new());
        } else {
            self.last_danmaku_payload = None;
        }
        if let Some(dm_path) = find_companion_danmaku(&path) {
            let _ = self.load_danmaku_file(engine, &dm_path);
        }
    }

    pub fn open_folder(&mut self, engine: &MpvEngine, dir: &Path) {
        let Ok(eps) = scan_directory_episodes(dir) else {
            return;
        };
        if eps.is_empty() {
            return;
        }
        self.episodes = Self::cache_directory_episodes(eps.clone());
        // Resume most recent unfinished episode in this folder if available; otherwise episode 1.
        let mut best: Option<(u64, PathBuf, f64)> = None;
        for ep in &eps {
            let key = path_hash_hex(ep);
            if let Some(entry) = self.history.entries.get(&key)
                && !entry.completed
                && best.as_ref().is_none_or(|b| entry.last_played_at > b.0)
            {
                best = Some((entry.last_played_at, ep.clone(), entry.position_secs));
            }
        }
        if let Some((_, ep, pos)) = best {
            self.open_media_file(engine, ep, Some(pos));
        } else {
            self.open_media_file(engine, eps[0].clone(), None);
        }
    }

    pub fn load_danmaku_file(&mut self, engine: &MpvEngine, path: &Path) -> bool {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return false;
        };
        let is_xml = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("xml"));
        let items = if is_xml {
            parse_bilibili_xml(&raw)
        } else {
            parse_ass_danmaku(&raw)
        };
        self.danmaku.set_items(items);
        self.danmaku_timeline_cache = Arc::new(
            self.danmaku
                .items()
                .iter()
                .map(|i| (i.start_secs, i.text.clone()))
                .collect(),
        );
        self.danmaku_source_label = path.file_name().map(|n| n.to_string_lossy().into_owned());
        self.tick_danmaku(engine);
        true
    }

    /// Recomputes and pushes `osd-overlay` only when the payload differs from the last
    /// payload actually confirmed by mpv. Never clears `last_danmaku_payload` prematurely,
    /// guaranteeing disabling danmaku (`D`) always dispatches `format=none` to clear the screen.
    pub fn tick_danmaku(&mut self, engine: &MpvEngine) -> bool {
        let payload = if self.danmaku.is_empty() || !self.danmaku_settings.enabled {
            String::new()
        } else {
            let pos = engine.playback_time().unwrap_or(0.0);
            self.danmaku.render_ass_events(pos, &self.danmaku_settings)
        };
        if self.last_danmaku_payload.as_deref() != Some(payload.as_str()) {
            if engine.set_danmaku_overlay(&payload).is_ok() {
                self.last_danmaku_payload = Some(payload);
                return true;
            }
            return false;
        }
        true
    }

    fn try_restore_pending_tracks(&mut self, engine: &MpvEngine) {
        let Some(req) = self.pending_track_restore.clone() else {
            return;
        };
        if !engine
            .active_path()
            .is_some_and(|active| Self::path_matches_active(&active, &req.path))
        {
            return;
        }
        let tracks = engine.track_list();
        if tracks.is_empty() {
            return;
        }
        if let Some(aid) = req.audio_track
            && tracks.iter().any(|t| t.kind == "audio" && t.id == aid)
        {
            let _ = engine.set_audio_track(Some(aid));
        }
        if let Some(sid) = req.primary_sub
            && tracks.iter().any(|t| t.kind == "sub" && t.id == sid)
        {
            let _ = engine.set_primary_sub(Some(sid));
        }
        if let Some(sec_sid) = req.secondary_sub
            && tracks.iter().any(|t| t.kind == "sub" && t.id == sec_sid)
        {
            let _ = engine.set_secondary_sub(Some(sec_sid));
        }
        self.pending_track_restore = None;
    }

    pub fn tick_skip_and_completion(&mut self, engine: &MpvEngine) {
        self.try_restore_pending_tracks(engine);

        if !self.is_current_loaded_in_mpv(engine) {
            return;
        }

        // Natural EOF auto-next (with `keep-open=yes`, mpv signals `eof-reached=yes` at end).
        if engine.eof_reached()
            && let Some(cur) = self.current_episode.clone()
            && self.eof_handled_for.as_ref() != Some(&cur)
        {
            self.eof_handled_for = Some(cur);
            self.handle_episode_finished(engine, false);
            return;
        }

        let Some(pos) = engine.playback_time() else {
            return;
        };
        let dur = engine.duration().unwrap_or(0.0);
        if is_ratio_completed(pos, dur)
            && let Some(ref path) = self.current_episode
        {
            let key = path_hash_hex(path);
            if !self.history.entries.get(&key).is_some_and(|e| e.completed) {
                self.persist_current_episode(engine, Some(true));
            }
        }
        if self.auto_skip_guard.should_auto_skip_intro(
            self.enhance.auto_skip,
            pos,
            self.enhance.intro_end_secs,
        ) && let Some(end) = self.enhance.intro_end_secs
        {
            let _ = engine.seek_absolute(end);
        }
        if self.auto_skip_guard.should_auto_skip_outro(
            self.enhance.auto_skip,
            pos,
            self.enhance.outro_start_secs,
        ) {
            self.handle_episode_finished(engine, true);
        }
    }

    pub fn next_episode_path(&self) -> Option<PathBuf> {
        let cur = self.current_episode.as_ref()?;
        let idx = self.episodes.iter().position(|ep| &ep.path == cur)?;
        self.episodes.get(idx + 1).map(|ep| ep.path.clone())
    }

    pub fn prev_episode_path(&self) -> Option<PathBuf> {
        let cur = self.current_episode.as_ref()?;
        let idx = self.episodes.iter().position(|ep| &ep.path == cur)?;
        if idx > 0 {
            self.episodes.get(idx - 1).map(|ep| ep.path.clone())
        } else {
            None
        }
    }

    /// Unified episode-end handler for both natural EOF and skip-outro.
    pub fn handle_episode_finished(&mut self, engine: &MpvEngine, seek_to_end_if_paused: bool) {
        self.persist_current_episode(engine, Some(true));
        let next = self.next_episode_path();
        match resolve_skip_outro(self.auto_next, next.is_some()) {
            SkipOutroOutcome::MarkCompletedAndPlayNext => {
                if let Some(next_ep) = next {
                    self.open_media_file(engine, next_ep, None);
                    // With `keep-open=yes`, mpv enters `pause=yes` at EOF: explicitly unpause next episode.
                    let _ = engine.set_paused(false);
                }
            }
            SkipOutroOutcome::MarkCompletedAndPauseAtEnd => {
                if seek_to_end_if_paused && let Some(dur) = engine.duration() {
                    let _ = engine.seek_absolute((dur - 0.2).max(0.0));
                }
                let _ = engine.set_paused(true);
            }
        }
    }

    pub fn build_ui_snapshots(&self, engine: &MpvEngine, monitor_hz: Option<f64>) -> UiSyncBundle {
        let snap = PlaybackSnapshot {
            has_media: self.current_episode.is_some() || engine.duration().is_some(),
            position_secs: engine.playback_time().unwrap_or(0.0),
            duration_secs: engine.duration().unwrap_or(0.0),
            paused: engine.is_paused(),
            muted: engine.is_muted(),
            volume_pct: engine.volume(),
            speed: engine.speed(),
            hwdec: engine.hwdec_current(),
            monitor_hz,
        };

        let raw_tracks = engine.track_list();
        let mut audio_tracks = Vec::new();
        let mut sub_tracks = Vec::new();
        for t in raw_tracks {
            let label = match (&t.title, &t.lang) {
                (Some(ti), Some(la)) if !ti.is_empty() => format!("#{} {} ({})", t.id, ti, la),
                (Some(ti), _) if !ti.is_empty() => format!("#{} {}", t.id, ti),
                (_, Some(la)) if !la.is_empty() => format!("#{} {}", t.id, la),
                _ => format!("#{} 轨道", t.id),
            };
            let item = TrackItem {
                id: t.id,
                label,
                external: t.external,
            };
            if t.kind == "audio" {
                audio_tracks.push(item);
            } else if t.kind == "sub" {
                sub_tracks.push(item);
            }
        }
        let tracks = TrackState {
            audio_tracks,
            sub_tracks,
            active_audio: engine.audio_track_id(),
            active_primary_sub: engine.primary_sub_id(),
            active_secondary_sub: engine.secondary_sub_id(),
            sub_delay_secs: self.sub_delay_secs,
        };

        let danmaku = DanmakuUiState {
            settings: self.danmaku_settings.clone(),
            total_count: self.danmaku.items().len(),
            source_label: self.danmaku_source_label.clone(),
            timeline_entries: self.danmaku_timeline_cache.clone(),
        };

        let mut enhance = self.enhance.clone();
        enhance.video_src_size = engine.video_source_size();
        enhance.frame_drops = engine.frame_drop_count();
        enhance.vo_delayed = engine.vo_delayed_frame_count();
        enhance.est_vf_fps = engine.estimated_vf_fps();

        // Zero filesystem stat / SHA-256 work per tick: reads cached episode metadata.
        let episodes = self
            .episodes
            .iter()
            .map(|ep| {
                let hist = self.history.entries.get(&ep.path_hash);
                let progress_ratio = hist
                    .filter(|h| h.duration_secs > 0.0)
                    .map(|h| (h.position_secs / h.duration_secs).clamp(0.0, 1.0) as f32)
                    .unwrap_or(0.0);
                let completed = hist.is_some_and(|h| h.completed);
                EpisodeEntry {
                    path: ep.path.clone(),
                    display_name: ep.display_name.clone(),
                    progress_ratio,
                    completed,
                    has_external_sub: ep.has_external_sub,
                    has_local_danmaku: ep.has_local_danmaku,
                }
            })
            .collect();

        let title = self
            .current_episode
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| engine.current_media_title());

        UiSyncBundle {
            snapshot: snap,
            tracks,
            danmaku,
            enhance,
            episodes,
            current_episode: self.current_episode.clone(),
            auto_next: self.auto_next,
            media_title: title,
        }
    }
}

pub fn dispatch_controller_command(
    ctrl: &Arc<Mutex<PlayerController>>,
    engine: &Arc<MpvEngine>,
    hwnd_raw: isize,
    cmd: PlayerCommand,
) {
    match cmd {
        PlayerCommand::TogglePause => {
            let _ = engine.toggle_pause();
            ctrl.lock().unwrap().persist_current_episode(engine, None);
        }
        PlayerCommand::SeekRelative(secs) => {
            let target = (engine.playback_time().unwrap_or(0.0) + secs).max(0.0);
            let dur = engine.duration().unwrap_or(0.0);
            let mut c = ctrl.lock().unwrap();
            c.eof_handled_for = None;
            if dur > 0.0 && target / dur < 0.05 {
                c.rewatching_current = true;
            }
            let intro = c.enhance.intro_end_secs;
            let outro = c.enhance.outro_start_secs;
            c.auto_skip_guard.on_manual_seek(target, intro, outro);
            let _ = engine.seek_relative(secs);
            c.tick_danmaku(engine);
        }
        PlayerCommand::SeekAbsolute(secs) => {
            let dur = engine.duration().unwrap_or(0.0);
            let mut c = ctrl.lock().unwrap();
            c.eof_handled_for = None;
            if dur > 0.0 && secs / dur < 0.05 {
                c.rewatching_current = true;
            }
            let intro = c.enhance.intro_end_secs;
            let outro = c.enhance.outro_start_secs;
            c.auto_skip_guard.on_manual_seek(secs, intro, outro);
            let _ = engine.seek_absolute(secs);
            c.tick_danmaku(engine);
        }
        PlayerCommand::SetSpeed(spd) => {
            let _ = engine.set_speed(spd);
        }
        PlayerCommand::AdjustVolume(delta) => {
            let _ = engine.adjust_volume(delta);
        }
        PlayerCommand::SetVolume(vol) => {
            let _ = engine.set_volume(vol);
        }
        PlayerCommand::ToggleMute => {
            let _ = engine.toggle_mute();
        }
        PlayerCommand::FrameStep => {
            let _ = engine.frame_step();
        }
        PlayerCommand::FrameBackStep => {
            let _ = engine.frame_back_step();
        }
        PlayerCommand::Screenshot => {
            let c = ctrl.lock().unwrap();
            if !c.settings.screenshot_enabled {
                return;
            }
            let shots = c.data_root.join("screenshots");
            let _ = std::fs::create_dir_all(&shots);
            let ts_ms = PlayerController::now_epoch_ms();
            let seq = SCREENSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
            let out = shots.join(format!("loomplay-{ts_ms}-{seq}.png"));
            let _ = engine.screenshot_to_file(&out, c.screenshot_include_subtitles);
        }
        PlayerCommand::SetMiniOnTop(enable) => {
            let mut c = ctrl.lock().unwrap();
            apply_mini_ontop(hwnd_raw, enable, &mut c.saved_mini_rect);
        }
        PlayerCommand::OpenVideoDialog => {
            let eng = engine.clone();
            let c = ctrl.clone();
            std::thread::spawn(move || {
                if let Some(path) = pick_video_file_dialog(hwnd_raw) {
                    c.lock().unwrap().open_media_file(&eng, path, None);
                }
            });
        }
        PlayerCommand::OpenFolderDialog => {
            let eng = engine.clone();
            let c = ctrl.clone();
            std::thread::spawn(move || {
                if let Some(dir) = pick_folder_dialog(hwnd_raw) {
                    c.lock().unwrap().open_folder(&eng, &dir);
                }
            });
        }
        PlayerCommand::DropPaths(paths) => {
            let mut c = ctrl.lock().unwrap();
            for path in paths {
                if path.is_dir() {
                    c.open_folder(engine, &path);
                    break;
                } else if is_supported_video(&path) {
                    c.open_media_file(engine, path, None);
                    break;
                } else {
                    match classify_external_file(&path) {
                        ExternalFileKind::Subtitle => {
                            let _ = engine.add_subtitle_file(&path);
                        }
                        ExternalFileKind::Danmaku => {
                            c.load_danmaku_file(engine, &path);
                        }
                        ExternalFileKind::Other => {}
                    }
                }
            }
        }
        PlayerCommand::PlayEpisode(path) => {
            ctrl.lock().unwrap().open_media_file(engine, path, None);
        }
        PlayerCommand::ContinueWatching(path, pos) => {
            ctrl.lock()
                .unwrap()
                .open_media_file(engine, path, Some(pos));
        }
        PlayerCommand::NextEpisode => {
            let mut c = ctrl.lock().unwrap();
            if let Some(next) = c.next_episode_path() {
                c.open_media_file(engine, next, None);
            }
        }
        PlayerCommand::PrevEpisode => {
            let mut c = ctrl.lock().unwrap();
            if let Some(prev) = c.prev_episode_path() {
                c.open_media_file(engine, prev, None);
            }
        }
        PlayerCommand::ToggleAutoNext => {
            let mut c = ctrl.lock().unwrap();
            c.auto_next = !c.auto_next;
            c.settings.auto_next = c.auto_next;
            c.persist_settings();
        }
        PlayerCommand::ToggleRememberPerVideo => {
            let mut c = ctrl.lock().unwrap();
            c.settings.remember_per_video_prefs = !c.settings.remember_per_video_prefs;
            c.enhance.remember_per_video_prefs = c.settings.remember_per_video_prefs;
            c.persist_settings();
        }
        PlayerCommand::LoadDanmakuDialog => {
            let eng = engine.clone();
            let c = ctrl.clone();
            std::thread::spawn(move || {
                if let Some(path) = pick_danmaku_file_dialog(hwnd_raw) {
                    c.lock().unwrap().load_danmaku_file(&eng, &path);
                }
            });
        }
        PlayerCommand::UpdateDanmakuSettings(cfg) => {
            let mut c = ctrl.lock().unwrap();
            c.danmaku_settings = cfg.clone();
            c.settings.danmaku = cfg;
            c.persist_settings();
            // Do NOT clear `last_danmaku_payload`: tick_danmaku compares against the last
            // actually-sent overlay so disabling (`D`) always dispatches `format=none`!
            c.tick_danmaku(engine);
        }
        PlayerCommand::SetPrimarySub(id) => {
            let _ = engine.set_primary_sub(id);
            ctrl.lock().unwrap().persist_current_episode(engine, None);
        }
        PlayerCommand::SetSecondarySub(id) => {
            let _ = engine.set_secondary_sub(id);
            ctrl.lock().unwrap().persist_current_episode(engine, None);
        }
        PlayerCommand::AddSubtitleDialog => {
            let eng = engine.clone();
            std::thread::spawn(move || {
                if let Some(path) = pick_subtitle_file_dialog(hwnd_raw) {
                    let _ = eng.add_subtitle_file(&path);
                }
            });
        }
        PlayerCommand::AdjustSubDelay(delta) => {
            if let Ok(next) = engine.adjust_sub_delay(delta) {
                ctrl.lock().unwrap().sub_delay_secs = next;
            }
        }
        PlayerCommand::SetAudioTrack(id) => {
            let _ = engine.set_audio_track(id);
            ctrl.lock().unwrap().persist_current_episode(engine, None);
        }
        PlayerCommand::SetUpscaler(preset) => {
            let mut c = ctrl.lock().unwrap();
            c.apply_upscaler_preset(engine, preset);
            c.persist_current_episode(engine, None);
        }
        PlayerCommand::SetInterpolation(preset) => {
            let _ = engine.apply_interpolation(preset);
            ctrl.lock().unwrap().enhance.interpolation = preset;
        }
        PlayerCommand::SetHdrToneMapping(preset) => {
            let _ = engine.apply_hdr_tone_mapping(preset);
            ctrl.lock().unwrap().enhance.hdr = preset;
        }
        PlayerCommand::SetColorEq(b, co, s, g) => {
            let _ = engine.set_color_eq(b, co, s, g);
            let mut c = ctrl.lock().unwrap();
            c.enhance.brightness = b;
            c.enhance.contrast = co;
            c.enhance.saturation = s;
            c.enhance.gamma = g;
        }
        PlayerCommand::MarkIntroEnd => {
            if let Some(pos) = engine.playback_time() {
                let mut c = ctrl.lock().unwrap();
                c.enhance.intro_end_secs = Some(pos);
                c.persist_current_episode(engine, None);
            }
        }
        PlayerCommand::MarkOutroStart => {
            if let Some(pos) = engine.playback_time() {
                let mut c = ctrl.lock().unwrap();
                c.enhance.outro_start_secs = Some(pos);
                c.persist_current_episode(engine, None);
            }
        }
        PlayerCommand::ClearSkipMarkers => {
            let mut c = ctrl.lock().unwrap();
            c.enhance.intro_end_secs = None;
            c.enhance.outro_start_secs = None;
            c.persist_current_episode(engine, None);
        }
        PlayerCommand::SkipIntroNow => {
            if let Some(end) = ctrl.lock().unwrap().enhance.intro_end_secs {
                let _ = engine.seek_absolute(end);
            }
        }
        PlayerCommand::SkipOutroNow => {
            ctrl.lock().unwrap().handle_episode_finished(engine, true);
        }
        PlayerCommand::ToggleAutoSkip => {
            let mut c = ctrl.lock().unwrap();
            c.enhance.auto_skip = !c.enhance.auto_skip;
            c.settings.auto_skip_intervals = c.enhance.auto_skip;
            c.persist_settings();
        }
        PlayerCommand::SetGpuPreference(pref) => {
            let mut c = ctrl.lock().unwrap();
            c.enhance.gpu_preference = pref;
            c.enhance.gpu_restart_hint = true;
            c.settings.gpu_preference = pref;
            c.persist_settings();
        }
        PlayerCommand::SetTheme(mode) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.theme = match mode {
                ThemeMode::Dark => ThemePreference::Dark,
                ThemeMode::Light => ThemePreference::Light,
            };
            c.persist_settings();
        }
        PlayerCommand::SetMaterialStyle(mat) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.material_style = mat;
            c.settings.background_opacity = mat.default_opacity();
            c.persist_settings();
        }
        PlayerCommand::SetBackgroundOpacity(val) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.background_opacity =
                loom_player_core::settings::clamp_background_opacity(val);
            c.persist_settings();
        }
        PlayerCommand::SetControlBarStyle(style) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.control_bar_style = style;
            c.persist_settings();
        }
        PlayerCommand::SetLeftClickPause(enabled) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.left_click_pause = enabled;
            c.persist_settings();
        }
        PlayerCommand::SetDoubleClickFullscreen(enabled) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.double_click_fullscreen = enabled;
            c.persist_settings();
        }
        PlayerCommand::SetReducedMotion(enabled) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.reduced_motion = enabled;
            c.persist_settings();
        }
        PlayerCommand::SetScreenshotEnabled(enabled) => {
            let mut c = ctrl.lock().unwrap();
            c.settings.screenshot_enabled = enabled;
            c.persist_settings();
        }
        PlayerCommand::Quit => {
            ctrl.lock().unwrap().persist_current_episode(engine, None);
        }
    }
}

fn find_companion_danmaku(video: &Path) -> Option<PathBuf> {
    let xml = video.with_extension("xml");
    if xml.is_file() {
        return Some(xml);
    }
    let stem = video.file_stem()?.to_string_lossy();
    let dm_ass = video.with_file_name(format!("{stem}.danmaku.ass"));
    if dm_ass.is_file() {
        return Some(dm_ass);
    }
    None
}

fn has_companion_subtitle(video: &Path) -> bool {
    for ext in ["ass", "ssa", "srt", "sup", "vtt"] {
        if video.with_extension(ext).is_file() {
            return true;
        }
    }
    false
}
