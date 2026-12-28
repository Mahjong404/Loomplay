//! Asynchronous bounded-LRU hover thumbnail extractor (zero `gpui` / zero `thumbfast.lua`).
//!
//! Runs on a single dedicated worker thread that coalesces rapid timeline scrubbing to the
//! latest hover bucket, sets `CREATE_NO_WINDOW` on Windows (zero console flashes), notifies
//! the UI immediately when a frame finishes extracting, and caps memory strictly at
//! `MAX_CACHE_ENTRIES` small PNG frames (`240px` wide).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
    /// Latest coalesced hover request waiting for the single worker thread.
    pending: Option<ThumbKey>,
    /// Key currently being extracted by the worker thread.
    in_flight: Option<ThumbKey>,
    last_request_at: Option<Instant>,
    shutdown: bool,
}

/// Resolves `ffmpeg.exe` in strict priority order:
/// 1. `<exe_dir>/ffmpeg.exe` (bundled portable package)
/// 2. `<data_root>/bin/ffmpeg.exe` (isolated Loomplay data root)
/// 3. `ffmpeg` on system `PATH`
pub fn resolve_ffmpeg_executable(data_root: Option<&Path>) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundled = dir.join("ffmpeg.exe");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    if let Some(root) = data_root {
        let local = root.join("bin").join("ffmpeg.exe");
        if local.is_file() {
            return Some(local);
        }
    }
    // Probe PATH without flashing a console window.
    let mut probe = Command::new("ffmpeg");
    probe.arg("-version");
    #[cfg(windows)]
    probe.creation_flags(CREATE_NO_WINDOW);
    if probe
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        Some(PathBuf::from("ffmpeg"))
    } else {
        None
    }
}

/// Non-blocking thumbnail cache with single-worker concurrency bound, request coalescing,
/// 60ms debounce, and async completion notifications to repaint stationary hover cards.
pub struct ThumbnailService {
    inner: Arc<(Mutex<ThumbPipelineInner>, Condvar)>,
    ffmpeg_available: Arc<AtomicBool>,
    ready_rx: async_channel::Receiver<(ThumbKey, Arc<Vec<u8>>)>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ThumbnailService {
    pub fn new(data_root: Option<PathBuf>) -> Self {
        let ffmpeg_bin = resolve_ffmpeg_executable(data_root.as_deref());
        let ffmpeg_available = Arc::new(AtomicBool::new(ffmpeg_bin.is_some()));
        let inner = Arc::new((
            Mutex::new(ThumbPipelineInner {
                cache: BoundedThumbLru::new(MAX_THUMB_CACHE_ENTRIES),
                pending: None,
                in_flight: None,
                last_request_at: None,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let (ready_tx, ready_rx) = async_channel::bounded::<(ThumbKey, Arc<Vec<u8>>)>(8);

        let worker = if let Some(ffmpeg_path) = ffmpeg_bin {
            let shared = inner.clone();
            let avail = ffmpeg_available.clone();
            std::thread::Builder::new()
                .name("loomplay-thumb-worker".to_string())
                .spawn(move || {
                    loop {
                        let key = {
                            let (lock, cvar) = &*shared;
                            let mut g = lock.lock().unwrap();
                            loop {
                                if g.shutdown {
                                    return;
                                }
                                if let Some(next_ready) = g.last_request_at
                                    && g.pending.is_some()
                                {
                                    let elapsed = next_ready.elapsed();
                                    if elapsed < THUMB_DEBOUNCE {
                                        let wait = THUMB_DEBOUNCE - elapsed;
                                        let (guard, _) = cvar.wait_timeout(g, wait).unwrap();
                                        g = guard;
                                        continue;
                                    }
                                }
                                if let Some(next) = g.pending.take() {
                                    g.in_flight = Some(next.clone());
                                    break next;
                                }
                                g = cvar.wait(g).unwrap();
                            }
                        };

                        let extracted =
                            extract_thumbnail_png(&ffmpeg_path, &key.path, key.bucket_secs);
                        let mut g = shared.0.lock().unwrap();
                        if g.in_flight.as_ref() == Some(&key) {
                            g.in_flight = None;
                        }
                        match extracted {
                            ExtractResult::Png(bytes) => {
                                let arc = Arc::new(bytes);
                                g.cache.insert(key.clone(), arc.clone());
                                drop(g);
                                let _ = ready_tx.try_send((key, arc));
                            }
                            ExtractResult::MissingBinary => {
                                avail.store(false, Ordering::Release);
                                g.pending = None;
                                return;
                            }
                            ExtractResult::Failed => {}
                        }
                    }
                })
                .ok()
        } else {
            None
        };

        Self {
            inner,
            ffmpeg_available,
            ready_rx,
            worker: Mutex::new(worker),
        }
    }

    pub fn is_available(&self) -> bool {
        self.ffmpeg_available.load(Ordering::Acquire)
    }

    /// Channel delivering freshly extracted `(ThumbKey, PNG bytes)` so UI can update a
    /// stationary hover preview immediately without requiring another mouse move.
    pub fn ready_rx(&self) -> async_channel::Receiver<(ThumbKey, Arc<Vec<u8>>)> {
        self.ready_rx.clone()
    }

    /// Looks up a quantized thumbnail immediately; if absent, coalesces a single background
    /// extraction request onto the bounded worker thread.
    pub fn lookup_or_request(&self, path: &Path, secs: f64) -> Option<Arc<Vec<u8>>> {
        let key = ThumbKey::quantize(path, secs);
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap();
        if let Some(hit) = g.cache.get(&key) {
            return Some(hit);
        }
        if !self.ffmpeg_available.load(Ordering::Acquire) {
            return None;
        }
        if g.in_flight.as_ref() == Some(&key) || g.pending.as_ref() == Some(&key) {
            return None;
        }
        g.last_request_at = Some(Instant::now());
        g.pending = Some(key);
        cvar.notify_one();
        None
    }
}

impl Drop for ThumbnailService {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.inner;
        lock.lock().unwrap().shutdown = true;
        cvar.notify_all();
        if let Some(handle) = self.worker.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

enum ExtractResult {
    Png(Vec<u8>),
    MissingBinary,
    Failed,
}

fn extract_thumbnail_png(ffmpeg_path: &Path, path: &Path, secs: u64) -> ExtractResult {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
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
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    match cmd.output() {
        Ok(output) if output.status.success() && !output.stdout.is_empty() => {
            ExtractResult::Png(output.stdout)
        }
        Ok(_) => ExtractResult::Failed,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => ExtractResult::MissingBinary,
        Err(_) => ExtractResult::Failed,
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
