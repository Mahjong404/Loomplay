# Development, Build & Verification Guide

[简体中文](../zh_cn/develop.md) · English

Before editing code, read the [Documentation Index](../README.md) and [Architecture](architecture.md). The Rust toolchain is pinned in [rust-toolchain.toml](../../rust-toolchain.toml) (`1.100.1`, `edition = "2024"`), and dependencies are locked in `Cargo.lock`.

## Prerequisites

- Windows 11 x64
- Visual Studio 2022 C++ Build Tools (MSVC toolchain + Windows SDK) and PowerShell 7
- Rust `1.100.1-x86_64-pc-windows-msvc` (`clippy`, `rustfmt`, `llvm-tools`)
- For runtime testing: a Windows x64 `libmpv-2.dll` (`v0.42.0+` with native `d3d11:gpu-next`) placed in Git-ignored `vendor/mpv-dev/libmpv-2.dll` or supplied via `--dll` / `LOOMPLAY_MPV_DLL`

## Build & Static Checks

Use `scripts/loomplay-msvc.ps1`, which locates the MSVC Build Tools environment automatically:

```powershell
# Full validation (fmt, INV-01 zero-gpui closure, check, clippy -D warnings, unit tests, build)
./scripts/loomplay-msvc.ps1 -Action All

# Locked Release validation matching CI strictness
./scripts/loomplay-msvc.ps1 -Action All -Release -Locked
```

Supported `-Action` values: `Fmt`, `Inv01`, `Check`, `Clippy`, `Test`, `Build`, `All`, combinable with `-Release` and `-Locked`.

## Launch Flags & Isolated Data Root

Always isolate development and testing state via `--root` or `LOOMPLAY_ROOT` (never polluting `%APPDATA%\Loomplay`):

```powershell
target\release\loomplay.exe "D:\path\to\video.mp4" --root "target\runs\dev-root"
```

Common CLI options:

| Flag | Description |
| --- | --- |
| `<media_path>` | Video file opened on startup |
| `--root <dir>` | Isolated data root (takes precedence over `LOOMPLAY_ROOT` and `%APPDATA%\Loomplay`) |
| `--dll <path>` | Explicit path to `libmpv-2.dll` |
| `--gpu auto\|discrete\|integrated` | Override GPU adapter preference for this launch |
| `--adapter <substr>` | Explicit DXGI adapter name substring override |
| `--fullscreen` / `--blur off` / `--audio off` | Control fullscreen startup, backdrop blur, and audio |
| `--interp off\|film\|anime\|linear` / `--display-fps <hz>` | Set interpolation preset and display FPS override |
| `--upscaler none\|anime-light\|anime-high\|artcnn\|cunny\|fsrcnnx` / `--shaders-dir <dir>` | Set upscaler preset and shader directory |
| `--hwdec <mode>` / `--shader-cache off` | Configure `hwdec` (default `auto-safe`) and shader cache |

## Automated Live Verification Gates

Verification modes route through the official `PlayerController` + UI sync path, assert `ui_has_media == true`, and exit non-zero on any gate failure. If `--root` is omitted, verification defaults to `%TEMP%\loomplay-verify`:

```powershell
# Gate 1: continuous A->B->C resize + paused resize + Device Lost recovery
target\release\loomplay.exe <video> --root target\runs\g1 --audio off --verify-phase1 resilience --secs 4 --out target\runs\g1\resilience.json

# Gate 2: high-refresh fullscreen + Dual-Kawase blur + anime interpolation
target\release\loomplay.exe <video> --root target\runs\g2 --fullscreen --audio off --interp anime --verify-phase1 200hz --secs 5 --out target\runs\g2\highhz.json

# Gate 4: default audio-sync steady state + 20 episode switches
target\release\loomplay.exe <video> --root target\runs\g4 --verify-phase1 steady --secs 8 --switches 20 --out target\runs\g4\steady.json

# Phase 3 coexistence: dual subtitles + 450 dense XML danmaku + D-toggle clear + pause freeze
target\release\loomplay.exe <video> --root target\runs\p3 --audio off --verify-phase3 --out target\runs\p3\coexistence.json
```

## Packaging & CI

```powershell
# Build and package portable directory + ZIP (optional: -LibMpvDll / -FfmpegExe / -ShadersDir / -SkipBuild)
./scripts/package-windows.ps1
```

The GitHub Actions [CI workflow](../../.github/workflows/ci.yml) runs on `windows-2025` with explicit SHA-256 Git checkout, pinned toolchain installation, `cargo fmt --check`, INV-01 dependency closure checks, `cargo clippy --locked -D warnings`, `cargo test --locked`, and `cargo build --locked`, aggregated by `CI gate`.
