# Loomplay 架构决策记录（ADR）

简体中文 · [English](../en_us/adr.md)

本文档按架构层级记录 Loomplay 的长期工程决策、背景依据、权衡与影响。普通实现改动由 Git 提交历史承载。

---

## 平台与 UI 框架

### ADR-01：采用纯 GPUI `0.3.0`（`ely-gpui-pre`），不引入 `Ely-GPUI-Components`，`gpui` 核心零改动

- **背景**：Loomplay 需要与 LoomFamily（Loomterm 等）共享原生桌面技术栈，同时聚焦单播放页、极低占用与实时视频背景毛玻璃。
- **决策**：固定使用 `ELY-Open-Source/ely-gpui-pre`（`gpui = "=0.3.0"`）并手写轻量 `crates/loom-player-ui`，不引入 `Ely-GPUI-Components`；所有视频层与毛玻璃能力封装在本地补丁 `vendor-gpui/gpui_renderer_d3d11`，保持 `gpui` 核心 crate 零改动。
- **权衡与影响**：避免第三方组件库升级耦合与冗余编译体积，后续视觉精修（Figma + Figwright）可直接按设计稿精确控制每个控件与毛玻璃区域；代价是基础控件（滚动列表、搜索框、浮层）由项目自行维护。

### ADR-02：保持核心业务与媒体引擎零 GPUI 依赖（INV-01）

- **背景**：桌面渲染层与无头逻辑耦合会导致单元测试困难、重编译慢且难以隔离平台边界。
- **决策**：强制 `crates/loom-player-core` 与 `crates/loom-mpv` 零依赖 `gpui*`，并在本地脚本与 GitHub Actions CI 中通过 `cargo tree --quiet --prefix none --locked` 自动门禁阻断。
- **影响**：核心状态机、弹幕调度、选集、Mailbox 调度与配置持久化均可独立快速单测，UI 层仅通过不可变快照与命令回调交互。

---

## 渲染管线与并发可靠性

### ADR-03：选用原生 `libmpv` `MPV_RENDER_API_TYPE_D3D11`（`gpu-next`），零修改 mpv 源码

- **背景**：需要在不牺牲 `mpv` `gpu-next` 画质（硬解、HDR、GLSL 超分、插帧）的前提下实现 GPUI 同窗口自合成与实时视频毛玻璃。
- **决策**：动态加载支持 `MPV_RENDER_API_TYPE_D3D11` 的 `libmpv-2.dll`（`v0.42.0+`），不采用 `wid` 子窗口遮挡方案，也不维护自定义 mpv Fork。
- **权衡与影响**：完全避免 Win32 子窗口 `wid` 无法叠加透明/毛玻璃 GPUI HUD 的结构限制，且无需承担维护 mpv 补丁的长期成本。

### ADR-04：同 LUID 双独立 `ID3D11Device` + 3 槽 `IDXGIKeyedMutex` Mailbox

- **背景**：前期实证（NVIDIA 驱动 `595.79`）表明，当 `mpv` 与 GPUI 共享同一个 `ID3D11Device` 并运行重 GLSL 超分着色器时，驱动层并发访问会崩溃（`nvwgf2umx.dll + 0x62a671`）。
- **决策**：`mpv` 与 GPUI 分别在**同一 DXGI Adapter LUID** 上创建独立的 `ID3D11Device`，通过 3 槽 `D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX` 纹理交换帧；消费端持续持有 `Displayed` 槽位以安全支持暂停态重绘与毛玻璃，生产端可回收过期 `Published` 槽位以防写端阻塞，连续 Resize（`A → B → C`）经 `GenerationRetainer` 保留最后一张有效 `Displayed` 帧，`Device Lost` 按消费设备代际同步隔离旧 SRV。
- **权衡与影响**：彻底消除驱动并发崩溃，同时实测 GPU Copy 引擎占用 `0–0.01%`（零跨适配器拷贝）；代价是需要严格维护互斥锁 Key 与软件槽位状态一致性（`WriteFinish` / `SlotState::Broken`）。

### ADR-05：通过裸 COM vtable 严格校验 `AcquireSync` 与 `GetData` 的 `HRESULT == S_OK`

- **背景**：`windows 0.62` 将正数 HRESULT（如 `WAIT_TIMEOUT = 0x102`、`WAIT_ABANDONED = 0x80`、`S_FALSE = 1`）折叠进 `Ok(())`，直接调用封装方法会导致无锁纹理竞态或未完成 GPU 计时查询被提前回收。
- **决策**：对 `IDXGIKeyedMutex::AcquireSync` 与 `ID3D11DeviceContext::GetData` 一律经裸 COM vtable 获取原始 `HRESULT` 并严格匹配 `hr.0 == 0`（`S_OK`）。
- **影响**：根除静音竞态与脏计时样本，任何 `WAIT_ABANDONED` 均可被精确捕获并触发设备/Mailbox 重建。

