# Loomplay Architecture

## Module Boundaries

- `crates/loom-player-core` (zero `gpui`): orthogonal view state machine, unified `Esc` stack, playback & hold-to-2x / HUD auto-hide logic, natural-order playlist scanning, `osd-overlay` active-window danmaku scheduler, mutually exclusive upscaler & idempotent interpolation presets, atomic `history.json` & `settings.toml` persistence.
- `crates/loom-mpv` (zero `gpui`): dynamic `libmpv-2.dll` FFI (`d3d11:gpu-next`, `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12`, `mpv_command_node`), DXGI LUID adapter selection, strict raw COM vtable `HRESULT == S_OK` `AcquireSync`, 3-slot Mailbox (`Free | Writing | Published | Displayed`), Condvar-driven render thread & full `Device Lost` recovery, bounded-LRU async thumbnail extractor, Win32 native dialogs / mini always-on-top / monitor refresh rate queries.
- `vendor-gpui/gpui_renderer_d3d11`: minimal patch over `ely-gpui-pre` (`gpui 0.3.0`) adding D3D11 video underlay, on-demand 4-pass Dual-Kawase backdrop blur, GPU timestamp queries, `Device Lost` rebuild, and post-`Present()` callback (zero edits to `gpui` core).
- `crates/loom-player-ui` (pure GPUI 0.3.0): `ThemeTokens`, theme-independent WCAG AA `GlassTokens`, `MotionTokens`, 40px client-drawn top bar, interactive seek timeline with hover thumbnail preview, bottom controls & dual-subtitle/audio/speed/volume popovers, and Playlist/Danmaku/Enhance sidebars.
- `apps/loomplay`: Windows x64 single-window desktop entrypoint and `PlayerController` orchestration.

## Core Invariants

1. **INV-01 Zero GPUI Contamination**: `loom-player-core` and `loom-mpv` never depend on `gpui`.
2. **Dual-Device 3-Slot Mailbox**: `mpv` and `GPUI` use separate same-LUID `ID3D11Device`s; paused redraws keep the `Displayed` slot held; resize retains the retiring generation until the first new-size frame publishes; `Device Lost` snapshots playback position and seamlessly recovers.
3. **Event-Driven Presentation**: `Condvar` + `async_channel::bounded(1)` push wakeups (no timer polling); `mpv_render_context_report_swap()` runs strictly after `swap_chain.Present()`.
4. **Conflict-Free Dual Subtitles + Danmaku**: danmaku renders via `osd-overlay` (`format=ass-events`), isolated from `sid` / `secondary-sid`; same-name `.ass` defaults to external subtitle.
5. **Strict Config Isolation**: settings, history, screenshots, and shader cache live under `%APPDATA%\Loomplay\` (or `LOOMPLAY_ROOT` / `--root`), with optional isolated `<data_root>/mpv.conf` passthrough.
