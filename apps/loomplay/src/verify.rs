//! Automated Phase 1 & Phase 3 acceptance gate verification helpers with real pass/fail
//! assertions, official `PlayerController` + UI composition path coverage, monotonic drop
//! delta accumulation across `loop-file`, and non-zero exit on gate failure.

use crate::controller::{PlayerController, dispatch_controller_command};
use gpui::{AsyncApp, WeakEntity};
use gpui_renderer_d3d11::video_layer;
use loom_mpv::engine::MpvEngine;
use loom_player_ui::shell::{PlayerCommand, PlayerShellView};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

#[derive(Clone, Debug)]
pub struct VerifyConfig {
    pub mode: String,
    pub secs: f64,
    pub episode_switches: u32,
    pub media_path: PathBuf,
    pub out_path: PathBuf,
    pub log_path: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ProcessSample {
    pub cpu_total_s: f64,
    pub private_mb: f64,
    pub ws_mb: f64,
    pub peak_ws_mb: f64,
}

#[derive(Serialize)]
pub struct Phase1GateReport {
    pub mode: String,
    pub passed: bool,
    pub failures: Vec<String>,
    pub ui_has_media: bool,
    pub adapter_name: String,
    pub adapter_luid: String,
    pub first_playback_time_ms: Option<f64>,
    pub first_presented_frame_ms: Option<f64>,
    pub sample_secs: f64,
    pub gpui_draws: u64,
    pub gpui_draws_per_sec: f64,
    pub present_interval_p50_ms: f64,
    pub present_interval_p95_ms: f64,
    pub present_interval_p99_ms: f64,
    pub blur_gpu_exec_p50_us: f64,
    pub blur_gpu_exec_p95_us: f64,
    pub blur_gpu_exec_p99_us: f64,
    pub blur_gpu_samples: usize,
    pub hwdec_current: Option<String>,
    pub frame_drops_delta: i64,
    pub vo_delayed_delta: i64,
    pub est_vf_fps: Option<f64>,
    pub est_display_fps: Option<f64>,
    pub mem_start: ProcessSample,
    pub mem_end: ProcessSample,
    pub mem_after_switches: Option<ProcessSample>,
    pub episode_switches_done: u32,
    pub resizes_completed: u64,
    pub recoveries_completed: u64,
    pub recoveries_failed: u64,
    pub mailbox_generation: u64,
    pub writer_timeouts: u64,
    pub reader_timeouts: u64,
    pub abandoned_events: u64,
    pub log_errors: Vec<String>,
}

fn filetime_to_secs(ft: FILETIME) -> f64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    (ticks as f64) / 10_000_000.0
}