### ADR-06：事件驱动唤醒、Present 后 `report_swap()` 与模式感知 `BLOCK_FOR_TARGET_TIME = 12`

- **背景**：Windows 默认 `15.625ms` 系统时钟滴答会将 `timer(4ms)` 轮询量化锁死在 `64Hz`；提前调用 `report_swap()` 会引发 `vo_delayed` 累积；而错误枚举值（`11` 为 `NEXT_FRAME_INFO`）或默认音频同步下忽略目标呈现时间会导致音画时序偏移。
- **决策**：
  1. 视频刷新严格由 `Condvar` + `async_channel::bounded(1)` 事件驱动；
  2. `mpv_render_context_report_swap()` 仅在 `swap_chain.Present()` 返回后调用；
  3. 锁定常量 `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12`（单测守卫），默认 `video-sync=audio`（开启音频）传 `1`，`display-resample` 插帧传 `0`。
- **影响**：在 165Hz / 200Hz 高刷屏上实现满帧、0 掉帧、0 延迟，同时满足默认音频同步的 `render.h` 时序契约。

---

## 媒体交互与界面契约

### ADR-07：弹幕经 `osd-overlay` 与双字幕彻底隔离，同名 `.ass` 默认归属外挂字幕

- **背景**：将弹幕塞入 `secondary-sid` 会与双语字幕冲突，且同目录同名 `.ass` 绝大多数情况下是精校字幕而非弹幕。
- **决策**：弹幕统一由 `loom-player-core::danmaku` 调度并经 `mpv_command_node` 下发至独立 `osd-overlay`（`id = 1`、`format=ass-events`、`1920×1080`）；仅自动识别 `.xml` 与 `*.danmaku.ass` 为伴生弹幕，同名 `.ass` 留给 mpv 外挂字幕；仅在命令成功时更新已发送载荷缓存，确保关弹幕（`D`）必发 `format=none`。
- **影响**：实现主字幕 + 副字幕 + 400+ 同时活动弹幕零冲突共存。

### ADR-08：2× 神经超分预设互斥、分算法缩放阈值与诚实文件校验

- **背景**：实测同时叠加双 2× 神经超分（如 Anime4K UL + ArtCNN）会超出中高端独显帧预算；且 mpv `glsl-shaders` 不会在设置属性时立即校验文件缺失，易导致 UI 虚报“已生效”。
- **决策**：所有 2× 超分预设互斥；在写 `glsl-shaders` 前先检查全部必需 `.glsl` 文件是否存在于 `<data_root>/shaders/` 或 `<exe_dir>/shaders/`；常规超分按 `> 1.2×`、CuNNy 按 `> 1.3×` 判定缩放条件，并在面板准确区分缺失、失败、等待放大与满足条件。
- **影响**：杜绝静默空跑与误导性状态提示，避免组合超分导致掉帧。

### ADR-09：视频背景毛玻璃使用独立于明暗主题的 WCAG AA `GlassTokens`

- **背景**：视频画面瞬时亮度可在 `#000000` 至 `#FFFFFF` 间剧烈跳变，跟随亮/暗应用主题切换 HUD 文字极易出现不可读情况。
- **决策**：全屏/铺满/抽屉的悬浮毛玻璃控件固定使用深色半透明叠层与高对比亮色文字（`GlassTokens`，单测守卫纯黑与纯白底对比度均满足 WCAG AA `>= 4.5:1`），独立于应用 `Dark / Light` 主题。
- **影响**：在任意画面内容上保持 HUD 稳定可读。

---

## 配置、资产与仓库工程

### ADR-10：严格配置隔离、非破坏性加载与可选外部资源边界

- **背景**：开发与日常使用均不得污染用户已有 `mpv` 目录；而静态 `ffmpeg.exe` 与第三方 `.glsl` 着色器体积大且许可证各异。
- **决策**：所有运行时数据隔离在 `%APPDATA%\Loomplay`（或 `LOOMPLAY_ROOT` / `--root`）；`settings.toml` / `history.json` 解析失败时保留原文件并阻塞覆写；`ffmpeg.exe`（缩略图）与 `.glsl` 着色器保持可选外置并提供平滑降级。
- **影响**：便携包体积可控（无冗余 GPL 静态二进制耦合），用户手动编辑出错时不会丢失配置。

### ADR-11：SHA-256 Git 对象格式与显式 CI 检出

- **背景**：远端仓库 `Mahjong404/Loomplay` 使用 SHA-256 Git 对象格式，而 `actions/checkout@v4` 默认初始化 SHA-1 仓库会导致检出失败。
- **决策**：本地与 `.github/workflows/ci.yml` 均显式使用 `git init --object-format=sha256` 检出目标提交或 `refs/pull/<n>/merge`。
- **影响**：GitHub Actions `Windows x64` 与 `CI gate` 在 PR 与 `main` 推送下稳定运行。
