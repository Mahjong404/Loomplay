# Loomplay Architecture

[简体中文](../zh_cn/architecture.md) · English

## 1. Product Positioning & Scope

Loomplay is the native desktop media player in the LoomFamily product matrix. The current Windows x64 milestone delivers a focused Bilibili-style single playback page with same-directory playlists, local danmaku, dual subtitles, and video enhancement controls:

- Drives `libmpv`'s native D3D11 `gpu-next` pipeline (zero edits to mpv source), preserving hardware decoding, HDR tone-mapping, GLSL upscalers, and frame-synchronized interpolation;
- Composites video directly as the underlay of a single GPUI window over same-LUID dual-device shared textures, adding on-demand real-time video backdrop glass HUDs;
- Keeps all settings, history, shader caches, and screenshots strictly isolated inside a dedicated data root without touching external host `mpv` installations or pre-abstracting unconfirmed ideas from `docs/maybe-todo.md`.

## 2. Tech Stack & Workspace Dependency Closure

### 2.1 Pinned Baseline

- **Rust**: `1.100.1` (`edition = "2024"`), targeting `x86_64-pc-windows-msvc`;
- **UI Framework**: Pure GPUI `=0.3.0` (`ELY-Open-Source/ely-gpui-pre` @ `ade769f7d412d659060cad217ebc63d29b592494`), zero `Ely-GPUI-Components`, zero edits to `gpui` core;
- **Media Engine**: Dynamic `libmpv-2.dll` (`v0.42.0+` native `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`).

### 2.2 Workspace Members & INV-01 Closure

| Member / Module | GPUI Allowed | Responsibilities |
| --- | --- | --- |
| `crates/loom-player-core` | **Forbidden (INV-01)** | Pure domain logic: 3-mode view state machine & unified `Esc` stack, playback / hold-2x / `220ms` single-click disambiguator / HUD auto-hide, natural-order playlist scanning & file classification, active-window `osd-overlay` danmaku scheduler, mutually exclusive upscaler & idempotent interpolation presets, atomic & safe `settings.toml` / `history.json` persistence |
| `crates/loom-mpv` | **Forbidden (INV-01)** | Dynamic `libmpv-2.dll` FFI, DXGI adapter/monitor LUID selection, raw COM vtable strict `AcquireSync`, 3-slot mailbox state machine, `Condvar` render thread & `Device Lost` recovery, single-worker bounded-LRU thumbnail service, Win32 native dialogs / refresh rate / mini always-on-top |
| `vendor-gpui/gpui_renderer_d3d11` | GPUI Renderer | Minimal patch over `ely-gpui-pre` (`src/video_layer.rs` + hooks): D3D11 video underlay, on-demand 4-pass Dual-Kawase blur, GPU timestamp queries, `Device Lost` generation counter, post-`Present()` callback |
| `crates/loom-player-ui` | Pure GPUI 0.3.0 | Visual tokens (`ThemeTokens` / `GlassTokens` / `LayoutTokens` / `MotionTokens`), rounded inline monochrome SVG icons (`icons.rs`), reusable primitives & sliders (`widgets.rs`), 40px top bar, unified Classic/Capsule bottom bar & popovers, mpv-style hierarchical context menu (`context_menu.rs`), Settings modal (`settings_modal.rs`), Playlist / Danmaku / Enhance sidebars |
| `apps/loomplay` | Entrypoint | Windows x64 single-window desktop host, `PlayerController` orchestration, and automated gate verifier (`verify.rs`) |

Both CI and `scripts/loomplay-msvc.ps1` run `cargo tree --quiet --prefix none --locked -p <crate>` to enforce that neither `loom-player-core` nor `loom-mpv` pulls any `gpui*` dependency (INV-01).

## 3. D3D11 Dual-Device Pipeline & 3-Slot Mailbox

### 3.1 Same-LUID Independent Devices

To avoid NVIDIA driver crashes triggered when `mpv` (`libplacebo` / `gpu-next`) and GPUI share one `ID3D11Device` under heavy GLSL shaders, producer and consumer each create an independent `ID3D11Device` pinned to the **same DXGI Adapter LUID**:

- `GpuPreference::Auto` matches the hardware adapter owning the primary startup monitor (`HMONITOR`); `Discrete` / `Integrated` select by dedicated VRAM; `--adapter <substr>` provides explicit override;
- Before GPUI initializes its renderer, `video_layer::set_preferred_adapter_luid` locks the consumer adapter to the exact same LUID, guaranteeing zero cross-adapter texture copies;
- Runtime checks the window's host monitor adapter at 1Hz and surfaces a warning in the Enhance panel if dragged onto a monitor driven by a different GPU.

### 3.2 3-Slot `IDXGIKeyedMutex` Mailbox State Machine

Each generation (`MailboxPool`) allocates three `DXGI_FORMAT_B8G8R8A8_UNORM` textures (`D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`). Every `AcquireSync` executes via raw COM vtable to distinguish `S_OK (0)`, `WAIT_TIMEOUT (0x102)`, `WAIT_ABANDONED (0x80)`, and errors:

