//! Headless playback snapshot, time formatting, hold-to-2x-speed state machine,
//! and 2.5s fullscreen HUD auto-hide logic.

use std::time::{Duration, Instant};

pub const HOLD_SPEED_THRESHOLD: Duration = Duration::from_millis(260);
pub const HOLD_TEMP_SPEED: f64 = 2.0;
pub const SINGLE_CLICK_PAUSE_DELAY: Duration = Duration::from_millis(220);
pub const HUD_AUTO_HIDE_DELAY: Duration = Duration::from_millis(2500);
pub const DEFAULT_SEEK_STEP_SECS: f64 = 5.0;
pub const MIN_SPEED: f64 = 0.25;
pub const MAX_SPEED: f64 = 3.0;
pub const MAX_VOLUME_PCT: f64 = 150.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackSnapshot {
    pub has_media: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub paused: bool,
    pub muted: bool,
    pub volume_pct: f64,
    pub speed: f64,
    pub hwdec: Option<String>,
    pub monitor_hz: Option<f64>,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            has_media: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            paused: false,
            muted: false,
            volume_pct: 100.0,
            speed: 1.0,
            hwdec: None,
            monitor_hz: None,
        }
    }
}

impl PlaybackSnapshot {
    pub fn progress_ratio(&self) -> f32 {
        if self.duration_secs <= 0.0 {
            return 0.0;
        }
        (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
    }
}

pub fn clamp_speed(speed: f64) -> f64 {
    ((speed.clamp(MIN_SPEED, MAX_SPEED) * 100.0).round()) / 100.0
}

pub fn clamp_volume(volume_pct: f64) -> f64 {
    volume_pct.clamp(0.0, MAX_VOLUME_PCT).round()
}

pub fn format_time_secs(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_time_readout(position_secs: f64, duration_secs: f64, show_remaining: bool) -> String {
    let cur = format_time_secs(position_secs);
    if duration_secs <= 0.0 {
        return format!("{cur} / --:--");
    }
    if show_remaining {
        let rem = (duration_secs - position_secs).max(0.0);
        format!("{cur} / -{}", format_time_secs(rem))
    } else {
        format!("{cur} / {}", format_time_secs(duration_secs))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HoldSpeedAction {
    None,
    EnterTempSpeed(f64),
    RestoreSpeed(f64),
    SeekForward(f64),
}

/// Bilibili-style right-arrow handler:
/// - Short tap `→`: seeks forward by `DEFAULT_SEEK_STEP_SECS` (5s).
/// - Hold `→` (`>= 260ms`): engages temporary `2.0x` playback speed until key release,
///   then immediately restores the previous speed.
#[derive(Debug, Default)]
pub struct HoldSpeedController {
    pressed_at: Option<Instant>,
    base_speed: f64,
    active_temp_speed: bool,
}

impl HoldSpeedController {
    pub fn on_right_down(
        &mut self,
        now: Instant,
        current_speed: f64,
        is_repeat: bool,
    ) -> HoldSpeedAction {
        if !is_repeat && self.pressed_at.is_none() {
            self.pressed_at = Some(now);
            self.base_speed = current_speed;
            self.active_temp_speed = false;
            return HoldSpeedAction::None;
        }
        self.check_hold(now)
    }

    pub fn check_hold(&mut self, now: Instant) -> HoldSpeedAction {
        if let Some(t0) = self.pressed_at
            && !self.active_temp_speed
            && now.saturating_duration_since(t0) >= HOLD_SPEED_THRESHOLD
        {
            self.active_temp_speed = true;
            return HoldSpeedAction::EnterTempSpeed(HOLD_TEMP_SPEED);
        }
        HoldSpeedAction::None
    }

    pub fn on_right_up(&mut self) -> HoldSpeedAction {
        let Some(_) = self.pressed_at.take() else {
            return HoldSpeedAction::None;
        };
        if self.active_temp_speed {
            self.active_temp_speed = false;
            HoldSpeedAction::RestoreSpeed(self.base_speed)
        } else {
            HoldSpeedAction::SeekForward(DEFAULT_SEEK_STEP_SECS)
        }
    }

    /// Cancels any active hold (e.g. on window deactivation / focus blur), restoring
    /// `base_speed` without falsely triggering a short-tap +5s seek.
    pub fn cancel(&mut self) -> HoldSpeedAction {
        self.pressed_at = None;
        if self.active_temp_speed {
            self.active_temp_speed = false;
            HoldSpeedAction::RestoreSpeed(self.base_speed)
        } else {
            HoldSpeedAction::None
        }
    }

    pub fn is_holding_temp_speed(&self) -> bool {
        self.active_temp_speed
    }
}

/// PotPlayer-style single-click vs double-click disambiguator for the video canvas.
/// Uses epoch tokens with a dedicated one-shot timer (zero short-interval polling).
#[derive(Debug, Default)]
pub struct ClickDisambiguator {
    pending_epoch: Option<u64>,
    next_epoch: u64,
}

impl ClickDisambiguator {
    /// Schedules a pending single-click play/pause toggle and returns its epoch token.
    pub fn schedule_single(&mut self) -> u64 {
        self.next_epoch = self.next_epoch.wrapping_add(1);
        let epoch = self.next_epoch;
        self.pending_epoch = Some(epoch);
        epoch
    }

    /// Cancels any pending single-click toggle (e.g. on double-click, overlay dismiss, or blur).
    pub fn cancel(&mut self) {
        self.pending_epoch = None;
    }

    /// Consumes the pending single-click only if `epoch` is still active.
    pub fn fire_if_matching(&mut self, epoch: u64) -> bool {
        if self.pending_epoch == Some(epoch) {
            self.pending_epoch = None;
            true
        } else {
            false
        }
    }
}

/// Tracks pointer/keyboard activity for 2.5s HUD auto-hide in fullscreen / window-fill modes.
#[derive(Debug)]
pub struct HudAutoHide {
    last_activity: Instant,
}

impl Default for HudAutoHide {
    fn default() -> Self {
        Self {
            last_activity: Instant::now(),
        }
    }
}

impl HudAutoHide {
    pub fn with_instant(now: Instant) -> Self {
        Self { last_activity: now }
    }

    pub fn bump(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Returns whether floating glass HUD should remain visible at `now`.
    /// When this returns `false`, the renderer clears `blur_rects` so Dual-Kawase GPU cost is 0.
    pub fn is_hud_visible(
        &self,
        now: Instant,
        glass_hud_mode: bool,
        paused: bool,
        pinned_open: bool,
    ) -> bool {
        if !glass_hud_mode || paused || pinned_open {
            return true;
        }
        now.saturating_duration_since(self.last_activity) < HUD_AUTO_HIDE_DELAY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_time_handles_minutes_and_hours() {
        assert_eq!(format_time_secs(0.0), "00:00");
        assert_eq!(format_time_secs(252.9), "04:12");
        assert_eq!(format_time_secs(3665.0), "01:01:05");
        assert_eq!(format_time_readout(252.0, 1420.0, false), "04:12 / 23:40");
        assert_eq!(format_time_readout(252.0, 1420.0, true), "04:12 / -19:28");
    }

    #[test]
    fn hold_right_engages_2x_and_short_tap_seeks_5s() {
        let mut ctrl = HoldSpeedController::default();
        let t0 = Instant::now();

        // Short tap (< 260ms) -> seeks forward 5s
        assert_eq!(ctrl.on_right_down(t0, 1.0, false), HoldSpeedAction::None);
        assert_eq!(
            ctrl.on_right_up(),
            HoldSpeedAction::SeekForward(DEFAULT_SEEK_STEP_SECS)
        );

        // Long hold (>= 260ms) -> 2.0x then restores 1.25x on release
        assert_eq!(ctrl.on_right_down(t0, 1.25, false), HoldSpeedAction::None);
        assert_eq!(
            ctrl.on_right_down(t0 + Duration::from_millis(300), 1.25, true),
            HoldSpeedAction::EnterTempSpeed(2.0)
        );
        assert!(ctrl.is_holding_temp_speed());
        assert_eq!(ctrl.on_right_up(), HoldSpeedAction::RestoreSpeed(1.25));
        assert!(!ctrl.is_holding_temp_speed());

        // Window blur while holding 2.0x restores base speed without seeking
        assert_eq!(ctrl.on_right_down(t0, 1.5, false), HoldSpeedAction::None);
        assert_eq!(
            ctrl.check_hold(t0 + Duration::from_millis(300)),
            HoldSpeedAction::EnterTempSpeed(2.0)
        );
        assert_eq!(ctrl.cancel(), HoldSpeedAction::RestoreSpeed(1.5));
        assert!(!ctrl.is_holding_temp_speed());
    }

    #[test]
    fn hud_auto_hides_only_while_playing_in_glass_mode_after_2_5s() {
        let t0 = Instant::now();
        let hide = HudAutoHide::with_instant(t0);
        let t_after = t0 + Duration::from_secs(3);

        assert!(hide.is_hud_visible(t_after, false, false, false));
        assert!(hide.is_hud_visible(t_after, true, true, false));
        assert!(hide.is_hud_visible(t_after, true, false, true));
        assert!(hide.is_hud_visible(t0 + Duration::from_secs(1), true, false, false));
        assert!(!hide.is_hud_visible(t_after, true, false, false));
    }

    #[test]
    fn click_disambiguator_cancels_on_double_click_or_blur() {
        let mut cd = ClickDisambiguator::default();
        let e1 = cd.schedule_single();
        assert!(cd.fire_if_matching(e1));
        assert!(!cd.fire_if_matching(e1));

        let e2 = cd.schedule_single();
        cd.cancel();
        assert!(!cd.fire_if_matching(e2));

        let e3 = cd.schedule_single();
        let e4 = cd.schedule_single();
        assert!(!cd.fire_if_matching(e3));
        assert!(cd.fire_if_matching(e4));
    }
}
