//! UI state snapshots shared between `apps/loomplay` and `crates/loom-player-ui`
//! (keeps `loom-player-ui` cleanly decoupled from `loom-mpv`).

use loom_player_core::danmaku::DanmakuSettings;
use loom_player_core::presets::{
    GpuPreference, HdrToneMappingPreset, InterpolationPreset, UpscalerPreset,
};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeEntry {
    pub path: PathBuf,
    pub display_name: String,
    pub progress_ratio: f32,
    pub completed: bool,
    pub has_external_sub: bool,
    pub has_local_danmaku: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackItem {
    pub id: i64,
    pub label: String,
    pub external: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackState {
    pub audio_tracks: Vec<TrackItem>,
    pub sub_tracks: Vec<TrackItem>,
    pub active_audio: Option<i64>,
    pub active_primary_sub: Option<i64>,
    pub active_secondary_sub: Option<i64>,
    pub sub_delay_secs: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DanmakuUiState {
    pub settings: DanmakuSettings,
    pub total_count: usize,
    pub source_label: Option<String>,
    /// Lightweight slice of `(start_secs, text)` for the searchable timeline list.
    pub timeline_entries: Vec<(f64, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnhanceUiState {
    pub upscaler: UpscalerPreset,
    pub interpolation: InterpolationPreset,
    pub hdr: HdrToneMappingPreset,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub gamma: i32,
    pub gpu_preference: GpuPreference,
    pub gpu_restart_hint: bool,
    pub stats_expanded: bool,
    pub video_src_size: Option<(u32, u32)>,
    pub intro_end_secs: Option<f64>,
    pub outro_start_secs: Option<f64>,
    pub auto_skip: bool,
    pub frame_drops: i64,
    pub vo_delayed: i64,
    pub est_vf_fps: Option<f64>,
    pub adapter_luid: String,
    pub shader_compiling: bool,
}

impl Default for EnhanceUiState {
    fn default() -> Self {
        Self {
            upscaler: UpscalerPreset::None,
            interpolation: InterpolationPreset::Off,
            hdr: HdrToneMappingPreset::AutoBt2390,
            brightness: 0,
            contrast: 0,
            saturation: 0,
            gamma: 0,
            gpu_preference: GpuPreference::Auto,
            gpu_restart_hint: false,
            stats_expanded: false,
            video_src_size: None,
            intro_end_secs: None,
            outro_start_secs: None,
            auto_skip: false,
            frame_drops: 0,
            vo_delayed: 0,
            est_vf_fps: None,
            adapter_luid: String::new(),
            shader_compiling: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContinueWatchingHint {
    pub path: PathBuf,
    pub display_name: String,
    pub position_secs: f64,
}