- **Five Slot States (`SlotState`)**:
  - `Free`: mutex rests at key `0` (writable by producer);
  - `Writing`: producer is acquiring or rendering into this slot;
  - `Published`: mutex rests at key `1` (ready for consumer; stale unconsumed slots may be reclaimed if producer outpaces consumer);
  - `Displayed`: consumer holds key `1` across pause, hover, and glass redraws until a newer frame swaps in and releases the old slot via `ReleaseSync(0)`;
  - `Broken`: quarantined immediately on `WAIT_ABANDONED` or failed `ReleaseSync` until pool rebuild.
- **Strict Key Consistency (`WriteFinish`)**:
  - Only transitions to `Published` when both rendering and `Flush()` + `ReleaseSync(1)` succeed;
  - On render failure while holding the mutex, calls `ReleaseSync(0)` and returns `Free` (or marks `Broken` and requests recovery if `ReleaseSync(0)` fails);
  - On reclaim timeout (`AcquireSync(1, ...)`), restores `Published` (`RestorePublished`) rather than falsely marking the slot `Free`.

### 3.3 Continuous Resize Retention (`GenerationRetainer`)

During continuous window dragging, the render thread coalesces queued `Resize` commands to the latest size before rebuilding:

- If the outgoing `active` pool holds a `Displayed` frame, it moves into `retiring` until the first frame of the new generation is consumed;
- On rapid `A → B → C` resizes where `B` has not yet displayed a frame, `B` is discarded while `A` stays pinned in `retiring`, preventing resize black flashes;
- Resizing while paused sets `force_render = true` so mpv redraws the paused frame at the new dimensions.

### 3.4 `Device Lost` & `WAIT_ABANDONED` Cross-Generation Fencing

- When GPUI rebuilds its D3D11 device on `Device Lost`, `video_layer` increments `device_generation` and re-registers the new consumer `ID3D11Device`;
- Upon seeing a new `device_generation` or `abandoned_recovery_flag`, the host synchronously calls `engine.recover_device_lost(latest_dev, latest_gen)`, which immediately calls `mailbox.begin_recovery()` to fence off old-device SRVs (`acquire_for_display` strictly checks `consumer_device_gen == expected_consumer_gen && !recovering`);
- The render thread snapshots `(path, playback-time, pause)` **before** dropping the old `MpvRenderContext`, recreates the producer `ID3D11Device`, 3-slot mailbox, and `MpvRenderContext`, and reloads via `loadfile <path> replace -1 start=<pos>`;
- `recoveries_completed` increments only once the first rebuilt frame actually renders and publishes (`WriteFinish::Published`); any failure increments `recoveries_failed`.

### 3.5 Event-Driven Wakeups & Presentation Timing

- `mpv_render_context_set_update_callback` wakes the render thread `Condvar`; after publishing a frame, `async_channel::bounded(1)` coalesces push wakeups to GPUI's `window.refresh()` (zero timer polling);
- `mpv_render_context_report_swap()` runs strictly after `swap_chain.Present()` returns via `video_layer::notify_presented()`;
- `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12` switches by sync mode: `1` for default `video-sync=audio` (with audio enabled) per `mpv/render.h`, and `0` for `display-resample` interpolation presets.

## 4. `video_layer`, Dual-Layer Materials & On-Demand Dual-Kawase Blur

After drawing the crisp video quad in `vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs`, the 4-pass Dual-Kawase pyramid (`full → 1/2 → 1/4 → 1/8 → 1/4`) and `ps_glass` composite execute only when `blur_rects` is non-empty:

- **Dual-Layer Materials (`Acrylic` default; `Glass` / `Mica` selectable)**:
  - Outer window chrome & docked sidebar: Windows 11 native `DWMWCP_ROUND` (`8px`, `DWMWCP_DONOTROUND` in fullscreen) paired with `DWMSBT_TRANSIENTWINDOW` (Acrylic), `Blurred` (Glass), or `DWMSBT_MAINWINDOW` (Mica), switchable live at runtime with adjustable `0.40–0.98` opacity;
  - Over-video HUD & all visible secondary overlays (top bar, fullscreen/capsule bottom bar, drawer, hierarchical context menu, Settings modal, control popovers, skip capsule, hover thumbnail preview, OSD toast): all registered in `blur_rects` with `material_params` driving Acrylic (saturation + micro-grain + luminosity mix + subtle top sheen), Glass baseline, or Mica shading;
- Default opacities (`Acrylic 0.76`, `Glass 0.76`, `Mica 0.80`) are unit-tested to meet WCAG AA (`>= 4.5:1`) on both pure black and pure white video frames;
- When the HUD auto-hides (`2.5s`), `blur_rects` is strictly empty and blur GPU cost is `0`;
- GPU timing uses a 4-slot ring of `D3D11_QUERY_TIMESTAMP_DISJOINT` + `D3D11_QUERY_TIMESTAMP` queries polled via raw COM vtable `GetData`, retiring a slot only when all three queries return strict `S_OK (0)`.

