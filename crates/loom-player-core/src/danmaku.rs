//! Conflict-free danmaku model, Bilibili `.xml` / `.ass` parser, filtering, and
//! active-window `osd-overlay` (`ass-events`) layout scheduler.
//!
//! Completely decoupled from mpv `sid` / `secondary-sid` subtitle tracks.

use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub const DANMAKU_PLAYFIELD_W: f64 = 1920.0;
pub const DANMAKU_PLAYFIELD_H: f64 = 1080.0;
const BASE_SCROLL_DURATION_SECS: f64 = 8.0;
const FIXED_DURATION_SECS: f64 = 4.0;
const BASE_FONT_SIZE: f64 = 38.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanmakuMode {
    Scroll,
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DanmakuItem {
    pub start_secs: f64,
    pub mode: DanmakuMode,
    pub font_size: f32,
    /// RGB 24-bit color (`0xRRGGBB`).
    pub color_rgb: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DanmakuSettings {
    pub enabled: bool,
    /// `0.10..=1.0`
    pub opacity: f32,
    /// `0.25 | 0.50 | 0.75 | 1.0`
    pub area_ratio: f32,
    /// `0.5..=2.0`
    pub font_scale: f32,
    /// `0.5..=2.0`
    pub speed_multiplier: f32,
    pub anti_overlap: bool,
    pub block_scroll: bool,
    pub block_top: bool,
    pub block_bottom: bool,
    pub block_color: bool,
    pub keyword_filters: Vec<String>,
}

impl Default for DanmakuSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            opacity: 0.85,
            area_ratio: 0.75,
            font_scale: 1.0,
            speed_multiplier: 1.0,
            anti_overlap: true,
            block_scroll: false,
            block_top: false,
            block_bottom: false,
            block_color: false,
            keyword_filters: Vec::new(),
        }
    }
}

impl DanmakuSettings {
    pub fn allows(&self, item: &DanmakuItem) -> bool {
        if !self.enabled {
            return false;
        }
        match item.mode {
            DanmakuMode::Scroll if self.block_scroll => return false,
            DanmakuMode::Top if self.block_top => return false,
            DanmakuMode::Bottom if self.block_bottom => return false,
            _ => {}
        }
        if self.block_color && item.color_rgb != 0xFF_FFFF {
            return false;
        }
        if !self.keyword_filters.is_empty() {
            let lower = item.text.to_ascii_lowercase();
            for kw in &self.keyword_filters {
                let k = kw.trim();
                if !k.is_empty() && lower.contains(&k.to_ascii_lowercase()) {
                    return false;
                }
            }
        }
        true
    }
}

