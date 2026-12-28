# Loomplay Architecture Decision Records (ADR)

[简体中文](../zh_cn/adr.md) · English

This document records durable architectural and engineering decisions for Loomplay, including their context, rationale, tradeoffs, and consequences. Ordinary implementation changes live in Git commit history.

---

## Platform & UI Framework

### ADR-01: Pure GPUI `0.3.0` (`ely-gpui-pre`), Zero `Ely-GPUI-Components`, Zero Edits to `gpui` Core

- **Context**: Loomplay shares the native Rust + GPUI desktop foundation with the LoomFamily matrix while prioritizing minimal overhead, single-page playback focus, and real-time video backdrop glass effects.
- **Decision**: Pin `ELY-Open-Source/ely-gpui-pre` (`gpui = "=0.3.0"`), build `crates/loom-player-ui` directly with pure GPUI (no `Ely-GPUI-Components`), and isolate all video underlay / backdrop blur code inside `vendor-gpui/gpui_renderer_d3d11` with zero changes to the `gpui` core crate.
- **Tradeoffs & Consequences**: Eliminates third-party component library churn and gives full pixel-level control for the upcoming Figma + Figwright polish pass; basic controls (scroll lists, text filters, popovers) are maintained in-repo.

### ADR-02: Zero GPUI Dependency in Headless Core & Media Engine (INV-01)

- **Context**: Coupling domain logic or media rendering to the UI framework slows builds, weakens testability, and blurs architectural boundaries.
- **Decision**: Forbid any `gpui*` dependency in `crates/loom-player-core` and `crates/loom-mpv`, enforced automatically in local build scripts and CI via `cargo tree --quiet --prefix none --locked`.
- **Consequences**: State machines, danmaku scheduling, playlist sorting, mailbox invariants, and persistence run fast headless unit tests while UI stays strictly snapshot-and-command driven.

---

## Render Pipeline & Concurrency Reliability

### ADR-03: Native `libmpv` `MPV_RENDER_API_TYPE_D3D11` (`gpu-next`) with Zero Edits to mpv

- **Context**: Loomplay requires `mpv` `gpu-next` quality (hwdec, HDR tone-mapping, GLSL upscalers, interpolation) combined with single-window GPUI compositing and live video backdrop blur.
- **Decision**: Dynamically load `libmpv-2.dll` (`v0.42.0+`) using its native D3D11 `gpu-next` render API rather than a `wid` child HWND overlay or a custom mpv fork.
- **Tradeoffs & Consequences**: Removes Win32 child-window airspace limitations so translucent glass HUDs composite cleanly over video without maintaining a forked mpv build.

### ADR-04: Same-LUID Dual Independent `ID3D11Device`s + 3-Slot `IDXGIKeyedMutex` Mailbox

- **Context**: Pre-design empirical testing (NVIDIA driver `595.79`) showed that sharing a single `ID3D11Device` between `mpv` and GPUI under heavy GLSL shaders crashes inside the driver (`nvwgf2umx.dll + 0x62a671`).
- **Decision**: Create separate `ID3D11Device`s for `mpv` and GPUI pinned to the **same DXGI Adapter LUID**, exchanging frames via a 3-slot `D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX` mailbox. The consumer holds the `Displayed` slot across paused/hover/blur redraws, the producer reclaims stale `Published` slots without blocking, `GenerationRetainer` preserves the last valid `Displayed` frame across `A → B → C` resizes, and `Device Lost` fences off old-device SRVs synchronously by consumer device generation.
- **Tradeoffs & Consequences**: Eliminates single-device driver crashes while keeping GPU Copy engine utilization at `0–0.01%` (zero cross-adapter copy); requires strict software/mutex state discipline (`WriteFinish` / `SlotState::Broken`).

### ADR-05: Strict Raw COM Vtable `HRESULT == S_OK` Checks for `AcquireSync` & `GetData`

- **Context**: `windows 0.62` collapses positive HRESULTs (`WAIT_TIMEOUT = 0x102`, `WAIT_ABANDONED = 0x80`, `S_FALSE = 1`) into `Ok(())`, which would silently allow lockless texture races or premature retirement of unfinished GPU timestamp queries.
- **Decision**: Call `IDXGIKeyedMutex::AcquireSync` and `ID3D11DeviceContext::GetData` through their raw COM vtables and match `hr.0 == 0` (`S_OK`) explicitly.
- **Consequences**: Prevents silent synchronization corruption and inaccurate GPU timing samples, and reliably catches `WAIT_ABANDONED` to trigger recovery.

