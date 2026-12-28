# Development, Build & Packaging

## Prerequisites

- Windows 11 x64 + Visual Studio MSVC Build Tools
- Rust `1.100.1-x86_64-pc-windows-msvc` (pinned in `rust-toolchain.toml`)
- Matching `libmpv-2.dll` (`v0.42.0+`) placed in ignored `vendor/mpv-dev/libmpv-2.dll` (or passed via `--dll` / `LOOMPLAY_MPV_DLL`)

## Commands

```powershell
# Full validation (fmt, INV-01, check, clippy -D warnings, unit tests, build)
./scripts/loomplay-msvc.ps1 -Action All

# Build and assemble isolated Windows release bundle + ZIP
./scripts/package-windows.ps1
```

## Data Isolation

Runtime data defaults to `%APPDATA%\Loomplay\`. Pass `--root <dir>` or set `LOOMPLAY_ROOT` to isolate development and test runs completely.
