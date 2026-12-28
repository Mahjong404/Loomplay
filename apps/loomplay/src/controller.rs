//! Application-level playback controller coordinating `MpvEngine`, `HistoryStore`,
//! `DanmakuScheduler` (`osd-overlay`), same-directory playlist, and skip/completion rules.

use loom_mpv::engine::MpvEngine;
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
use loom_player_core::settings::{Settings, ThemePreference};
use loom_player_ui::shell::PlayerCommand;
use loom_player_ui::state::{
    ContinueWatchingHint, DanmakuUiState, EnhanceUiState, EpisodeEntry, TrackItem, TrackState,
};
use loom_player_ui::tokens::ThemeMode;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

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

pub struct PlayerController {
    pub data_root: PathBuf,
    pub shaders_dir: PathBuf,
    pub settings_path: PathBuf,
    pub settings: Settings,
    pub history_path: PathBuf,
    pub history: HistoryStore,
    pub thumbnails: ThumbnailService,
    pub episodes: Vec<PathBuf>,
    pub current_episode: Option<PathBuf>,
    pub auto_next: bool,
    pub auto_skip_guard: AutoSkipGuard,
    pub danmaku: DanmakuScheduler,
    pub danmaku_settings: DanmakuSettings,
    pub danmaku_source_label: Option<String>,
    pub last_danmaku_payload: String,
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
    ) -> Self {
        let settings_path = data_root.join("settings.toml");
        let history_path = data_root.join("history.json");
        let history = HistoryStore::load_or_default(&history_path).unwrap_or_default();
        let enhance = EnhanceUiState {
            adapter_luid,
            gpu_preference: settings.gpu_preference,
            auto_skip: settings.auto_skip_intervals,
            ..Default::default()
        };
        let auto_next = settings.auto_next;
        let danmaku_settings = settings.danmaku.clone();
        let screenshot_include_subtitles = settings.screenshot_include_subtitles;
        Self {
            data_root,
            shaders_dir,
            settings_path,
            settings,
            history_path,
            history,
            thumbnails: ThumbnailService::default(),
            episodes: Vec::new(),
            current_episode: None,
            auto_next,
            auto_skip_guard: AutoSkipGuard::default(),
            danmaku: DanmakuScheduler::default(),
            danmaku_settings,
            danmaku_source_label: None,
            last_danmaku_payload: String::new(),
            enhance,
            saved_mini_rect: None,
            sub_delay_secs: 0.0,
            screenshot_include_subtitles,
        }
    }

    pub fn persist_settings(&self) {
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

    pub fn persist_current_episode(&mut self, engine: &MpvEngine, force_completed: Option<bool>) {
        let Some(path) = self.current_episode.clone() else {
            return;
        };
        let key = path_hash_hex(&path);
        let pos = engine.playback_time().unwrap_or(0.0);
        let dur = engine.duration().unwrap_or(0.0);
        let prev = self.history.entries.get(&key);
        let completed = force_completed
            .unwrap_or_else(|| prev.is_some_and(|e| e.completed) || is_ratio_completed(pos, dur));
        let display_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        let entry = HistoryEntry {
            original_path: path.to_string_lossy().into_owned(),
            display_name,
            last_played_at: Self::now_epoch_ms(),
            position_secs: pos,
            duration_secs: dur,
            completed,
            intro_end_secs: self.enhance.intro_end_secs,
            outro_start_secs: self.enhance.outro_start_secs,
            audio_track: engine.audio_track_id(),
            primary_sub: engine.primary_sub_id(),
            secondary_sub: engine.secondary_sub_id(),
            shader_preset: Some(self.enhance.upscaler.clone()),
        };
        self.history.entries.insert(key, entry);
        let _ = self.history.save_atomic(&self.history_path);
    }

    pub fn open_media_file(
        &mut self,
        engine: &MpvEngine,
        path: PathBuf,
        resume_override: Option<f64>,
    ) {
        self.persist_current_episode(engine, None);

        if let Some(parent) = path.parent()
            && let Ok(eps) = scan_directory_episodes(parent)
            && !eps.is_empty()
        {
            self.episodes = eps;
        }
        self.current_episode = Some(path.clone());
        self.auto_skip_guard = AutoSkipGuard::default();

        // Restore episode skip markers and optional resume position from history.json
        let key = path_hash_hex(&path);
        let saved = self.history.entries.get(&key).cloned();
        if let Some(ref e) = saved {
            self.enhance.intro_end_secs = e.intro_end_secs;
            self.enhance.outro_start_secs = e.outro_start_secs;
            if let Some(ref preset) = e.shader_preset {
                self.enhance.upscaler = preset.clone();
                let _ = engine.apply_upscaler(preset, &self.shaders_dir);
            }
        } else {
            self.enhance.intro_end_secs = None;
            self.enhance.outro_start_secs = None;
        }

        let _ = engine.load_file(&path);
        if let Some(pos) = resume_override
            && pos > 1.0
        {
            let _ = engine.seek_absolute(pos);
        }

        // Auto-load companion local danmaku (`.xml` or `*.danmaku.ass`), leaving same-name `.ass`
        // strictly to mpv external subtitles (P0-5 rule).
        self.danmaku.clear();
        self.danmaku_source_label = None;
        self.last_danmaku_payload.clear();
        let _ = engine.set_danmaku_overlay("");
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
        self.episodes = eps.clone();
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
        self.danmaku_source_label = path.file_name().map(|n| n.to_string_lossy().into_owned());
        self.last_danmaku_payload.clear();
        self.tick_danmaku(engine);
        true
    }

    pub fn tick_danmaku(&mut self, engine: &MpvEngine) {
        let payload = if self.danmaku.is_empty() || !self.danmaku_settings.enabled {
            String::new()
        } else {
            let pos = engine.playback_time().unwrap_or(0.0);
            self.danmaku.render_ass_events(pos, &self.danmaku_settings)
        };
        if payload != self.last_danmaku_payload {
            let _ = engine.set_danmaku_overlay(&payload);
            self.last_danmaku_payload = payload;
        }
    }

    pub fn tick_skip_and_completion(&mut self, engine: &MpvEngine) {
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
            self.trigger_skip_outro(engine);
        }
    }

    pub fn next_episode_path(&self) -> Option<PathBuf> {
        let cur = self.current_episode.as_ref()?;
        let idx = self.episodes.iter().position(|p| p == cur)?;
        self.episodes.get(idx + 1).cloned()
    }

    pub fn prev_episode_path(&self) -> Option<PathBuf> {
        let cur = self.current_episode.as_ref()?;
        let idx = self.episodes.iter().position(|p| p == cur)?;
        if idx > 0 {
            self.episodes.get(idx - 1).cloned()
        } else {
            None
        }
    }

    pub fn trigger_skip_outro(&mut self, engine: &MpvEngine) {
        self.persist_current_episode(engine, Some(true));
        let next = self.next_episode_path();
        match resolve_skip_outro(self.auto_next, next.is_some()) {
            SkipOutroOutcome::MarkCompletedAndPlayNext => {
                if let Some(next_ep) = next {
                    self.open_media_file(engine, next_ep, None);
                }
            }
            SkipOutroOutcome::MarkCompletedAndPauseAtEnd => {
                if let Some(dur) = engine.duration() {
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

        let dm_items = self.danmaku.items();
        let cur_pos = snap.position_secs;
        let start_idx = dm_items.partition_point(|i| i.start_secs < (cur_pos - 5.0).max(0.0));
        let timeline_entries = dm_items[start_idx..]
            .iter()
            .take(16)
            .map(|i| (i.start_secs, i.text.clone()))
            .collect();
        let danmaku = DanmakuUiState {
            settings: self.danmaku_settings.clone(),
            total_count: dm_items.len(),
            source_label: self.danmaku_source_label.clone(),
            timeline_entries,
        };

        let mut enhance = self.enhance.clone();
        enhance.video_src_size = engine.video_source_size();
        enhance.frame_drops = engine.frame_drop_count();
        enhance.vo_delayed = engine.vo_delayed_frame_count();
        enhance.est_vf_fps = engine.estimated_vf_fps();

        let episodes = self
            .episodes
            .iter()
            .map(|p| {
                let key = path_hash_hex(p);
                let hist = self.history.entries.get(&key);
                let progress_ratio = hist
                    .filter(|h| h.duration_secs > 0.0)
                    .map(|h| (h.position_secs / h.duration_secs).clamp(0.0, 1.0) as f32)
                    .unwrap_or(0.0);
                let completed = hist.is_some_and(|h| h.completed);
                let display_name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.to_string_lossy().into_owned());
                EpisodeEntry {
                    path: p.clone(),
                    display_name,
                    progress_ratio,
                    completed,
                    has_external_sub: has_companion_subtitle(p),
                    has_local_danmaku: find_companion_danmaku(p).is_some(),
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
            let mut c = ctrl.lock().unwrap();
            let intro = c.enhance.intro_end_secs;
            let outro = c.enhance.outro_start_secs;
            c.auto_skip_guard.on_manual_seek(target, intro, outro);
            let _ = engine.seek_relative(secs);
            c.tick_danmaku(engine);
        }
        PlayerCommand::SeekAbsolute(secs) => {
            let mut c = ctrl.lock().unwrap();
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
            let shots = c.data_root.join("screenshots");
            let _ = std::fs::create_dir_all(&shots);
            let ts = PlayerController::now_epoch_ms() / 1000;
            let out = shots.join(format!("loomplay-{ts}.png"));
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
            c.last_danmaku_payload.clear();
            c.tick_danmaku(engine);
        }
        PlayerCommand::SetPrimarySub(id) => {
            let _ = engine.set_primary_sub(id);
        }
        PlayerCommand::SetSecondarySub(id) => {
            let _ = engine.set_secondary_sub(id);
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
        }
        PlayerCommand::SetUpscaler(preset) => {
            let mut c = ctrl.lock().unwrap();
            let _ = engine.apply_upscaler(&preset, &c.shaders_dir);
            c.enhance.upscaler = preset;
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
            ctrl.lock().unwrap().trigger_skip_outro(engine);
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
