# Upstream Dependencies, Patches & Licenses

[简体中文](../zh_cn/upstream.md) · English

## Toolchain & Workspace Baseline

- **Rust Toolchain**: pinned in [rust-toolchain.toml](../../rust-toolchain.toml) to `1.100.1` (`edition = "2024"`, `rust-version = "1.100"`), targeting `x86_64-pc-windows-msvc` on Windows.
- **Workspace Members**: 4 crates (`apps/loomplay`, `crates/loom-player-core`, `crates/loom-mpv`, `crates/loom-player-ui`), with `loom-player-core` and `loom-mpv` strictly enforced as zero-`gpui` under INV-01.

| Dependency / Component | Pinned Version or Source | Role |
| --- | --- | --- |
| `gpui` / `gpui_platform_windows` | `=0.3.0`, [ELY-Open-Source/ely-gpui-pre `ade769f7d412d659060cad217ebc63d29b592494`](https://github.com/ELY-Open-Source/ely-gpui-pre/commit/ade769f7d412d659060cad217ebc63d29b592494) | Native Windows UI and windowing baseline; zero edits to `gpui` core, no `Ely-GPUI-Components` |
| `gpui_renderer_d3d11` | `=0.3.0`, local path patch [vendor-gpui/gpui_renderer_d3d11](../../vendor-gpui/gpui_renderer_d3d11) | Based on the same `ely-gpui-pre` commit; adds video underlay and on-demand glass blur hooks |
| `windows` | `0.62` | Win32, DXGI, D3D11, Shell dialogs, and windowing bindings |
| `libloading` | `0.8` | Dynamic runtime loading of `libmpv-2.dll` |
| `serde` / `serde_json` / `toml` | `1` / `1` / `0.8` | Track metadata parsing and `settings.toml` / `history.json` persistence |
| `sha2` / `async-channel` / `anyhow` | `0.10` / `2` / `1` | Path hashing, event-driven wakeup channels, and error handling |
| `libmpv-2.dll` (runtime) | `v0.42.0+` (native `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`) | Dynamically loaded media playback and render engine; zero edits to mpv source |

## Local Renderer Patch Boundary

Root [Cargo.toml](../../Cargo.toml) pins `gpui` and `gpui_platform_windows` via `[patch.crates-io]` to `ely-gpui-pre` commit `ade769f7d412d659060cad217ebc63d29b592494`, and points `gpui_renderer_d3d11` to the local `vendor-gpui/gpui_renderer_d3d11/` directory.

The local patch is strictly scoped to:
1. Minimal hooks in existing renderer files (~+91/-2 lines) for DXGI LUID adapter pinning, invoking the video underlay pass, incrementing `device_generation` on `Device Lost`, and firing post-`Present()` callbacks;
2. Standalone `src/video_layer.rs` implementing video rectangle rendering, on-demand 4-pass Dual-Kawase blur + `ps_glass` compositing, and strict raw-vtable `S_OK` GPU timestamp queries.

When upgrading upstream `ely-gpui-pre`, upgrade `gpui`, `gpui_platform_windows`, and `vendor-gpui/gpui_renderer_d3d11` together and re-verify INV-01 and live D3D11 acceptance gates.

## Optional External Runtime Assets

- **`ffmpeg.exe`**: optional external executable invoked via subprocess with `CREATE_NO_WINDOW` exclusively for single-frame timeline hover thumbnails (never statically linked).
- **Third-party GLSL upscaler shaders** (Anime4K, ArtCNN, CuNNy, FSRCNNX, etc.): placed by the user in `<data_root>/shaders/` or `<exe_dir>/shaders/` under their respective upstream licenses; not committed to this repository.

## Licenses

| Component | License | Notes |
| --- | --- | --- |
| Loomplay original source | [MIT + No Capture License (MITNC-1.1)](../../LICENSE) | `SPDX-License-Identifier: LicenseRef-MITNC-1.1`, Copyright (c) 2026 Mahjong404 |
| `vendor-gpui/gpui_renderer_d3d11/` | [Apache-2.0](../../vendor-gpui/gpui_renderer_d3d11/LICENSE-APACHE) | Preserves upstream GPUI copyright and Apache-2.0 notice |
| Other Rust crates | See `Cargo.lock` | Primarily MIT / Apache-2.0 |
| `libmpv-2.dll` (packaged runtime) | LGPL-2.1+ / GPL-2.0+ (build-dependent) | Dynamically loaded standalone DLL kept decoupled from main binary |
