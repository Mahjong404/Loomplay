//! Same-directory natural-order playlist scanning and external subtitle/danmaku classification.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "mov", "avi", "webm", "flv", "ts", "m2ts"];
const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "ssa", "srt", "sup", "vtt"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalFileKind {
    Subtitle,
    Danmaku,
    Other,
}

pub fn is_supported_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Classifies companion files unambiguously:
/// - Same-name `.ass/.ssa/.srt/.sup/.vtt` default to `ExternalFileKind::Subtitle`.
/// - `.xml` and `*.danmaku.ass` classify as `ExternalFileKind::Danmaku`.
pub fn classify_external_file(path: &Path) -> ExternalFileKind {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return ExternalFileKind::Other;
    };
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".xml") || lower.ends_with(".danmaku.ass") {
        return ExternalFileKind::Danmaku;
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && SUBTITLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
    {
        return ExternalFileKind::Subtitle;
    }
    ExternalFileKind::Other
}

/// Natural sort comparison (e.g. `EP2.mkv` < `EP10.mkv`, `02` < `10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ca), Some(&cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let num_ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if num_ord != Ordering::Equal {
                    return num_ord;
                }
                let len_ord = na.len().cmp(&nb.len());
                if len_ord != Ordering::Equal {
                    return len_ord;
                }
            }
            (Some(&ca), Some(&cb)) => {
                let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ia.next();
                ib.next();
            }
        }
    }
}

/// Scans a directory non-recursively for supported video files sorted in natural order.
pub fn scan_directory_episodes(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && is_supported_video(&path) {
            files.push(path);
        }
    }
    files.sort_by(|a, b| {
        let fa = a.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let fb = b.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        natural_cmp(fa, fb)
    });
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_handles_episode_numbers() {
        let mut names = ["EP10.mkv", "EP2.mkv", "EP1.mkv", "EP03.mkv"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["EP1.mkv", "EP2.mkv", "EP03.mkv", "EP10.mkv"]);
    }

    #[test]
    fn same_name_ass_defaults_to_subtitle_not_danmaku() {
        assert_eq!(
            classify_external_file(Path::new("EP03.ass")),
            ExternalFileKind::Subtitle
        );
        assert_eq!(
            classify_external_file(Path::new("EP03.danmaku.ass")),
            ExternalFileKind::Danmaku
        );
        assert_eq!(
            classify_external_file(Path::new("EP03.xml")),
            ExternalFileKind::Danmaku
        );
    }
}
