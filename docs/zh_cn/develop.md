# 开发、构建与验证指南

简体中文 · [English](../en_us/develop.md)

修改代码前请阅读 [文档入口](../README.md) 与 [架构](architecture.md)。工具链版本由 [rust-toolchain.toml](../../rust-toolchain.toml) 固定为 Rust `1.100.1`（`edition = "2024"`），依赖版本由 `Cargo.lock` 锁定。

## 环境要求

- Windows 11 x64
- Visual Studio 2022 C++ Build Tools（含 MSVC 工具集与 Windows SDK）与 PowerShell 7
- Rust `1.100.1-x86_64-pc-windows-msvc`（含 `clippy`、`rustfmt`、`llvm-tools`）
- 运行期测试需准备支持 `d3d11:gpu-next` 的 `libmpv-2.dll`（`v0.42.0+`），放置于本地忽略路径 `vendor/mpv-dev/libmpv-2.dll`，或通过 `--dll` / `LOOMPLAY_MPV_DLL` 指定

## 构建与静态检查

Windows 统一通过 `scripts/loomplay-msvc.ps1` 自动定位 MSVC 环境变量并执行检查：

```powershell
# 全量校验（fmt、INV-01 零 gpui 闭包、check、clippy -D warnings、单元测试、构建）
./scripts/loomplay-msvc.ps1 -Action All

# 与远端 CI 一致的锁定 Release 全量检查
./scripts/loomplay-msvc.ps1 -Action All -Release -Locked
```

`-Action` 支持 `Fmt`、`Inv01`、`Check`、`Clippy`、`Test`、`Build`、`All`，可组合 `-Release` 与 `-Locked`。

## 启动参数与隔离数据根

开发与验收统一通过 `--root` 或环境变量 `LOOMPLAY_ROOT` 隔离数据目录（避免污染 `%APPDATA%\Loomplay`）：

```powershell
# 交互模式启动并隔离数据根
target\release\loomplay.exe "D:\path\to\video.mp4" --root "target\runs\dev-root"
```

常用 CLI 参数：

| 参数 | 说明 |
| --- | --- |
| `<media_path>` | 启动时直接打开的视频文件 |
| `--root <dir>` | 指定隔离数据根（高于 `LOOMPLAY_ROOT` 与 `%APPDATA%\Loomplay`） |
| `--dll <path>` | 指定 `libmpv-2.dll` 路径 |
| `--gpu auto\|discrete\|integrated` | 覆盖本次启动的 GPU 选卡偏好 |
| `--adapter <substr>` | 按适配器名称子串显式指定 GPU |
| `--fullscreen` / `--blur off` / `--audio off` | 控制全屏启动、毛玻璃与音频开关 |
| `--interp off\|film\|anime\|linear` / `--display-fps <hz>` | 指定插帧预设与刷新率覆盖 |
| `--upscaler none\|anime-light\|anime-high\|artcnn\|cunny\|fsrcnnx` / `--shaders-dir <dir>` | 指定超分预设与着色器目录 |
| `--hwdec <mode>` / `--shader-cache off` | 指定硬解策略（默认 `auto-safe`）与着色器缓存开关 |

## 自动化实机门禁

验证模式全部复用正式 `PlayerController` 与 UI 状态同步，校验 `ui_has_media == true` 并在任一硬断言失败时返回非零退出码；未传 `--root` 时自动隔离在 `%TEMP%\loomplay-verify`：

```powershell
# Gate 1: 连续 A->B->C 缩放 + 暂停缩放 + Device Lost 恢复
target\release\loomplay.exe <video> --root target\runs\g1 --audio off --verify-phase1 resilience --secs 4 --out target\runs\g1\resilience.json

# Gate 2: 全屏高刷 + Dual-Kawase 毛玻璃 + 动画插帧
target\release\loomplay.exe <video> --root target\runs\g2 --fullscreen --audio off --interp anime --verify-phase1 200hz --secs 5 --out target\runs\g2\highhz.json

# Gate 4: 默认音频同步稳态 + 20 次切集
target\release\loomplay.exe <video> --root target\runs\g4 --verify-phase1 steady --secs 8 --switches 20 --out target\runs\g4\steady.json

# Phase 3 共存: 双字幕 + 450 条密集 XML 弹幕 + D 键清屏 + 暂停冻结
target\release\loomplay.exe <video> --root target\runs\p3 --audio off --verify-phase3 --out target\runs\p3\coexistence.json
```

## 打包与 CI

```powershell
# 构建并生成便携目录与 ZIP（可选传入 -LibMpvDll / -FfmpegExe / -ShadersDir / -SkipBuild）
./scripts/package-windows.ps1
```

远端 [CI 工作流](../../.github/workflows/ci.yml) 在 `windows-2025` 上执行 SHA-256 仓库检出、固定工具链安装、`cargo fmt --check`、INV-01 依赖闭包校验、`cargo clippy --locked -D warnings`、`cargo test --locked` 与 `cargo build --locked`，最后由 `CI gate` 汇总放行。
