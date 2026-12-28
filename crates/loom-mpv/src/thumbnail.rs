//! Asynchronous bounded-LRU hover thumbnail extractor (zero `gpui` / zero `thumbfast.lua`).
//!
//! Runs off the main playback thread and caps memory strictly at `MAX_CACHE_ENTRIES` small PNG
//! frames (`240px` wide) quantized to 2-second buckets so timeline scrubbing stays responsive.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_THUMB_CACHE_ENTRIES: usize = 48;
pub const THUMB_BUCKET_SECS: u64 = 2;
pub const THUMB_DEBOUNCE: Duration = Duration::from_millis(60);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub path: PathBuf,
    pub bucket_secs: u64,
}

impl ThumbKey {
    pub fn quantize(path: &Path, secs: f64) -> Self {
        let s = secs.max(0.0).floor() as u64;
        let bucket_secs = (s / THUMB_BUCKET_SECS) * THUMB_BUCKET_SECS;
        Self {
            path: path.to_path_buf(),
            bucket_secs,
        }
    }
}

/// Pure bounded-LRU map for encoded thumbnail PNG bytes.
#[derive(Debug)]
pub struct BoundedThumbLru {
    max_entries: usize,
    entries: HashMap<ThumbKey, Arc<Vec<u8>>>,
    order: VecDeque<ThumbKey>,
}

impl BoundedThumbLru {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: &ThumbKey) -> Option<Arc<Vec<u8>>> {
        let val = self.entries.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
            self.order.push_back(key.clone());
        }
        Some(val)
    }

    pub fn insert(&mut self, key: ThumbKey, bytes: Arc<Vec<u8>>) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), bytes);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.entries.len() >= self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.entries.insert(key.clone(), bytes);
        self.order.push_back(key);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

struct ThumbPipelineInner {
    cache: BoundedThumbLru,
    in_flight: Option<ThumbKey>,
    last_request_at: Option<Instant>,
}

/// Non-blocking thumbnail cache with 60ms debounce and isolated background extraction.
pub struct ThumbnailService {
    inner: Arc<Mutex<ThumbPipelineInner>>,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(ThumbPipelineInner {
                cache: BoundedThumbLru::new(MAX_THUMB_CACHE_ENTRIES),
                in_flight: None,
                last_request_at: None,
            })),
        }
    }
}

impl ThumbnailService {
    /// Looks up a quantized thumbnail immediately; if absent and debounce elapsed, schedules
    /// one lightweight background extraction without blocking the UI or main mpv thread.
    pub fn lookup_or_request(&self, path: &Path, secs: f64) -> Option<Arc<Vec<u8>>> {
        let key = ThumbKey::quantize(path, secs);
        let mut g = self.inner.lock().unwrap();
        if let Some(hit) = g.cache.get(&key) {
            return Some(hit);
        }
        let now = Instant::now();
        if g.in_flight.as_ref() == Some(&key) {
            return None;
        }
        if g.last_request_at
            .is_some_and(|t| now.saturating_duration_since(t) < THUMB_DEBOUNCE)
        {
            return None;
        }
        g.in_flight = Some(key.clone());
        g.last_request_at = Some(now);
        drop(g);

        let inner = self.inner.clone();
        std::thread::spawn(move || {
            let extracted = extract_thumbnail_png(&key.path, key.bucket_secs);
            let mut g = inner.lock().unwrap();
            if let Some(bytes) = extracted {
                g.cache.insert(key.clone(), Arc::new(bytes));
            }
            if g.in_flight.as_ref() == Some(&key) {
                g.in_flight = None;
            }
        });
        None
    }
}

fn extract_thumbnail_png(path: &Path, secs: u64) -> Option<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &secs.to_string(),
            "-i",
        ])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=240:-1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if output.status.success() && !output.stdout.is_empty() {
        Some(output.stdout)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_oldest_and_quantizes_two_second_buckets() {
        let mut lru = BoundedThumbLru::new(2);
        let p = Path::new("ep01.mkv");
        let k1 = ThumbKey::quantize(p, 1.9);
        assert_eq!(k1.bucket_secs, 0);
        let k2 = ThumbKey::quantize(p, 2.1);
        assert_eq!(k2.bucket_secs, 2);
        let k3 = ThumbKey::quantize(p, 5.9);
        assert_eq!(k3.bucket_secs, 4);

        lru.insert(k1.clone(), Arc::new(vec![1]));
        lru.insert(k2.clone(), Arc::new(vec![2]));
        // Touch k1 so k2 becomes least-recently-used
        assert_eq!(lru.get(&k1).as_deref().map(Vec::as_slice), Some(&[1][..]));
        lru.insert(k3.clone(), Arc::new(vec![3]));

        assert_eq!(lru.len(), 2);
        assert!(lru.get(&k2).is_none());
        assert!(lru.get(&k1).is_some());
        assert!(lru.get(&k3).is_some());
    }
}
