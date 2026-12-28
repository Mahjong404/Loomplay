//! Automated Phase 1 acceptance gate verification helpers (invoked only via `--verify-phase1`).

use gpui::{AsyncApp, WeakEntity};
use gpui_renderer_d3d11::video_layer;
use loom_mpv::engine::MpvEngine;
use loom_player_ui::shell::PlayerShellView;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{
    Arc,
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

#[allow(clippy::too_many_arguments)]
pub async fn run_verification(
    cx: &mut AsyncApp,
    cfg: VerifyConfig,
    engine: Arc<MpvEngine>,
    view: WeakEntity<PlayerShellView>,
    hwnd_raw: isize,
    t_launch: Instant,
    first_presented_us: Arc<AtomicU64>,
) {
    let mut first_playback_time_ms = None;
    let deadline = Instant::now() + Duration::from_secs(20);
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

    // Warm up 1.5s after first truly presented frame
    cx.background_executor()
        .timer(Duration::from_millis(1500))
        .await;
    let _ = video_layer::take_blur_cpu_costs_us();
    let _ = video_layer::take_blur_gpu_costs_us();
    let _ = video_layer::take_present_intervals_ms();

    let mem_start = sample_process();
    let d0 = engine.frame_drop_count();
    let v0 = engine.vo_delayed_frame_count();
    let draws0 = view.read_with(cx, |v, _| v.draws()).unwrap_or(0);
    let t0 = Instant::now();

    if cfg.mode == "resilience" {
        // Exercise dynamic resize across multiple resolutions (including while paused) + Device Lost
        let sizes = [
            (1920u32, 1080u32),
            (960, 540),
            (2560, 1440),
            (1280, 720),
            (1600, 900),
        ];
        for &(w, h) in &sizes {
            if let Some((dev, _, _)) = video_layer::get_window_device(hwnd_raw) {
                engine.request_resize(dev, w, h);
            }
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
        }
        // Pause, resize while paused, verify paused re-render, then inject Device Lost recovery
        let _ = engine.set_paused(true);
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        if let Some((dev, _, _)) = video_layer::get_window_device(hwnd_raw) {
            engine.request_resize(dev, 1440, 810);
        }
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        let _ = engine.set_paused(false);
        if let Some((dev, _, _)) = video_layer::get_window_device(hwnd_raw) {
            engine.recover_device_lost(dev);
        }
        cx.background_executor()
            .timer(Duration::from_secs_f64(cfg.secs.max(3.0)))
            .await;
    } else {
        cx.background_executor()
            .timer(Duration::from_secs_f64(cfg.secs))
            .await;
    }

    let dt = t0.elapsed().as_secs_f64();
    let mem_end = sample_process();
    let mut blur_gpu = video_layer::take_blur_gpu_costs_us();
    let mut pres_ms = video_layer::take_present_intervals_ms();
    let d1 = engine.frame_drop_count();
    let v1 = engine.vo_delayed_frame_count();
    let draws1 = view.read_with(cx, |v, _| v.draws()).unwrap_or(0);
    let hwdec_current = engine.hwdec_current();
    let est_vf_fps = engine.estimated_vf_fps().map(round2);
    let est_display_fps = engine.estimated_display_fps().map(round2);

    let mut episode_switches_done = 0u32;
    let mut mem_after_switches = None;
    if cfg.episode_switches > 0 {
        for _ in 0..cfg.episode_switches {
            if engine.load_file(&cfg.media_path).is_ok() {
                episode_switches_done += 1;
            }
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
        }
        cx.background_executor()
            .timer(Duration::from_millis(1500))
            .await;
        mem_after_switches = Some(sample_process());
    }

    let mb_stats = engine.mailbox_stats();
    let resizes_completed = engine.resizes_completed();
    let recoveries_completed = engine.recoveries_completed();
    let adapter_name = engine.adapter_info().name.clone();
    let adapter_luid = engine.adapter_info().luid_hex();

    // Cleanly detach video frame and shut down mpv so log flushes before scanning errors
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
    let report = Phase1GateReport {
        mode: cfg.mode,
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
        frame_drops_delta: d1 - d0,
        vo_delayed_delta: v1 - v0,
        est_vf_fps,
        est_display_fps,
        mem_start,
        mem_end,
        mem_after_switches,
        episode_switches_done,
        resizes_completed,
        recoveries_completed,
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
        "[PHASE1-GATE:{}] first_pres={:?}ms draws/s={:.1} disp_fps={:?} drops={} del={} blur_gpu_p50={:.1}us mem={:.1}->{:.1}MB switches={} resizes={} recov={} w_to={} r_to={} ab={} errs={}",
        report.mode,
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
        report.writer_timeouts,
        report.reader_timeouts,
        report.abandoned_events,
        report.log_errors.len()
    );
    cx.update(|cx| cx.quit());
}

#[derive(Serialize)]
pub struct Phase3CoexistenceReport {
    pub primary_sub_before: Option<i64>,
    pub secondary_sub_before: Option<i64>,
    pub primary_sub_after: Option<i64>,
    pub secondary_sub_after: Option<i64>,
    pub danmaku_loaded: usize,
    pub overlay_active_lines: usize,
    pub pause_freeze_exact: bool,
    pub frame_drops_delta: i64,
    pub log_errors: Vec<String>,
}

/// Phase 3 coexistence gate: Primary Sub (`sid=1`) + Secondary Sub (`secondary-sid=2`) +
/// 420 Bilibili XML danmaku via `osd-overlay` + Seek + 1.5x Speed + Pause Freeze + Live Tuning.
#[allow(clippy::too_many_arguments)]
pub async fn run_phase3_coexistence(
    cx: &mut AsyncApp,
    engine: Arc<MpvEngine>,
    view: WeakEntity<PlayerShellView>,
    hwnd_raw: isize,
    data_root: PathBuf,
    out_path: PathBuf,
    log_path: PathBuf,
) {
    use loom_player_core::danmaku::{DanmakuScheduler, DanmakuSettings, parse_bilibili_xml};

    // Wait for playback to start
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && engine.playback_time().unwrap_or(0.0) <= 0.0 {
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }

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

    // Synthesize 420 dense Bilibili XML danmaku
    let mut xml = String::from("<i>");
    for i in 0..420 {
        let t = (i as f64) * 0.015;
        let mode = if i % 20 == 0 {
            5
        } else if i % 25 == 0 {
            4
        } else {
            1
        };
        xml.push_str(&format!(
            "<d p=\"{t:.2},{mode},25,16777215,0,0,0,0\">Phase3高密度弹幕 #{i}</d>"
        ));
    }
    xml.push_str("</i>");
    let items = parse_bilibili_xml(&xml);
    let danmaku_loaded = items.len();
    let sched = DanmakuScheduler::new(items);
    let mut dm_cfg = DanmakuSettings {
        anti_overlap: false,
        area_ratio: 1.0,
        ..Default::default()
    };

    let d0 = engine.frame_drop_count();
    let mut overlay_active_lines = 0usize;

    // 1. Live playback with 420 danmaku + speed 1.5x + live style tuning
    let _ = engine.set_speed(1.5);
    for step in 0..30 {
        let pos = engine.playback_time().unwrap_or(0.0);
        if step == 10 {
            dm_cfg.enabled = false;
        } else if step == 14 {
            dm_cfg.enabled = true;
            dm_cfg.opacity = 0.65;
            dm_cfg.block_top = true;
        } else if step == 20 {
            let _ = engine.seek_absolute(5.5);
        }
        let payload = sched.render_ass_events(pos, &dm_cfg);
        overlay_active_lines = overlay_active_lines.max(payload.lines().count());
        let _ = engine.set_danmaku_overlay(&payload);
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
    }

    // 2. Pause freeze verification
    let _ = engine.set_paused(true);
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    let p1 = engine.playback_time().unwrap_or(0.0);
    let f1 = sched.render_ass_events(p1, &dm_cfg);
    let _ = engine.set_danmaku_overlay(&f1);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    let p2 = engine.playback_time().unwrap_or(0.0);
    let f2 = sched.render_ass_events(p2, &dm_cfg);
    let pause_freeze_exact = f1 == f2 && (p2 - p1).abs() < 0.05;

    let primary_sub_after = engine.primary_sub_id();
    let secondary_sub_after = engine.secondary_sub_id();
    let d1 = engine.frame_drop_count();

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

    let report = Phase3CoexistenceReport {
        primary_sub_before,
        secondary_sub_before,
        primary_sub_after,
        secondary_sub_after,
        danmaku_loaded,
        overlay_active_lines,
        pause_freeze_exact,
        frame_drops_delta: d1 - d0,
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
        "[PHASE3-GATE] sub=({:?},{:?})->({:?},{:?}) dm_loaded={} max_active={} pause_freeze={} drops={} errs={}",
        report.primary_sub_before,
        report.secondary_sub_before,
        report.primary_sub_after,
        report.secondary_sub_after,
        report.danmaku_loaded,
        report.overlay_active_lines,
        report.pause_freeze_exact,
        report.frame_drops_delta,
        report.log_errors.len()
    );
    cx.update(|cx| cx.quit());
}
