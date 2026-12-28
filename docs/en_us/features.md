# Loomplay Features

[简体中文](../zh_cn/features.md) · English

Loomplay focuses on a clean, Bilibili-style single playback page combining same-directory playlists, local danmaku, dual subtitles, and video enhancement controls.

## Playback Views & Controls

- **Five-Mode Orthogonal View State & Unified `Esc` Stack**: Supports Standard (docked 300px right sidebar + 44px danmaku shortcut bar), Wide, Window-Fill, Fullscreen, and Single-Window Mini Always-on-Top (`HWND_TOPMOST` with automatic bounds save/restore). Narrow windows collapse the docked sidebar into a floating drawer without altering the underlying layout preference. Pressing `Esc` unwinds strictly in order: text input → popover → drawer → Fullscreen → Window-Fill → Mini Always-on-Top.
- **Real-Time Video Backdrop Glass HUD**: Window-Fill, Fullscreen, and drawer overlays blur the live video surface via a 4-pass D3D11 Dual-Kawase pyramid and use theme-independent high-contrast `GlassTokens` (WCAG AA `>= 5.15:1`). During playback, the HUD auto-hides after `2.5s` of inactivity, dropping GPU blur cost strictly to `0`.
- **Responsive Timeline & Speed Controls**: The seekbar expands on hover (`3px → 6px`), highlights intro/outro intervals, supports press-and-drag live seeking (`65ms` throttle + exact release commit), and displays bounded-LRU hover thumbnails (`2s` buckets, single background worker with `CREATE_NO_WINDOW`, async backfill while stationary). Tapping `→` seeks `+5s`; holding `→` (`>= 260ms`) engages temporary `2.0x` speed and restores the prior speed on release or window focus loss.
- **Opening Media & Drag-and-Drop**: Open videos or folders from the empty state, top bar, native Win32 dialogs, CLI arguments, or by dragging videos, folders, subtitles, or danmaku files directly onto the window.

## Same-Directory Playlist & Continuity

- **Natural-Order Directory Aggregation**: Opening any video or folder scans the containing directory non-recursively for supported formats (`.mkv`, `.mp4`, `.mov`, `.avi`, `.webm`, `.flv`, `.ts`, `.m2ts`), sorts episodes naturally (`EP2` before `EP10`), and caches companion subtitle `[字]` and danmaku `[弹]` badges during scanning.
- **Full Scrolling & Filtering**: The Playlist tab renders the complete episode list with vertical scrolling (auto-scrolling the active episode into view), ascending/descending sort toggle, and live filename filtering.
- **Resume, Auto-Next & Completion Rules**:
  - Resume passes `start=<secs>` directly in mpv `loadfile` options to eliminate async load-vs-seek races; the empty state offers a one-click "Continue Watching" pill for the latest unfinished video.
  - Reaching `>= 92%` progress, skipping the outro, or reaching natural EOF marks the episode completed. With Auto-Next enabled, both natural EOF and skip-outro advance to the next episode and explicitly unpause playback.
  - Rewatching a completed episode from the start (or seeking back into `< 5%`) resets its `completed` flag so progress tracking resumes cleanly.
- **Per-Video Preference Memory**: Optionally remembers per-video audio track, primary/secondary subtitles, upscaler preset, and intro/outro markers (controlled by the Enhance panel toggle), restoring track selections once mpv finishes loading and enumerating tracks.

## Conflict-Free Local Danmaku & Dual Subtitles

- **Dedicated `osd-overlay` Pipeline**: Local danmaku renders via mpv `osd-overlay` (`format=ass-events`, `1920×1080` logical canvas), never touching `sid` or `secondary-sid`.
- **Companion File Precedence**: Auto-loads same-stem `.xml` (Bilibili format) or `*.danmaku.ass` as local danmaku; same-stem `.ass` / `.ssa` / `.srt` / `.sup` / `.vtt` strictly default to external subtitles. Manual loading supports both `.xml` and `.ass` danmaku files.
- **Full Tuning & Searchable Timeline**: Supports instant `D` toggle with reliable `format=none` screen clearing, exact pause freeze, speed/seek recomputation, anti-overlap lanes, opacity, display area, font scale, speed, type/color filters, custom keyword filter chips, and a full-file searchable scrollable jump-to-time list.
- **Dual-Subtitle & Audio Popovers**: Bottom-bar popovers switch primary (`sid`) and secondary (`secondary-sid`) subtitles, adjust subtitle delay (`±0.1s`), load external subtitles, and switch audio tracks (`aid`).

## Video Enhancement & Diagnostics

- **Mutually Exclusive 2× Upscalers & Honest Status**: Provides Native, Anime Light (Anime4K M), Anime High (Anime4K UL), ArtCNN, CuNNy, and FSRCNNX presets without stacking dual 2× upscalers. Verifies `.glsl` files on disk before applying `glsl-shaders` and distinguishes Native, Missing Shader Files, Load Failed, Loaded Waiting Scale, and Loaded Scale Threshold Met (`> 1.2×` default, `> 1.3×` for CuNNy).
- **Interpolation, HDR & Color EQ**: Four idempotent interpolation parameter tuples (`Off`, `Film`, `Anime`, `SmoothLinear`) with automatic monitor refresh rate synchronization (`display-fps-override`) across screens; HDR tone-mapping defaulting to `auto` (`spline` / `hable` / `clip` available); color EQ reset; and intro/outro skip capsules.
- **GPU Stats Card & Screenshots**: Press `Ctrl+I` to expand the GPU & render card showing adapter name/LUID, active `hwdec`, FPS, frame drops/delays, cross-adapter warnings, and GPU preference (restart to apply). Press `S` to save screenshots to `<data_root>/screenshots/` (pure video or `window` mode including subtitles and danmaku).

See [Install](install.md) for deployment and optional external assets, and [Keys](keys.md) for all shortcuts.
