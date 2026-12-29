# Loomplay Features

[简体中文](../zh_cn/features.md) · English

Loomplay focuses on a clean, Bilibili-style single playback page combining same-directory playlists, local danmaku, dual subtitles, and video enhancement controls.

## Playback Views & Controls

- **3-Mode Standalone View State & Unified `Esc` Stack**: Streamlined to Standard (single toggle to collapse/expand the 300px right sidebar; the old `44px` danmaku bar and separate Wide/Window-Fill modes are removed), Fullscreen, and Single-Window Mini Always-on-Top (`HWND_TOPMOST` with automatic bounds save/restore). Narrow windows collapse the docked sidebar into a floating drawer without altering the saved collapse preference. Pressing `Esc` unwinds strictly in order: text input → Settings modal → context menu → popover → drawer → Fullscreen → Mini Always-on-Top.
- **Dual-Layer Materials, Adjustable Opacity & Win11 `8px` Corners**: Defaults to `Acrylic` (`Glass` and `Mica` selectable) with a `0.40–0.98` background opacity slider (defaults `Acrylic 0.76`, `Glass 0.76`, `Mica 0.80` satisfy WCAG AA `>= 4.5:1`; `< 0.65` shows a low-contrast hint). Uses Win11 native `DWMWCP_ROUND` (`8px` corners and native shadow, square in fullscreen). All visible secondary overlays join `blur_rects`, while `2.5s` HUD auto-hide clears `blur_rects` strictly to `0` GPU cost.
- **Unified Bottom Control Bar (`Classic` Default / `Capsule` Optional)**: Windowed and fullscreen modes use the exact same bar geometry (`Classic` by default; redesigned centered `max 760px` / `R16` `Capsule` with Audio icon available in Settings), paired with rounded inline monochrome SVG icons.
- **Responsive Timeline, Click-to-Pause & Speed Controls**: Left-clicking the video toggles Play/Pause after a `220ms` disambiguation delay (dismissing overlays takes priority; double-click fullscreen never flashes pause). The seekbar expands on hover (`3px → 6px`, honoring `reduced_motion`) with a thumb dot, intro/outro markers, press-and-drag live seeking (`65ms` throttle), and dual-edge clamped hover thumbnails. Tap `→` seeks `+5s`; hold `→` (`>= 260ms`) engages temporary `2.0x` speed and restores prior speed on release or blur.
- **mpv-Style Context Menu & Settings Modal**: Right-click opens a hierarchical context menu (`Open / Playback / Navigate / Playlist / Enhance / Audio / Subtitle / Danmaku / View / Appearance / Tools` + `Quit Ctrl+Q`) with auto-flipping submenus. The top-bar gear opens a lightweight Settings modal managing material, opacity, control bar style, theme, left-click/double-click/motion toggles, and GPU preference. **Screenshots default to OFF** (absent from root menu, `S` disabled with a toast until enabled in Settings).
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
- **Full Tuning & Searchable Timeline**: Collapsible parameter card maximizes visible height for the timeline list; supports instant `D` toggle with reliable `format=none` screen clearing, exact pause freeze, speed/seek recomputation, anti-overlap lanes, opacity, display area, font scale, speed, type/color filters, custom keyword filter chips, and a full-file searchable scrollable jump-to-time list.
- **Dual-Subtitle, Audio & Volume Popovers**: Bottom-bar popovers switch primary (`sid`) and secondary (`secondary-sid`, scrollable) subtitles, adjust subtitle delay (`±0.1s`), load external subtitles, switch audio tracks (`aid`), and drag volume via a pure-GPUI slider.

## Video Enhancement & Diagnostics

- **Mutually Exclusive 2× Upscalers & Honest Status**: Provides Native, Anime Light (Anime4K M), Anime High (Anime4K UL), ArtCNN, CuNNy, and FSRCNNX presets without stacking dual 2× upscalers. Verifies `.glsl` files on disk before applying `glsl-shaders` and distinguishes Native, Missing Shader Files, Load Failed, Loaded Waiting Scale, and Loaded Scale Threshold Met (`> 1.2×` default, `> 1.3×` for CuNNy).
- **Interpolation, HDR & Color EQ**: Four idempotent interpolation parameter tuples (`Off`, `Film`, `Anime`, `SmoothLinear`) with automatic monitor refresh rate synchronization (`display-fps-override`) across screens; HDR tone-mapping defaulting to `auto` (`spline` / `hable` / `clip` available); interactive pure-GPUI sliders for Brightness/Contrast/Saturation/Gamma with reset; and intro/outro skip capsules.
- **GPU Stats Card & Screenshots**: Press `Ctrl+I` to expand the GPU & render card showing adapter name/LUID, active `hwdec`, FPS, frame drops/delays, cross-adapter warnings, and GPU preference (restart to apply). Screenshots default to OFF (enable in Settings); once enabled, press `S` or use `Tools ▸` to save to `<data_root>/screenshots/`.

See [Install](install.md) for deployment and optional external assets, and [Keys](keys.md) for all shortcuts.
