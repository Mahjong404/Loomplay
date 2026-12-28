# 上游依赖、补丁与许可证

简体中文 · [English](../en_us/upstream.md)

## 工具链与 Workspace 基线

- **Rust 工具链**：由 [rust-toolchain.toml](../../rust-toolchain.toml) 固定为 `1.100.1`（`edition = "2024"`、`rust-version = "1.100"`），Windows 使用 `x86_64-pc-windows-msvc`。
- **Workspace 成员**：共 4 个成员（`apps/loomplay`、`crates/loom-player-core`、`crates/loom-mpv`、`crates/loom-player-ui`），其中前两个核心 crate 严格遵守 INV-01（零 `gpui` 依赖）。

| 依赖 / 组件 | 固定版本或来源 | 角色说明 |
| --- | --- | --- |
| `gpui` / `gpui_platform_windows` | `=0.3.0`，[ELY-Open-Source/ely-gpui-pre `ade769f7d412d659060cad217ebc63d29b592494`](https://github.com/ELY-Open-Source/ely-gpui-pre/commit/ade769f7d412d659060cad217ebc63d29b592494) | 原生 Windows 窗口与 UI 框架基线，零修改 `gpui` 核心 crate，不引入 `Ely-GPUI-Components` |
| `gpui_renderer_d3d11` | `=0.3.0`，本地路径补丁 [vendor-gpui/gpui_renderer_d3d11](../../vendor-gpui/gpui_renderer_d3d11) | 源自同提交 `ely-gpui-pre`，提供视频底层合成与按需毛玻璃挂接 |
| `windows` | `0.62` | Win32 / DXGI / D3D11 / Shell 对话框与窗口系统绑定 |
| `libloading` | `0.8` | 运行时动态加载 `libmpv-2.dll` |
| `serde` / `serde_json` / `toml` | `1` / `1` / `0.8` | 轨道解析与 `settings.toml` / `history.json` 持久化 |
| `sha2` / `async-channel` / `anyhow` | `0.10` / `2` / `1` | 路径哈希、事件驱动唤醒通道与错误处理 |
| `libmpv-2.dll`（运行时） | `v0.42.0+`（原生 `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`） | 动态加载的媒体解码与渲染引擎，零修改 mpv 源码 |

## 本地渲染补丁边界

根 [Cargo.toml](../../Cargo.toml) 的 `[patch.crates-io]` 将 `gpui` 与 `gpui_platform_windows` 固定到 `ely-gpui-pre` 的 `ade769f7d412d659060cad217ebc63d29b592494`，并将 `gpui_renderer_d3d11` 指向本地 `vendor-gpui/gpui_renderer_d3d11/`。

本地补丁严格限制在以下职责：
1. 在现有渲染器文件中以最小改动（约 +91/-2 行）接入按指定 DXGI LUID 选卡、视频底层绘制调用、`Device Lost` 代际递增与重建，以及 `swap_chain.Present()` 返回后的回调触发；
2. 新增独立模块 `src/video_layer.rs`，实现视频矩形绘制、按需 4-Pass Dual-Kawase 实时模糊与 `ps_glass` 合成、以及裸 COM vtable 严格 `S_OK` 的 GPU Timestamp 耗时采样。

升级上游 `ely-gpui-pre` 时，须将 `gpui`、`gpui_platform_windows` 与 `vendor-gpui/gpui_renderer_d3d11` 同步升级并完整回归 INV-01 与 D3D11 实机门禁。

## 可选外部运行时资产

- **`ffmpeg.exe`**：可选外部工具，仅用于悬停进度条单帧缩略图抽取（通过子进程调用并设 `CREATE_NO_WINDOW`），不静态链接进主程序。
- **第三方 GLSL 超分着色器**（Anime4K、ArtCNN、CuNNy、FSRCNNX 等）：由用户按需放入 `<data_root>/shaders/` 或 `<exe_dir>/shaders/`，遵循各自上游许可证，不直接合入本仓库源码。

## 许可证

| 组件 | 许可证 | 说明 |
| --- | --- | --- |
| Loomplay 自研源码 | [MIT + No Capture License (MITNC-1.1)](../../LICENSE) | `SPDX-License-Identifier: LicenseRef-MITNC-1.1`，Copyright (c) 2026 Mahjong404 |
| `vendor-gpui/gpui_renderer_d3d11/` | [Apache-2.0](../../vendor-gpui/gpui_renderer_d3d11/LICENSE-APACHE) | 保留上游 GPUI 版权与 Apache-2.0 许可文本 |
| 其余 Rust 依赖 | 详见 `Cargo.lock` | 以 MIT / Apache-2.0 为主 |
| `libmpv-2.dll`（发行包随附） | LGPL-2.1+ / GPL-2.0+（视具体构建） | 仅以独立 DLL 动态链接分发，保持与主程序解耦 |
