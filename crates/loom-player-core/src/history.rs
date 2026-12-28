//! Playback history persistence schema (`history.json`) and unified skip/completion rules.

use crate::presets::UpscalerPreset;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub const COMPLETION_THRESHOLD_RATIO: f64 = 0.92;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub original_path: String,
    pub display_name: String,
    pub last_played_at: u64,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub completed: bool,
    pub intro_end_secs: Option<f64>,
    pub outro_start_secs: Option<f64>,
    pub audio_track: Option<i64>,
    pub primary_sub: Option<i64>,
    pub secondary_sub: Option<i64>,
    pub shader_preset: Option<UpscalerPreset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryStore {
    pub version: u32,
    pub entries: BTreeMap<String, HistoryEntry>,
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
        }
    }
}

pub fn path_hash_hex(path: &Path) -> String {
    let normalized = path.to_string_lossy().to_ascii_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Distinguishes a cleanly loaded/fresh history store from a parse error so callers never
/// silently overwrite a user's corrupted `history.json`.
#[derive(Debug, Clone)]
pub struct HistoryLoadOutcome {
    pub store: HistoryStore,
    pub load_error: Option<String>,
}

impl HistoryStore {
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("Reading history from {}", path.display()))?;
        serde_json::from_str(&raw)
            .with_context(|| format!("Parsing history JSON from {}", path.display()))
    }

    pub fn load_safe(path: &Path) -> HistoryLoadOutcome {
        match Self::load_or_default(path) {
            Ok(store) => HistoryLoadOutcome {
                store,
                load_error: None,
            },
            Err(err) => HistoryLoadOutcome {
                store: Self::default(),
                load_error: Some(format!("{err:#}")),
            },
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)?;
        std::fs::write(&tmp, payload)?;
        std::fs::rename(&tmp, path)
            .with_context(|| format!("Atomically replacing {}", path.display()))
    }

    /// Returns the most recently played unfinished (`completed == false`) record
    /// whose original path still exists on disk.
    pub fn latest_continue_watching<F>(&self, path_exists: F) -> Option<&HistoryEntry>
    where
        F: Fn(&Path) -> bool,
    {
        self.entries
            .values()
            .filter(|e| !e.completed && path_exists(Path::new(&e.original_path)))
            .max_by_key(|e| e.last_played_at)
    }
}

/// Evaluates whether playback progress satisfies the `>= 92%` completion rule.
pub fn is_ratio_completed(position_secs: f64, duration_secs: f64) -> bool {
    duration_secs > 0.0 && (position_secs / duration_secs) >= COMPLETION_THRESHOLD_RATIO
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipOutroOutcome {
    MarkCompletedAndPlayNext,
    MarkCompletedAndPauseAtEnd,
}

/// Unified skip-outro + auto-next + completion rule.
pub fn resolve_skip_outro(auto_next: bool, has_next_episode: bool) -> SkipOutroOutcome {
    if auto_next && has_next_episode {
        SkipOutroOutcome::MarkCompletedAndPlayNext
    } else {
        SkipOutroOutcome::MarkCompletedAndPauseAtEnd
    }
}

/// Tracks manual-seek suppression so seeking back into an intro/outro interval
/// never immediately auto-skips the user out of it.
#[derive(Debug, Default, Clone, Copy)]
pub struct AutoSkipGuard {
    suppressed_intro: bool,
    suppressed_outro: bool,
}

impl AutoSkipGuard {
    pub fn on_manual_seek(
        &mut self,
        target_secs: f64,
        intro_end: Option<f64>,
        outro_start: Option<f64>,
    ) {
        self.suppressed_intro = intro_end.is_some_and(|end| target_secs < end);
        self.suppressed_outro = outro_start.is_some_and(|start| target_secs >= start);
    }

    pub fn should_auto_skip_intro(
        &mut self,
        auto_skip_enabled: bool,
        position_secs: f64,
        intro_end: Option<f64>,
    ) -> bool {
        let Some(end) = intro_end else {
            return false;
        };
        if position_secs >= end {
            self.suppressed_intro = false;
            return false;
        }
        if !auto_skip_enabled || self.suppressed_intro {
            return false;
        }
        self.suppressed_intro = true;
        true
    }

    pub fn should_auto_skip_outro(
        &mut self,
        auto_skip_enabled: bool,
        position_secs: f64,
        outro_start: Option<f64>,
    ) -> bool {
        let Some(start) = outro_start else {
            return false;
        };
        if position_secs < start {
            self.suppressed_outro = false;
            return false;
        }
        if !auto_skip_enabled || self.suppressed_outro {
            return false;
        }
        self.suppressed_outro = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continue_watching_excludes_completed_entries() {
        let mut store = HistoryStore::default();
        store.entries.insert(
            "a".into(),
            HistoryEntry {
                original_path: "D:\\EP01.mkv".into(),
                display_name: "EP01.mkv".into(),
                last_played_at: 200,
                position_secs: 1350.0,
                duration_secs: 1400.0,
                completed: true,
                intro_end_secs: None,
                outro_start_secs: None,
                audio_track: None,
                primary_sub: None,
                secondary_sub: None,
                shader_preset: None,
            },
        );
        store.entries.insert(
            "b".into(),
            HistoryEntry {
                original_path: "D:\\EP02.mkv".into(),
                display_name: "EP02.mkv".into(),
                last_played_at: 100,
                position_secs: 300.0,
                duration_secs: 1400.0,
                completed: false,
                intro_end_secs: Some(90.0),
                outro_start_secs: Some(1260.0),
                audio_track: Some(1),
                primary_sub: Some(2),
                secondary_sub: Some(3),
                shader_preset: Some(UpscalerPreset::ArtCnn),
            },
        );

        let latest = store.latest_continue_watching(|_| true).unwrap();
        assert_eq!(latest.display_name, "EP02.mkv");
    }

    #[test]
    fn manual_seek_into_intro_suppresses_auto_skip_until_leaving() {
        let mut guard = AutoSkipGuard::default();
        guard.on_manual_seek(15.0, Some(90.0), None);
        assert!(!guard.should_auto_skip_intro(true, 16.0, Some(90.0)));
        assert!(!guard.should_auto_skip_intro(true, 95.0, Some(90.0)));
        // Next natural re-entry (e.g. loop/replay) triggers once
        assert!(guard.should_auto_skip_intro(true, 2.0, Some(90.0)));
    }

    #[test]
    fn skip_outro_respects_auto_next_and_marks_completed() {
        assert_eq!(
            resolve_skip_outro(true, true),
            SkipOutroOutcome::MarkCompletedAndPlayNext
        );
        assert_eq!(
            resolve_skip_outro(false, true),
            SkipOutroOutcome::MarkCompletedAndPauseAtEnd
        );
        assert_eq!(
            resolve_skip_outro(true, false),
            SkipOutroOutcome::MarkCompletedAndPauseAtEnd
        );
    }
}
