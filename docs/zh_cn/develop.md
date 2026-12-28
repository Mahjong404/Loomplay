# 开发、构建与打包指南

## 环境要求

- Windows 11 x64 + Visual Studio MSVC Build Tools
- Rust `1.100.1-x86_64-pc-windows-msvc`（由 `rust-toolchain.toml` 锁定）
- 匹配版本的 `libmpv-2.dll`（`v0.42.0+`，放置于本地忽略目录 `vendor/mpv-dev/libmpv-2.dll`，或运行时通过 `--dll` / `LOOMPLAY_MPV_DLL` 指定）

## 常用命令

```powershell
# 全量校验（格式、INV-01、check、clippy -D warnings、单元测试、构建）
./scripts/loomplay-msvc.ps1 -Action All

# 构建并输出 Windows 隔离发布包与 ZIP
./scripts/package-windows.ps1
```

## 数据隔离

运行时默认使用 `%APPDATA%\Loomplay\`，开发与测试可通过 `--root <dir>` 或环境变量 `LOOMPLAY_ROOT` 彻底隔离。