### ADR-06: Event-Driven Wakeups, Post-`Present()` `report_swap()`, and Mode-Aware `BLOCK_FOR_TARGET_TIME = 12`

- **Context**: Windows' default `15.625ms` timer tick quantizes `timer(4ms)` polling to `64Hz`; calling `report_swap()` before `Present()` accumulates `vo_delayed`; and using the wrong enum (`11` = `NEXT_FRAME_INFO`) or disabling target-time blocking under `video-sync=audio` introduces A/V timing drift.
- **Decision**:
  1. Drive frame refreshes via `Condvar` + `async_channel::bounded(1)` push wakeups;
  2. Call `mpv_render_context_report_swap()` strictly after `swap_chain.Present()` returns;
  3. Pin `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12` (guarded by unit test), setting `1` for default `video-sync=audio` (audio enabled) and `0` for `display-resample` interpolation.
- **Consequences**: Achieves full high-refresh rendering (`165Hz` / `200Hz`, `0 drops`, `0 delayed`) while respecting `mpv/render.h` A/V sync rules in default audio-sync mode.

---

## Media Interaction & UI Contracts

### ADR-07: Conflict-Free Danmaku via `osd-overlay` & Same-Stem `.ass` Subtitle Precedence

- **Context**: Routing danmaku into `secondary-sid` breaks bilingual subtitles, and same-stem `.ass` files in local video folders are overwhelmingly styled subtitles rather than danmaku.
- **Decision**: Render danmaku through `mpv_command_node` `osd-overlay` (`id = 1`, `format=ass-events`, `1920×1080`), leaving `sid` and `secondary-sid` untouched; auto-load only `.xml` and `*.danmaku.ass` as companion danmaku while reserving same-stem `.ass` for subtitles; update the sent-payload cache only after `Ok(())` so disabling (`D`) always emits `format=none`.
- **Consequences**: Dual subtitles and 400+ simultaneous danmaku coexist with zero track conflict.

### ADR-08: Mutually Exclusive 2× Upscalers, Per-Preset Scale Guards, and Honest Disk Validation

- **Context**: Stacking dual 2× neural upscalers (e.g. Anime4K UL + ArtCNN) exceeds mid-high GPU frame budgets, and mpv `glsl-shaders` does not surface missing files immediately on property set.
- **Decision**: Keep 2× upscaler presets mutually exclusive; verify all required `.glsl` files exist on disk before setting `glsl-shaders`; evaluate scale thresholds per preset (`> 1.2×` default, `> 1.3×` for CuNNy); and display explicit status for Missing Files, Load Failed, Loaded Waiting Scale, and Scale Threshold Met.
- **Consequences**: Prevents accidental GPU overload and misleading "active" indicators when shader assets are absent.

### ADR-09: Theme-Independent WCAG AA `GlassTokens` for Video Backdrop HUDs

- **Context**: Video frame luminance swings rapidly between `#000000` and `#FFFFFF`, making theme-coupled light/dark HUD text unreadable on opposing scenes.
- **Decision**: Floating glass HUD controls always use dark translucent surfaces paired with high-contrast light text (`GlassTokens`, unit-tested to meet WCAG AA `>= 4.5:1` on both pure black and pure white video), independent of the app's Dark/Light chrome theme.
- **Consequences**: Guarantees legibility across arbitrary video content.

---

## Configuration, Assets & Repository Engineering

### ADR-10: Strict Data-Root Isolation, Non-Destructive Config Loading, and Optional External Assets

- **Context**: Development and daily use must never touch an existing host `mpv` installation; static `ffmpeg.exe` and third-party `.glsl` shaders carry large footprints and distinct licenses.
- **Decision**: Isolate all runtime state under `%APPDATA%\Loomplay` (`LOOMPLAY_ROOT` / `--root`); preserve corrupted `settings.toml` / `history.json` untouched on parse failure while warning the user; keep `ffmpeg.exe` and `.glsl` shaders optional external assets with graceful degradation.
- **Consequences**: Compact portable ZIP with clean license boundaries and zero silent loss of user-edited configs.

### ADR-11: SHA-256 Git Object Format & Explicit CI Checkout

- **Context**: `Mahjong404/Loomplay` uses SHA-256 Git object format, where `actions/checkout@v4` fails by initializing a SHA-1 repository.
- **Decision**: Both local workflows and `.github/workflows/ci.yml` explicitly use `git init --object-format=sha256` to fetch target commits or `refs/pull/<n>/merge`.
- **Consequences**: Reliable `Windows x64` and `CI gate` execution across PRs and `main` pushes.
