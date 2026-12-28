# Installing & Deploying Loomplay

[简体中文](../zh_cn/install.md) · English

The current release targets **Windows 11 x64 (D3D11)** as a portable ZIP package. It does not modify the Windows Registry, does not alter system file associations, and never reads or writes any existing host `mpv` configuration directory.

## Portable Package Layout

Running `scripts/package-windows.ps1` generates `target/release/Loomplay-windows-x64.zip`. Extracting it produces:

```text
Loomplay-windows-x64/
├── loomplay.exe        # Main executable
├── libmpv-2.dll        # Matching dynamic library (v0.42.0+, native d3d11:gpu-next)
├── LICENSE             # MITNC-1.1 license
├── README.md           # Project overview
├── docs/               # Bundled bilingual documentation
└── shaders/            # Optional third-party GLSL upscaler shader directory (empty by default)
```

Keep `loomplay.exe` and `libmpv-2.dll` in the same directory and launch `loomplay.exe [video_path]`.

After downloading or distributing the ZIP, verify its SHA-256 checksum in PowerShell:

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath 'Loomplay-windows-x64.zip'
```

## Runtime Dependencies & Optional External Assets

### 1. `libmpv-2.dll` (Required)

The portable ZIP bundles a matching `libmpv-2.dll`. When running from source or supplying a custom build, Loomplay resolves the DLL in strict priority order:

1. CLI flag `--dll <path>`
2. Environment variable `LOOMPLAY_MPV_DLL`
3. `<exe_dir>/libmpv-2.dll`
4. Workspace-relative `vendor/mpv-dev/libmpv-2.dll`

`libmpv-2.dll` must be a Windows x64 `v0.42.0+` build with native `MPV_RENDER_API_TYPE_D3D11` and `gpu-next` support.

### 2. `ffmpeg.exe` (Optional — Timeline Hover Thumbnails)

To keep package size and licensing boundaries clean, the default portable ZIP does not bundle static `ffmpeg.exe`. Hover thumbnail extraction searches in this order:

1. `<exe_dir>/ffmpeg.exe` (via `-FfmpegExe` when packaging or placed beside the executable)
2. `<data_root>/bin/ffmpeg.exe`
3. `ffmpeg` on system `PATH`

If `ffmpeg.exe` is absent, playback and drag-to-seek are unaffected; the hover preview card degrades cleanly to a timestamp-only tooltip.

### 3. GLSL Upscaler Shaders (Optional — Enhance Panel Presets)

The portable ZIP does not bundle third-party `.glsl` shaders. Loomplay resolves relative shader paths in `<data_root>/shaders/` first, then `<exe_dir>/shaders/`:

| Preset | Expected relative paths | Scale threshold |
| --- | --- | --- |
| Anime Light (Anime4K M) | `Anime4K_Clamp_Highlights.glsl`, `Anime4K_Restore_CNN_M.glsl`, `Anime4K_Upscale_CNN_x2_M.glsl` | `> 1.2×` |
| Anime High (Anime4K UL) | `Anime4K_Clamp_Highlights.glsl`, `Anime4K_Restore_CNN_UL.glsl`, `Anime4K_Upscale_CNN_x2_UL.glsl` | `> 1.2×` |
| ArtCNN | `ArtCNN/ArtCNN_C4F16.glsl` | `> 1.2×` |
| CuNNy | `CuNNy/CuNNy-4x16-DS.glsl` | `> 1.3×` |
| FSRCNNX | `FSRCNNX_x2_8_0_4_1.glsl` | `> 1.2×` |

When any required `.glsl` file is missing, the Enhance panel explicitly reports the missing filename and clears `glsl-shaders` rather than falsely claiming an active pass.

## Data Root & Config Isolation

All runtime files stay inside an isolated data root (priority: `--root <dir>` > `LOOMPLAY_ROOT` > `%APPDATA%\Loomplay`):

```text
<data_root>/
├── settings.toml       # User settings (atomic write)
├── history.json        # Progress, completion, per-video tracks, and skip markers (atomic write)
├── mpv.conf            # Optional advanced passthrough (loaded before locking vo=libmpv / osc=no / load-scripts=no)
├── bin/                # Optional external ffmpeg.exe
├── shaders/            # Optional GLSL upscaler shaders
├── shader-cache/       # mpv GPU shader compilation cache
├── screenshots/        # Screenshots (loomplay-<epoch_ms>-<seq>.png)
└── logs/               # mpv runtime log (loomplay-mpv.log)
```

> If a manual edit introduces a syntax error in `settings.toml` or `history.json`, Loomplay starts with defaults, displays a warning, and **refuses to overwrite the original file** so user data is never lost.

## Updating & Uninstalling

- **Update**: Close any running Loomplay instance and replace the extracted application folder; settings, history, and shader caches under `%APPDATA%\Loomplay` are preserved.
- **Uninstall**: Delete the portable application folder. To remove all saved state and caches, also delete `%APPDATA%\Loomplay` (or your custom `LOOMPLAY_ROOT`).