## 5. Single-Page UI Shell & `PlayerController`

- **Decoupled Boundary**: `crates/loom-player-ui` has zero dependency on `loom-mpv`; it receives immutable state snapshots (`state.rs`) and emits user actions via `PlayerCommand` callbacks to `apps/loomplay/src/controller.rs`.
- **3-Mode Standalone `ViewState`**: Streamlined to `Standard` (with single `sidebar_collapsed` toggle replacing separate Wide / Window-Fill modes), `MiniOnTop`, and `Fullscreen`, paired with a unified `Esc` unwind stack (`TextInput → SettingsModal → ContextMenu → Popover → OverlayDrawer → Fullscreen → MiniOnTop`).
- **Low-Overhead Sync**: Directory scans cache episode `path_hash` and companion subtitle/danmaku badges once (zero per-tick disk stat); the danmaku timeline shares `Arc<Vec<(f64, String)>>`; the sync loop ticks at `33ms` only while playing with active danmaku, otherwise `200–250ms`, and `PlayerShellView::sync_ui_state` calls `cx.notify()` only when visible state diffs.
- **Transient Interaction Safety**: Left-click play/pause (`ClickDisambiguator`, one-shot `220ms` timer, dismiss-overlay priority, zero flash on double-click) and hold-`→` `2.0x` (one-shot `265ms` timer) both cancel cleanly via `observe_window_activation` / `on_blur`, which also ends any active drag-to-seek.
- **Single-Worker Async Thumbnails**: `ThumbnailService` runs one worker thread with `Condvar` coalescing to the latest `2s` bucket (honoring the `60ms` debounce), spawns `ffmpeg` with `CREATE_NO_WINDOW (0x08000000)`, and pushes completed PNGs over `async_channel` to update stationary hover previews immediately.

## 6. Conflict-Free Danmaku & Dual Subtitles

- `loom-player-core::danmaku` parses Bilibili `.xml` and `.ass` files and deterministically computes `osd-overlay` (`format=ass-events`, `1920×1080`) for any media timestamp;
- `PlayerController::last_danmaku_payload: Option<String>` updates only after `set_danmaku_overlay` returns `Ok(())`, ensuring disabling danmaku (`D`) always dispatches `format=none`;
- Primary (`sid`) and secondary (`secondary-sid`) subtitles remain untouched by danmaku; same-stem `.ass` defaults to external subtitles, while only `.xml` and `*.danmaku.ass` auto-load as companion danmaku.

## 7. Persistence, Config Safety & Isolation

- Data root priority: `--root <dir>` > `LOOMPLAY_ROOT` > `%APPDATA%\Loomplay` (verification modes without `--root` default to `%TEMP%\loomplay-verify`);
- Starts mpv with `config=no`, optionally includes isolated `<data_root>/mpv.conf` before locking `load-scripts=no`, `osc=no`, and `vo=libmpv`;
- `Settings::load_safe` and `HistoryStore::load_safe` separate missing files from parse errors: parse failures run with defaults, display a warning, and block writes so corrupted user files are never overwritten;
- Normal saves write to a temp file and atomically rename (`save_atomic`).

## 8. Source Entrypoints

| Path | Description |
| --- | --- |
| [apps/loomplay/src/main.rs](../../apps/loomplay/src/main.rs) | Desktop entrypoint, CLI parsing, window/device bridge, event-driven refresh, adaptive sync loop |
| [apps/loomplay/src/controller.rs](../../apps/loomplay/src/controller.rs) | `PlayerController`: playback lifecycle, EOF auto-next, track restore, danmaku driver, persistence |
| [apps/loomplay/src/verify.rs](../../apps/loomplay/src/verify.rs) | Official-path Phase 1 / Phase 3 automated verification gates with hard assertions |
| [crates/loom-mpv/src/engine.rs](../../crates/loom-mpv/src/engine.rs) | `MpvEngine`: render thread, command coalescing, `Device Lost` recovery, shader validation, mpv API |
| [crates/loom-mpv/src/mailbox.rs](../../crates/loom-mpv/src/mailbox.rs) | 3-slot `VideoMailbox`, `MailboxSchedule`, and `GenerationRetainer` |
| [crates/loom-mpv/src/dxgi.rs](../../crates/loom-mpv/src/dxgi.rs) | DXGI adapter/monitor LUID selection and raw-vtable strict `AcquireSync` |
| [crates/loom-mpv/src/thumbnail.rs](../../crates/loom-mpv/src/thumbnail.rs) | Single-worker `CREATE_NO_WINDOW` bounded-LRU thumbnail service |
| [vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs](../../vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs) | Video underlay, on-demand Dual-Kawase blur, and strict `S_OK` GPU timing |
| [crates/loom-player-core/src/](../../crates/loom-player-core/src) | View state, playback, playlist, danmaku scheduler, presets, history, settings |
| [crates/loom-player-ui/src/](../../crates/loom-player-ui/src) | Theme/glass tokens, top bar, bottom bar & popovers, sidebars, single-page shell |
