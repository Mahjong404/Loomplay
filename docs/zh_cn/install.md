# 安装与部署 Loomplay

简体中文 · [English](../en_us/install.md)

当前版本面向 **Windows 11 x64（D3D11）**，以绿色便携 ZIP 形式分发，不修改系统注册表，不接管系统文件关联，也不读写主机已有的其他 `mpv` 配置目录。

## 便携包目录布局

运行 `scripts/package-windows.ps1` 生成 `target/release/Loomplay-windows-x64.zip`，解压后包含：

```text
Loomplay-windows-x64/
├── loomplay.exe        # 主程序
├── libmpv-2.dll        # 配套动态库（v0.42.0+，原生支持 d3d11:gpu-next）
├── LICENSE             # MITNC-1.1 许可证
├── README.md           # 项目简介
├── docs/               # 随包双语文档
└── shaders/            # 可选第三方 GLSL 超分着色器放置目录（默认为空）
```

保持 `loomplay.exe` 与 `libmpv-2.dll` 位于同一目录，直接双击或在命令行运行 `loomplay.exe [视频路径]` 即可启动。

下载或分发便携包后，可用 PowerShell 校验 SHA-256：

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath 'Loomplay-windows-x64.zip'
```

## 运行时依赖与可选外部资源

### 1. `libmpv-2.dll`（必需）

便携包已随附匹配版本的 `libmpv-2.dll`。从源码运行或自定义动态库时，程序按以下优先级查找：

1. 命令行参数 `--dll <路径>`
2. 环境变量 `LOOMPLAY_MPV_DLL`
3. `<exe_dir>/libmpv-2.dll`
4. 工作区相对路径 `vendor/mpv-dev/libmpv-2.dll`

要求 `libmpv-2.dll` 为支持 `MPV_RENDER_API_TYPE_D3D11` 与 `gpu-next` 的 `v0.42.0+` Windows x64 构建。

### 2. `ffmpeg.exe`（可选，用于进度条悬停缩略图）

出于包体积与许可证边界考虑，默认便携包不强制捆绑静态 `ffmpeg.exe`。悬停进度条预览图按以下顺序查找 `ffmpeg.exe`：

1. `<exe_dir>/ffmpeg.exe`（打包时传入 `-FfmpegExe` 或手动放入程序目录）
2. `<data_root>/bin/ffmpeg.exe`
3. 系统 `PATH` 中的 `ffmpeg`

未检测到 `ffmpeg.exe` 时，播放与拖动 Seek 完全不受影响，悬停预览卡自动退化为纯时间戳显示。

### 3. GLSL 超分着色器（可选，用于增强面板超分预设）

默认便携包不捆绑第三方 `.glsl` 着色器。程序按 `<data_root>/shaders/` → `<exe_dir>/shaders/` 依次查找以下相对路径：

| 预设 | 预期相对路径 | 缩放激活阈值 |
| --- | --- | --- |
| 动画轻度（Anime4K M） | `Anime4K_Clamp_Highlights.glsl`、`Anime4K_Restore_CNN_M.glsl`、`Anime4K_Upscale_CNN_x2_M.glsl` | `> 1.2×` |
| 动画高清（Anime4K UL） | `Anime4K_Clamp_Highlights.glsl`、`Anime4K_Restore_CNN_UL.glsl`、`Anime4K_Upscale_CNN_x2_UL.glsl` | `> 1.2×` |
| ArtCNN | `ArtCNN/ArtCNN_C4F16.glsl` | `> 1.2×` |
| CuNNy | `CuNNy/CuNNy-4x16-DS.glsl` | `> 1.3×` |
| FSRCNNX | `FSRCNNX_x2_8_0_4_1.glsl` | `> 1.2×` |

缺少对应 `.glsl` 文件时，增强面板会明确显示缺失文件名并清空 `glsl-shaders`，不会虚报超分已生效。

## 数据目录与配置隔离

Loomplay 所有运行时状态均写入独立数据根（优先级：`--root <目录>` > `LOOMPLAY_ROOT` > `%APPDATA%\Loomplay`）：

```text
<data_root>/
├── settings.toml       # 用户设置（原子写入）
├── history.json        # 播放进度、完成态、单视频轨道与片头片尾标记（原子写入）
├── mpv.conf            # 可选高级透传配置（在锁定 vo=libmpv / osc=no / load-scripts=no 前加载）
├── bin/                # 可选外置 ffmpeg.exe
├── shaders/            # 可选 GLSL 超分着色器
├── shader-cache/       # mpv GPU 着色器编译缓存（冷热启动加速）
├── screenshots/        # 截图输出（loomplay-<epoch_ms>-<seq>.png）
└── logs/               # mpv 运行日志（loomplay-mpv.log）
```

> 若手动编辑 `settings.toml` 或 `history.json` 导致语法解析失败，Loomplay 启动时会以默认值运行并弹出提示，同时**拒绝覆写原文件**，避免丢失既有配置。

## 更新与卸载

- **更新**：关闭正在运行的 Loomplay，替换整个解压目录即可；`%APPDATA%\Loomplay` 中的设置、历史和着色器缓存自动保留。
- **卸载**：直接删除便携程序目录；如需彻底清除配置与缓存，一并删除 `%APPDATA%\Loomplay`（或自定义的 `LOOMPLAY_ROOT` 目录）。