fn unescape_xml(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Parses Bilibili `.xml` danmaku (`<d p="time,mode,size,color,...">text</d>`).
pub fn parse_bilibili_xml(xml: &str) -> Vec<DanmakuItem> {
    let mut items = Vec::new();
    let mut rest = xml;

    while let Some(d_pos) = rest.find("<d ") {
        rest = &rest[d_pos + 3..];
        let Some(p_start) = rest.find("p=\"") else {
            break;
        };
        let after_p = &rest[p_start + 3..];
        let Some(p_end) = after_p.find('"') else {
            break;
        };
        let p_attr = &after_p[..p_end];
        let after_attr = &after_p[p_end + 1..];
        let Some(gt) = after_attr.find('>') else {
            break;
        };
        let after_gt = &after_attr[gt + 1..];
        let Some(close) = after_gt.find("</d>") else {
            break;
        };
        let text = unescape_xml(after_gt[..close].trim());
        rest = &after_gt[close + 4..];

        if text.is_empty() {
            continue;
        }
        let parts: Vec<&str> = p_attr.split(',').collect();
        if parts.len() < 4 {
            continue;
        }
        let Ok(start_secs) = parts[0].trim().parse::<f64>() else {
            continue;
        };
        let mode_code = parts[1].trim().parse::<u32>().unwrap_or(1);
        let mode = match mode_code {
            4 => DanmakuMode::Bottom,
            5 => DanmakuMode::Top,
            _ => DanmakuMode::Scroll,
        };
        let font_size = parts[2].trim().parse::<f32>().unwrap_or(25.0).max(12.0);
        let color_rgb = parts[3].trim().parse::<u32>().unwrap_or(0xFF_FFFF) & 0xFF_FFFF;

        items.push(DanmakuItem {
            start_secs: start_secs.max(0.0),
            mode,
            font_size,
            color_rgb,
            text,
        });
    }

    items.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    items
}

fn parse_ass_time(ts: &str) -> Option<f64> {
    let mut parts = ts.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn strip_ass_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_brace = false;
    for ch in raw.chars() {
        match ch {
            '{' => in_brace = true,
            '}' => in_brace = false,
            _ if !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\N", " ")
        .replace("\\n", " ")
        .trim()
        .to_string()
}

/// Parses user-designated `.ass` danmaku `[Events]` `Dialogue:` lines into normalized items.
pub fn parse_ass_danmaku(ass: &str) -> Vec<DanmakuItem> {
    let mut items = Vec::new();
    for line in ass.lines() {
        let Some(body) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let cols: Vec<&str> = body.splitn(10, ',').collect();
        if cols.len() < 10 {
            continue;
        }
        let Some(start_secs) = parse_ass_time(cols[1]) else {
            continue;
        };
        let raw_text = cols[9];
        let mode = if raw_text.contains("\\an8") {
            DanmakuMode::Top
        } else if raw_text.contains("\\an2") {
            DanmakuMode::Bottom
        } else {
            DanmakuMode::Scroll
        };
        let text = strip_ass_tags(raw_text);
        if text.is_empty() {
            continue;
        }
        items.push(DanmakuItem {
            start_secs: start_secs.max(0.0),
            mode,
            font_size: 25.0,
            color_rgb: 0xFF_FFFF,
            text,
        });
    }
    items.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    items
}

fn escape_ass_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('\n', " ")
}

fn estimate_text_width(text: &str, font_px: f64) -> f64 {
    let units: f64 = text
        .chars()
        .map(|c| if c.is_ascii() { 0.56 } else { 1.0 })
        .sum();
    (units * font_px).max(font_px)
}

/// Active-window deterministic danmaku renderer targeting mpv `osd-overlay` (`format=ass-events`).
///
/// Positions are derived purely from `(playback_time, settings)` so:
/// - Pausing freezes all on-screen danmaku at exact pixel positions with zero drift.
/// - Speed changes naturally scale movement with `playback_time`.
/// - Seeking clears stale danmaku and recomputes the exact visible window instantaneously.
#[derive(Debug, Default)]
pub struct DanmakuScheduler {
    items: Vec<DanmakuItem>,
}

impl DanmakuScheduler {
    pub fn new(mut items: Vec<DanmakuItem>) -> Self {
        items.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
        Self { items }
    }

    pub fn items(&self) -> &[DanmakuItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn set_items(&mut self, mut items: Vec<DanmakuItem>) {
        items.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
        self.items = items;
    }

    /// Generates `osd-overlay` `ass-events` lines for `playback_time`.
    /// Returns an empty string when danmaku is disabled or no items are visible.
    pub fn render_ass_events(&self, playback_time: f64, settings: &DanmakuSettings) -> String {
        if !settings.enabled || self.items.is_empty() {
            return String::new();
        }
        let speed_mul = f64::from(settings.speed_multiplier.clamp(0.5, 2.0));
        let scroll_dur = BASE_SCROLL_DURATION_SECS / speed_mul;
        let max_dur = scroll_dur.max(FIXED_DURATION_SECS);

        let window_start = (playback_time - max_dur).max(0.0);
        let lo = self
            .items
            .partition_point(|item| item.start_secs < window_start);
        let hi = self
            .items
            .partition_point(|item| item.start_secs <= playback_time);
        if lo >= hi {
            return String::new();
        }

        let font_scale = f64::from(settings.font_scale.clamp(0.5, 2.0));
        let area_ratio = f64::from(settings.area_ratio.clamp(0.25, 1.0));
        let lane_height = (BASE_FONT_SIZE * font_scale * 1.28).max(28.0);
        let max_lanes = ((DANMAKU_PLAYFIELD_H * area_ratio) / lane_height)
            .floor()
            .max(1.0) as usize;
        let alpha_byte = ((1.0 - settings.opacity.clamp(0.10, 1.0)) * 255.0).round() as u8;

        // Track rightmost occupied edge per scroll lane (for anti-overlap) and fixed lane timers.
        let mut scroll_lane_right: Vec<f64> = vec![f64::NEG_INFINITY; max_lanes];
        let mut top_lane_used: Vec<bool> = vec![false; max_lanes];
        let mut bottom_lane_used: Vec<bool> = vec![false; max_lanes];

        let mut out = String::new();
        let mut rendered_count = 0usize;

        for (offset, item) in self.items[lo..hi].iter().enumerate() {
            if !settings.allows(item) {
                continue;
            }
            let elapsed = playback_time - item.start_secs;
            if elapsed < 0.0 {
                continue;
            }
            let dur = match item.mode {
                DanmakuMode::Scroll => scroll_dur,
                DanmakuMode::Top | DanmakuMode::Bottom => FIXED_DURATION_SECS,
            };
            if elapsed >= dur {
                continue;
            }

            let font_px = ((f64::from(item.font_size) / 25.0) * BASE_FONT_SIZE * font_scale)
                .clamp(18.0, 96.0);
            let width = estimate_text_width(&item.text, font_px);
            let bgr = ((item.color_rgb & 0xFF) << 16)
                | (item.color_rgb & 0xFF00)
                | ((item.color_rgb >> 16) & 0xFF);

            match item.mode {
                DanmakuMode::Scroll => {
                    let progress = elapsed / dur;
                    let x = DANMAKU_PLAYFIELD_W - progress * (DANMAKU_PLAYFIELD_W + width);
                    let right_edge = x + width + 24.0;
                    let lane = if settings.anti_overlap {
                        match scroll_lane_right.iter().position(|&r| r <= x) {
                            Some(l) => l,
                            None => continue,
                        }
                    } else {
                        (lo + offset) % max_lanes
                    };
                    scroll_lane_right[lane] = right_edge;
                    let y = 14.0 + (lane as f64) * lane_height;
                    let _ = writeln!(
                        &mut out,
                        "{{\\an7\\pos({x:.1},{y:.1})\\fs{font_px:.0}\\alpha&H{alpha_byte:02X}&\\1c&H{bgr:06X}&\\3c&H000000&\\bord2\\shad0}}{}",
                        escape_ass_text(&item.text)
                    );
                }
                DanmakuMode::Top => {
                    let lane = if settings.anti_overlap {
                        match top_lane_used.iter().position(|&used| !used) {
                            Some(l) => l,
                            None => continue,
                        }
                    } else {
                        (lo + offset) % max_lanes
                    };
                    top_lane_used[lane] = true;
                    let y = 14.0 + (lane as f64) * lane_height;
                    let cx = DANMAKU_PLAYFIELD_W * 0.5;
                    let _ = writeln!(
                        &mut out,
                        "{{\\an8\\pos({cx:.1},{y:.1})\\fs{font_px:.0}\\alpha&H{alpha_byte:02X}&\\1c&H{bgr:06X}&\\3c&H000000&\\bord2\\shad0}}{}",
                        escape_ass_text(&item.text)
                    );
                }
                DanmakuMode::Bottom => {
                    let lane = if settings.anti_overlap {
                        match bottom_lane_used.iter().position(|&used| !used) {
                            Some(l) => l,
                            None => continue,
                        }
                    } else {
                        (lo + offset) % max_lanes
                    };
                    bottom_lane_used[lane] = true;
                    let y = DANMAKU_PLAYFIELD_H - 24.0 - (lane as f64) * lane_height;
                    let cx = DANMAKU_PLAYFIELD_W * 0.5;
                    let _ = writeln!(
                        &mut out,
                        "{{\\an2\\pos({cx:.1},{y:.1})\\fs{font_px:.0}\\alpha&H{alpha_byte:02X}&\\1c&H{bgr:06X}&\\3c&H000000&\\bord2\\shad0}}{}",
                        escape_ass_text(&item.text)
                    );
                }
            }
            rendered_count += 1;
            if rendered_count >= 500 {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bilibili_xml_and_unescapes_entities() {
        let xml = r#"<i>
            <d p="12.5,1,25,16777215,0,0,0,0">前方高能 &amp; &lt;测试&gt;</d>
            <d p="5.0,5,25,16711680,0,0,0,0">顶部红字</d>
            <d p="8.0,4,25,65280,0,0,0,0">底部绿字</d>
        </i>"#;
        let items = parse_bilibili_xml(xml);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].mode, DanmakuMode::Top);
        assert_eq!(items[0].color_rgb, 0xFF0000);
        assert_eq!(items[1].mode, DanmakuMode::Bottom);
        assert_eq!(items[2].text, "前方高能 & <测试>");
    }

    #[test]
    fn filters_type_color_and_keywords_without_touching_subtitles() {
        let items = parse_bilibili_xml(
            r#"<i>
                <d p="1.0,1,25,16777215,0,0,0,0">普通白字</d>
                <d p="1.1,1,25,16711680,0,0,0,0">剧透警告</d>
                <d p="1.2,5,25,16777215,0,0,0,0">顶部弹幕</d>
            </i>"#,
        );
        let sched = DanmakuScheduler::new(items);
        let settings = DanmakuSettings {
            block_top: true,
            keyword_filters: vec!["剧透".into()],
            ..Default::default()
        };
        let ass = sched.render_ass_events(2.0, &settings);
        assert!(ass.contains("普通白字"));
        assert!(!ass.contains("剧透警告"));
        assert!(!ass.contains("顶部弹幕"));
    }

    #[test]
    fn pause_freezes_positions_and_seek_clears_stale_items() {
        let items = parse_bilibili_xml(
            r#"<i>
                <d p="1.0,1,25,16777215,0,0,0,0">第一条</d>
                <d p="50.0,1,25,16777215,0,0,0,0">五十秒后</d>
            </i>"#,
        );
        let sched = DanmakuScheduler::new(items);
        let settings = DanmakuSettings::default();

        let frame_a = sched.render_ass_events(3.0, &settings);
        let frame_b = sched.render_ass_events(3.0, &settings);
        assert_eq!(frame_a, frame_b);
        assert!(frame_a.contains("第一条"));
        assert!(!frame_a.contains("五十秒后"));

        let after_seek = sched.render_ass_events(51.0, &settings);
        assert!(!after_seek.contains("第一条"));
        assert!(after_seek.contains("五十秒后"));
    }

    #[test]
    fn renders_420_dense_danmaku_cleanly() {
        let mut items = Vec::with_capacity(420);
        for i in 0..420 {
            items.push(DanmakuItem {
                start_secs: (i as f64) * 0.015,
                mode: DanmakuMode::Scroll,
                font_size: 25.0,
                color_rgb: 0xFF_FFFF,
                text: format!("高密度弹幕 #{i}"),
            });
        }
        let sched = DanmakuScheduler::new(items);
        let settings = DanmakuSettings {
            anti_overlap: false,
            area_ratio: 1.0,
            ..Default::default()
        };
        let ass = sched.render_ass_events(6.5, &settings);
        assert_eq!(ass.lines().count(), 420);
    }
}