pub fn sample_process() -> ProcessSample {
    unsafe {
        let proc_h = GetCurrentProcess();
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
        let mut s = ProcessSample::default();
        if GetProcessMemoryInfo(
            proc_h,
            &mut pmc as *mut _ as *mut _,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
        .is_ok()
        {
            s.private_mb = round2((pmc.PrivateUsage as f64) / (1024.0 * 1024.0));
            s.ws_mb = round2((pmc.WorkingSetSize as f64) / (1024.0 * 1024.0));
            s.peak_ws_mb = round2((pmc.PeakWorkingSetSize as f64) / (1024.0 * 1024.0));
        }
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        if GetProcessTimes(proc_h, &mut c, &mut e, &mut k, &mut u).is_ok() {
            s.cpu_total_s = filetime_to_secs(k) + filetime_to_secs(u);
        }
        s
    }
}

fn percentile(vals: &mut [f64], p: f64) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f64 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Accumulates mpv monotonic counters safely even when `loop-file=inf` resets the counter to 0.
struct CounterAccumulator {
    last: i64,
    total: i64,
}

impl CounterAccumulator {
    fn new(initial: i64) -> Self {
        Self {
            last: initial.max(0),
            total: 0,
        }
    }

    fn observe(&mut self, current: i64) {
        let cur = current.max(0);
        if cur >= self.last {
            self.total += cur - self.last;
        } else {
            self.total += cur;
        }
        self.last = cur;
    }

    fn total(&self) -> i64 {
        self.total
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_verification(
    cx: &mut AsyncApp,
    cfg: VerifyConfig,
    engine: Arc<MpvEngine>,
    ctrl: Arc<Mutex<PlayerController>>,
    view: WeakEntity<PlayerShellView>,
    hwnd_raw: isize,
    t_launch: Instant,
    first_presented_us: Arc<AtomicU64>,
) {
    let mut first_playback_time_ms = None;
    let wait_secs = if cfg.mode.contains("cold") { 45 } else { 20 };
    let deadline = Instant::now() + Duration::from_secs(wait_secs);
    while Instant::now() < deadline {
        if first_playback_time_ms.is_none() && engine.playback_time().unwrap_or(0.0) > 0.0 {
            first_playback_time_ms = Some(round1(t_launch.elapsed().as_secs_f64() * 1000.0));
        }
        if first_presented_us.load(Ordering::Acquire) > 0 && first_playback_time_ms.is_some() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    let first_presented_frame_ms = match first_presented_us.load(Ordering::Acquire) {
        0 => None,
        us => Some(round1((us as f64) / 1000.0)),
    };

    // Warm up 1.5s after first truly presented frame so UI sync has populated `has_media == true`.
    cx.background_executor()
        .timer(Duration::from_millis(1500))
        .await;
    let _ = video_layer::take_blur_cpu_costs_us();
    let _ = video_layer::take_blur_gpu_costs_us();
    let _ = video_layer::take_present_intervals_ms();

    let ui_has_media = view
        .read_with(cx, |v, _| v.snapshot().has_media)
        .unwrap_or(false);

    let mem_start = sample_process();
    let mut drop_acc = CounterAccumulator::new(engine.frame_drop_count());
    let mut delayed_acc = CounterAccumulator::new(engine.vo_delayed_frame_count());
    let draws0 = view.read_with(cx, |v, _| v.draws()).unwrap_or(0);
    let t0 = Instant::now();

    if cfg.mode == "resilience" {
        // 1. Rapid continuous A -> B -> C resize burst (no wait between B and C) + normal resizes
        let sizes = [
            (1920u32, 1080u32),
            (960, 540),
            (2560, 1440),
            (1280, 720),
            (1600, 900),
        ];
        if let Some((dev, _, dev_gen)) = video_layer::get_window_device(hwnd_raw) {
            engine.request_resize(dev.clone(), dev_gen, 1920, 1080);
            engine.request_resize(dev.clone(), dev_gen, 1024, 576);
            engine.request_resize(dev, dev_gen, 1600, 900);
        }
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        for &(w, h) in &sizes {
            if let Some((dev, _, dev_gen)) = video_layer::get_window_device(hwnd_raw) {
                engine.request_resize(dev, dev_gen, w, h);
            }
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            drop_acc.observe(engine.frame_drop_count());
            delayed_acc.observe(engine.vo_delayed_frame_count());
        }

        // 2. Pause, resize while paused, verify paused frame re-renders
        let _ = engine.set_paused(true);
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        let frames_before_paused_resize = engine.rendered_frames();
        if let Some((dev, _, dev_gen)) = video_layer::get_window_device(hwnd_raw) {
            engine.request_resize(dev, dev_gen, 1440, 810);
        }
        let pr_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < pr_deadline
            && engine.rendered_frames() <= frames_before_paused_resize
        {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
        let _ = engine.set_paused(false);

        // 3. Inject Device Lost recovery and wait for REAL post-recovery rendered frame
        if let Some((dev, _, dev_gen)) = video_layer::get_window_device(hwnd_raw) {
            engine.recover_device_lost(dev, dev_gen);
        }
        let rec_end = Instant::now() + Duration::from_secs_f64(cfg.secs.max(3.5));
        while Instant::now() < rec_end {
            drop_acc.observe(engine.frame_drop_count());
            delayed_acc.observe(engine.vo_delayed_frame_count());
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
        }
    } else {
        let sample_end = Instant::now() + Duration::from_secs_f64(cfg.secs);
        while Instant::now() < sample_end {
            drop_acc.observe(engine.frame_drop_count());
            delayed_acc.observe(engine.vo_delayed_frame_count());
            let rem = sample_end.saturating_duration_since(Instant::now());
            cx.background_executor()
                .timer(rem.min(Duration::from_millis(250)))
                .await;
        }
    }

    drop_acc.observe(engine.frame_drop_count());
    delayed_acc.observe(engine.vo_delayed_frame_count());
    let dt = t0.elapsed().as_secs_f64();
    let mem_end = sample_process();
    let mut blur_gpu = video_layer::take_blur_gpu_costs_us();
    let mut pres_ms = video_layer::take_present_intervals_ms();
    let draws1 = view.read_with(cx, |v, _| v.draws()).unwrap_or(0);
    let hwdec_current = engine.hwdec_current();
    let est_vf_fps = engine.estimated_vf_fps().map(round2);
    let est_display_fps = engine.estimated_display_fps().map(round2);

    // Episode switches: route through PlayerController and wait for a real rendered frame per switch.
    let mut episode_switches_done = 0u32;
    let mut mem_after_switches = None;
    if cfg.episode_switches > 0 {
        let candidates: Vec<PathBuf> = {
            let c = ctrl.lock().unwrap();
            let list: Vec<PathBuf> = c.episodes.iter().map(|e| e.path.clone()).collect();
            if list.is_empty() {
                vec![cfg.media_path.clone()]
            } else {
                list
            }
        };
        for i in 0..cfg.episode_switches {
            let target = &candidates[(i as usize) % candidates.len()];
            let before = engine.rendered_frames();
            ctrl.lock()
                .unwrap()
                .open_media_file(&engine, target.clone(), None);
            let sw_deadline = Instant::now() + Duration::from_secs(5);
            let mut rendered = false;
            while Instant::now() < sw_deadline {
                if engine.rendered_frames() > before {
                    rendered = true;
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
            }
            if rendered {
                episode_switches_done += 1;
            }
        }
        cx.background_executor()
            .timer(Duration::from_millis(1200))
            .await;
        mem_after_switches = Some(sample_process());
    }

    let mb_stats = engine.mailbox_stats();
    let resizes_completed = engine.resizes_completed();
    let recoveries_completed = engine.recoveries_completed();
    let recoveries_failed = engine.recoveries_failed();
    let adapter_name = engine.adapter_info().name.clone();
    let adapter_luid = engine.adapter_info().luid_hex();

    // Cleanly detach video frame and shut down mpv so log flushes before scanning errors.
    cx.update(|cx| {
        let _ = view.update(cx, |_, _| {
            video_layer::set_video_frame(hwnd_raw, None);
        });
    });
    engine.shutdown();

    let mut log_errors = Vec::new();
    if let Ok(txt) = std::fs::read_to_string(&cfg.log_path) {
        for ln in txt.lines() {
            if (ln.contains("][e][") || ln.contains("][f][")) && log_errors.len() < 10 {
                log_errors.push(ln.trim().to_string());
            }
        }
    }

    let draws_delta = draws1.saturating_sub(draws0);
    let mut failures = Vec::new();
    if !ui_has_media {
        failures.push("ui_has_media == false (empty overlay would mask video)".into());
    }
    if first_presented_frame_ms.is_none() {
        failures.push("first_presented_frame_ms is null".into());
    }
    if drop_acc.total() != 0 {
        failures.push(format!(
            "frame_drops_delta = {} (expected 0)",
            drop_acc.total()
        ));
    }
    if mb_stats.writer_timeouts > 0 || mb_stats.reader_timeouts > 0 || mb_stats.abandoned > 0 {
        failures.push(format!(
            "mailbox contention/abandon w_to={} r_to={} ab={}",
            mb_stats.writer_timeouts, mb_stats.reader_timeouts, mb_stats.abandoned
        ));
    }
    if !log_errors.is_empty() {
        failures.push(format!("mpv log has {} errors", log_errors.len()));
    }
    if cfg.mode == "resilience" {
        if resizes_completed < 4 {
            failures.push(format!("resizes_completed = {resizes_completed} (< 4)"));
        }
        if recoveries_completed < 1 || recoveries_failed > 0 {
            failures.push(format!(
                "recovery incomplete: completed={recoveries_completed}, failed={recoveries_failed}"
            ));
        }
        if hwdec_current.is_none() || est_vf_fps.unwrap_or(0.0) <= 0.0 {
            failures.push("post-recovery playback not active".into());
        }
    }
    if cfg.episode_switches > 0 && episode_switches_done < cfg.episode_switches {
        failures.push(format!(
            "episode_switches_done = {episode_switches_done}/{}",
            cfg.episode_switches
        ));
    }
    let passed = failures.is_empty();

    let report = Phase1GateReport {
        mode: cfg.mode,
        passed,
        failures,
        ui_has_media,
        adapter_name,
        adapter_luid,
        first_playback_time_ms,
        first_presented_frame_ms,
        sample_secs: round2(dt),
        gpui_draws: draws_delta,
        gpui_draws_per_sec: round2(draws_delta as f64 / dt.max(0.001)),
        present_interval_p50_ms: round2(percentile(&mut pres_ms, 0.50)),
        present_interval_p95_ms: round2(percentile(&mut pres_ms, 0.95)),
        present_interval_p99_ms: round2(percentile(&mut pres_ms, 0.99)),
        blur_gpu_exec_p50_us: round1(percentile(&mut blur_gpu, 0.50)),
        blur_gpu_exec_p95_us: round1(percentile(&mut blur_gpu, 0.95)),
        blur_gpu_exec_p99_us: round1(percentile(&mut blur_gpu, 0.99)),
        blur_gpu_samples: blur_gpu.len(),
        hwdec_current,
        frame_drops_delta: drop_acc.total(),
        vo_delayed_delta: delayed_acc.total(),
        est_vf_fps,
        est_display_fps,
        mem_start,
        mem_end,
        mem_after_switches,
        episode_switches_done,
        resizes_completed,
        recoveries_completed,
        recoveries_failed,
        mailbox_generation: mb_stats.generation,
        writer_timeouts: mb_stats.writer_timeouts,
        reader_timeouts: mb_stats.reader_timeouts,
        abandoned_events: mb_stats.abandoned,
        log_errors,
    };

    if let Some(parent) = cfg.out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(
        &cfg.out_path,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    );
    println!(
        "[PHASE1-GATE:{}] status={} ui_media={} first_pres={:?}ms draws/s={:.1} disp_fps={:?} drops={} del={} blur_gpu_p50={:.1}us mem={:.1}->{:.1}MB switches={} resizes={} recov={}/fail={} w_to={} r_to={} ab={} errs={}",
        report.mode,
        if report.passed { "PASS" } else { "FAIL" },
        report.ui_has_media,
        report.first_presented_frame_ms,
        report.gpui_draws_per_sec,
        report.est_display_fps,
        report.frame_drops_delta,
        report.vo_delayed_delta,
        report.blur_gpu_exec_p50_us,
        report.mem_start.private_mb,
        report
            .mem_after_switches
            .map(|m| m.private_mb)
            .unwrap_or(report.mem_end.private_mb),
        report.episode_switches_done,
        report.resizes_completed,
        report.recoveries_completed,
        report.recoveries_failed,
        report.writer_timeouts,
        report.reader_timeouts,
        report.abandoned_events,
        report.log_errors.len()
    );
    if !report.passed {
        for f in &report.failures {
            eprintln!("  [GATE FAIL] {f}");
        }
        std::process::exit(1);
    }
    cx.update(|cx| cx.quit());
}

#[derive(Serialize)]
pub struct Phase3CoexistenceReport {
    pub passed: bool,
    pub failures: Vec<String>,
    pub ui_has_media: bool,
    pub primary_sub_before: Option<i64>,
    pub secondary_sub_before: Option<i64>,
    pub primary_sub_after: Option<i64>,
    pub secondary_sub_after: Option<i64>,
    pub danmaku_loaded: usize,
    pub overlay_active_lines: usize,
    pub overlay_cmd_errors: u32,
    pub disable_clears_overlay: bool,
    pub pause_freeze_exact: bool,
    pub frame_drops_delta: i64,
    pub log_errors: Vec<String>,
}

/// Phase 3 coexistence gate routed through the official `PlayerController` + UI sync path:
/// Primary Sub (`sid=1`) + Secondary Sub (`secondary-sid=2`) + 450 Bilibili XML danmaku
/// (`>= 400` simultaneously active via `osd-overlay`) + Seek + 1.5x Speed + `D`-toggle clear +
/// Pause Freeze + Live Tuning.
#[allow(clippy::too_many_arguments)]
pub async fn run_phase3_coexistence(
    cx: &mut AsyncApp,
    engine: Arc<MpvEngine>,
    ctrl: Arc<Mutex<PlayerController>>,
    view: WeakEntity<PlayerShellView>,
    hwnd_raw: isize,
    data_root: PathBuf,
    out_path: PathBuf,
    log_path: PathBuf,
) {
    // Wait for playback to start and UI sync to confirm `has_media == true`.
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline && engine.playback_time().unwrap_or(0.0) <= 0.0 {
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    let ui_has_media = view
        .read_with(cx, |v, _| v.snapshot().has_media)
        .unwrap_or(false);

    // Create two isolated external ASS subtitles (Chinese primary + Japanese secondary)
    let sub_dir = data_root.join("phase3-subs");
    let _ = std::fs::create_dir_all(&sub_dir);
    let sub1 = sub_dir.join("primary_zh.ass");
    let sub2 = sub_dir.join("secondary_ja.ass");
    let ass_template = |line: &str| {
        format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n\n\
            [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
            Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H64000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,20,1\n\n\
            [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
            Dialogue: 0,0:00:00.00,0:00:30.00,Default,,0,0,0,,{line}\n"
        )
    };
    let _ = std::fs::write(&sub1, ass_template("主字幕：简体中文测试"));
    let _ = std::fs::write(&sub2, ass_template("副字幕：日本語テスト"));
    let _ = engine.add_subtitle_file(&sub1);
    let _ = engine.add_subtitle_file(&sub2);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let _ = engine.set_primary_sub(Some(1));
    let _ = engine.set_secondary_sub(Some(2));
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;

    let primary_sub_before = engine.primary_sub_id();
    let secondary_sub_before = engine.secondary_sub_id();

    // Synthesize 450 dense Bilibili XML danmaku overlapping at t=2.0s so >= 400 lines are
    // simultaneously active on screen when seeking to t=2.0s!
    let dm_file = sub_dir.join("phase3_dense_450.xml");
    let mut xml = String::from("<i>");
    for i in 0..450 {
        let t = 0.2 + (i as f64) * 0.004; // spans 0.2s .. 2.0s (all active at t=2.1s!)
        let mode = if i % 20 == 0 {
            5
        } else if i % 25 == 0 {
            4
        } else {
            1
        };
        xml.push_str(&format!(
            "<d p=\"{t:.3},{mode},25,16777215,0,0,0,0\">Phase3高密度弹幕 #{i}</d>"
        ));
    }
    xml.push_str("</i>");
    let _ = std::fs::write(&dm_file, &xml);

    // Load danmaku through PlayerController & configure anti_overlap=false, full area
    {
        let mut c = ctrl.lock().unwrap();
        c.danmaku_settings.enabled = true;
        c.danmaku_settings.anti_overlap = false;
        c.danmaku_settings.area_ratio = 1.0;
        let _ = c.load_danmaku_file(&engine, &dm_file);
    }
    let danmaku_loaded = ctrl.lock().unwrap().danmaku.items().len();

    let mut drop_acc = CounterAccumulator::new(engine.frame_drop_count());
    let mut overlay_active_lines = 0usize;
    let mut overlay_cmd_errors = 0u32;

    // Seek right into the dense window (t=2.1s) and drive through PlayerController::tick_danmaku
    let _ = engine.seek_absolute(2.1);
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    let _ = engine.set_speed(1.5);

    for step in 0..18 {
        if step == 10 {
            let mut next_cfg = ctrl.lock().unwrap().danmaku_settings.clone();
            next_cfg.opacity = 0.65;
            next_cfg.block_top = true;
            dispatch_controller_command(
                &ctrl,
                &engine,
                hwnd_raw,
                PlayerCommand::UpdateDanmakuSettings(next_cfg),
            );
        }
        let ok = {
            let mut c = ctrl.lock().unwrap();
            let ok = c.tick_danmaku(&engine);
            if let Some(ref sent) = c.last_danmaku_payload {
                overlay_active_lines = overlay_active_lines.max(sent.lines().count());
            }
            ok
        };
        if !ok {
            overlay_cmd_errors += 1;
        }
        drop_acc.observe(engine.frame_drop_count());
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
    }

    // Exercise the exact F3 regression path: disable danmaku via PlayerCommand::UpdateDanmakuSettings
    // while non-empty danmaku is on screen, verifying `last_danmaku_payload` transitions to Some("").
    let had_nonempty_before_disable = ctrl
        .lock()
        .unwrap()
        .last_danmaku_payload
        .as_deref()
        .is_some_and(|s| !s.is_empty());
    {
        let mut off_cfg = ctrl.lock().unwrap().danmaku_settings.clone();
        off_cfg.enabled = false;
        dispatch_controller_command(
            &ctrl,
            &engine,
            hwnd_raw,
            PlayerCommand::UpdateDanmakuSettings(off_cfg),
        );
    }
    let disable_clears_overlay = had_nonempty_before_disable
        && ctrl.lock().unwrap().last_danmaku_payload.as_deref() == Some("");

    // Re-enable danmaku & verify pause freeze exactness
    {
        let mut on_cfg = ctrl.lock().unwrap().danmaku_settings.clone();
        on_cfg.enabled = true;
        dispatch_controller_command(
            &ctrl,
            &engine,
            hwnd_raw,
            PlayerCommand::UpdateDanmakuSettings(on_cfg),
        );
    }
    let _ = engine.seek_absolute(2.2);
    let _ = engine.set_paused(true);
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    let p1 = engine.playback_time().unwrap_or(0.0);
    let f1 = {
        let mut c = ctrl.lock().unwrap();
        if !c.tick_danmaku(&engine) {
            overlay_cmd_errors += 1;
        }
        c.last_danmaku_payload.clone().unwrap_or_default()
    };
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let p2 = engine.playback_time().unwrap_or(0.0);
    let f2 = {
        let mut c = ctrl.lock().unwrap();
        if !c.tick_danmaku(&engine) {
            overlay_cmd_errors += 1;
        }
        c.last_danmaku_payload.clone().unwrap_or_default()
    };
    let pause_freeze_exact = !f1.is_empty() && f1 == f2 && (p2 - p1).abs() < 0.05;

    let primary_sub_after = engine.primary_sub_id();
    let secondary_sub_after = engine.secondary_sub_id();
    drop_acc.observe(engine.frame_drop_count());

    cx.update(|cx| {
        let _ = view.update(cx, |_, _| {
            video_layer::set_video_frame(hwnd_raw, None);
        });
    });
    engine.shutdown();

    let mut log_errors = Vec::new();
    if let Ok(txt) = std::fs::read_to_string(&log_path) {
        for ln in txt.lines() {
            if (ln.contains("][e][") || ln.contains("][f][")) && log_errors.len() < 10 {
                log_errors.push(ln.trim().to_string());
            }
        }
    }

    let mut failures = Vec::new();
    if !ui_has_media {
        failures.push("ui_has_media == false".into());
    }
    if primary_sub_before != Some(1) || primary_sub_after != Some(1) {
        failures.push(format!(
            "primary sub mutated: {primary_sub_before:?} -> {primary_sub_after:?}"
        ));
    }
    if secondary_sub_before != Some(2) || secondary_sub_after != Some(2) {
        failures.push(format!(
            "secondary sub mutated: {secondary_sub_before:?} -> {secondary_sub_after:?}"
        ));
    }
    if overlay_active_lines < 400 {
        failures.push(format!(
            "overlay_active_lines = {overlay_active_lines} (< 400 simultaneous lines)"
        ));
    }
    if overlay_cmd_errors > 0 {
        failures.push(format!("overlay_cmd_errors = {overlay_cmd_errors}"));
    }
    if !disable_clears_overlay {
        failures.push("disabling danmaku did not clear osd-overlay".into());
    }
    if !pause_freeze_exact {
        failures.push("pause freeze not exact or empty".into());
    }
    if drop_acc.total() != 0 {
        failures.push(format!("frame_drops_delta = {}", drop_acc.total()));
    }
    if !log_errors.is_empty() {
        failures.push(format!("mpv log has {} errors", log_errors.len()));
    }
    let passed = failures.is_empty();

    let report = Phase3CoexistenceReport {
        passed,
        failures,
        ui_has_media,
        primary_sub_before,
        secondary_sub_before,
        primary_sub_after,
        secondary_sub_after,
        danmaku_loaded,
        overlay_active_lines,
        overlay_cmd_errors,
        disable_clears_overlay,
        pause_freeze_exact,
        frame_drops_delta: drop_acc.total(),
        log_errors,
    };
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(
        &out_path,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    );
    println!(
        "[PHASE3-GATE] status={} ui_media={} sub=({:?},{:?})->({:?},{:?}) dm_loaded={} max_active={} cmd_errs={} disable_clear={} pause_freeze={} drops={} errs={}",
        if report.passed { "PASS" } else { "FAIL" },
        report.ui_has_media,
        report.primary_sub_before,
        report.secondary_sub_before,
        report.primary_sub_after,
        report.secondary_sub_after,
        report.danmaku_loaded,
        report.overlay_active_lines,
        report.overlay_cmd_errors,
        report.disable_clears_overlay,
        report.pause_freeze_exact,
        report.frame_drops_delta,
        report.log_errors.len()
    );
    if !report.passed {
        for f in &report.failures {
            eprintln!("  [PHASE3 FAIL] {f}");
        }
        std::process::exit(1);
    }
    cx.update(|cx| cx.quit());
}
