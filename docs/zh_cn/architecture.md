# Loomplay 架构

简体中文 · [English](../en_us/architecture.md)

## 1. 产品定位与范围

Loomplay 是 LoomFamily 产品矩阵中的原生桌面媒体播放器，当前版本（Windows x64）聚焦「类 B 站单播放页 + 同目录选集 / 本地弹幕 / 画质增强侧边栏」完整闭环：

- 直接驱动 `libmpv` D3D11 `gpu-next` 渲染管线（零修改 mpv 源码），保留硬件解码、HDR 色调映射、GLSL 超分与帧同步插帧能力；
- 通过零拷贝同 LUID 双设备共享纹理将视频合成为 GPUI 单窗口底层，并按需叠加实时视频背景毛玻璃 HUD；
- 所有配置、历史、缓存与截图严格隔离在独立数据根内，不读写主机已有 mpv 安装目录，也不为未确认的远期设想（`docs/maybe-todo.md`）预留接口。

## 2. 技术栈与 Workspace 依赖闭包

### 2.1 固定基线

- **Rust**：`1.100.1`（`edition = "2024"`），Windows 目标为 `x86_64-pc-windows-msvc`；
- **UI 框架**：纯 GPUI `=0.3.0`（`ELY-Open-Source/ely-gpui-pre` @ `ade769f7d412d659060cad217ebc63d29b592494`），不引入 `Ely-GPUI-Components`，`gpui` 核心 crate 零改动；
- **媒体引擎**：动态加载 `libmpv-2.dll`（`v0.42.0+` 原生 `MPV_RENDER_API_TYPE_D3D11` + `gpu-next`）。

### 2.2 Workspace 成员与 INV-01 隔离约束

| 成员 / 模块 | 允许依赖 GPUI | 职责边界 |
| --- | --- | --- |
| `crates/loom-player-core` | **禁止（INV-01）** | 纯领域逻辑：3 态视图状态机与统一 `Esc` 消费栈、播控 / 长按倍速 / `220ms` 左键防抖 / HUD 自动隐藏、同目录自然序选集分类、活动窗口 `osd-overlay` 弹幕调度器、互斥超分与幂等插帧预设、`settings.toml` / `history.json` 原子与安全持久化 |
| `crates/loom-mpv` | **禁止（INV-01）** | 动态 `libmpv-2.dll` FFI、DXGI 适配器与显示器 LUID 选卡、裸 COM vtable 严格 `AcquireSync`、3 槽 Mailbox 状态机、`Condvar` 渲染线程与 `Device Lost` 恢复、单工作线程有界 LRU 缩略图、Win32 原生对话框 / 刷新率 / 置顶小窗 |
| `vendor-gpui/gpui_renderer_d3d11` | GPUI 渲染层 | 基于 `ely-gpui-pre` 的最小补丁（`src/video_layer.rs` + 少量钩子）：D3D11 视频矩形绘制、按需 4-Pass Dual-Kawase 毛玻璃、GPU Timestamp 查询、`Device Lost` 代际递增与 `Present` 后回调 |
| `crates/loom-player-ui` | 纯 GPUI 0.3.0 | 视觉 Token（`ThemeTokens` / `GlassTokens` / `LayoutTokens` / `MotionTokens`）、圆角单色 SVG 图标（`icons.rs`）、最小复用原子件与滑块（`widgets.rs`）、40px 顶栏、统一经典/胶囊底栏与浮层、mpv 风格分级右键菜单（`context_menu.rs`）、轻量设置弹窗（`settings_modal.rs`）、三大侧栏（选集 / 弹幕 / 增强） |
| `apps/loomplay` | 装配入口 | Windows x64 单窗口应用入口、`PlayerController` 协调层与自动化门禁验证器（`verify.rs`） |

CI 与本地 `scripts/loomplay-msvc.ps1` 通过 `cargo tree --quiet --prefix none --locked -p <crate>` 强制校验 `loom-player-core` 与 `loom-mpv` 依赖树中不出现任何 `gpui*` 包（INV-01）。

## 3. D3D11 双设备渲染管线与 3 槽 Mailbox

### 3.1 同 LUID 双独立设备

为避免 `mpv`（`libplacebo` / `gpu-next`）与 GPUI 共享单个 `ID3D11Device` 在重着色器并发下触发 NVIDIA 驱动崩溃，两端分别在**同一 DXGI Adapter LUID** 上创建独立的 `ID3D11Device`：

- `GpuPreference::Auto` 优先枚举匹配主启动显示器（`HMONITOR`）的硬件适配器；`Discrete` / `Integrated` 按独立显存大小选择；`--adapter <substr>` 支持显式覆写；
- GPUI 启动前通过 `video_layer::set_preferred_adapter_luid` 锁定消费端适配器 LUID，确保两设备零跨适配器拷贝；
- 运行期间每秒检查一次窗口当前所在显示器对应的适配器 LUID，若跨适配器拖屏则在增强面板给出提示。

### 3.2 3 槽 `IDXGIKeyedMutex` Mailbox 状态机

每个生成代际（`MailboxPool`）维护 3 张 `DXGI_FORMAT_B8G8R8A8_UNORM` 共享纹理（`D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`），通过裸 COM vtable 调用 `AcquireSync` 严格区分 `S_OK (0)`、`WAIT_TIMEOUT (0x102)`、`WAIT_ABANDONED (0x80)` 与错误码：

- **五态槽位（`SlotState`）**：
  - `Free`：互斥锁停在 Key `0`，可供生产端写入；
  - `Writing`：生产端正在获取或渲染该槽位；
  - `Published`：互斥锁停在 Key `1`，等待消费端切入（生产超速时可回收过期未消费的 `Published` 槽位）；
  - `Displayed`：消费端在暂停、悬停与毛玻璃重绘期间持续持有 Key `1`，直到新帧到达才原子交换并 `ReleaseSync(0)`；
  - `Broken`：遭遇 `WAIT_ABANDONED` 或 `ReleaseSync` 失败的槽位立即隔离，等待重建，绝不再被误分配。
- **严格 Key 一致性（`WriteFinish`）**：
  - 仅当渲染成功且 `Flush()` + `ReleaseSync(1)` 成功时转为 `Published`；
  - 渲染失败时主动 `ReleaseSync(0)` 回归 `Free`（若 `ReleaseSync(0)` 失败则标记 `Broken` 并请求恢复）；
  - 回收 `Published` 槽位（Key `1`）发生 `Timeout` 时恢复为 `Published`（`RestorePublished`），绝不误标为 `Free`。

### 3.3 连续 Resize 旧帧保留（`GenerationRetainer`）

窗口拖动缩放时，渲染线程先合并队列中连续到达的 `Resize` 指令，仅对最新尺寸重建 3 槽池：

- 若切出的旧 `active` 池持有 `Displayed` 帧，移入 `retiring` 保留直至新代际首帧被消费端成功切入；
- 若连续触发 `A → B → C` 缩放且 B 尚未显示首帧，丢弃 B 并继续保留 A 在 `retiring` 中，彻底消除连续缩放黑闪；
- 暂停态 Resize 后自动设置 `force_render = true`，驱动 mpv 在新尺寸上重绘当前暂停帧。

### 3.4 `Device Lost` 与 `WAIT_ABANDONED` 跨代际隔离恢复

- GPUI D3D11 发生 `Device Lost` 重建时，`video_layer` 递增 `device_generation` 并重新注册新消费端 `ID3D11Device`；
- 消费端检测到 `device_generation` 变化或 `abandoned_recovery_flag` 置位时，**同步**调用 `engine.recover_device_lost(latest_dev, latest_gen)`，先经 `mailbox.begin_recovery()` 立即阻断旧设备 SRV 返回（`acquire_for_display` 严格校验 `consumer_device_gen == expected_consumer_gen && !recovering`），再通知渲染线程重建；
- 渲染线程在销毁旧 `MpvRenderContext` **之前**快照 `(path, playback-time, pause)`，按顺序重建生产端 `ID3D11Device`、3 槽 Mailbox、`MpvRenderContext` 并通过 `loadfile <path> replace -1 start=<pos>` 恢复播放；
- 仅在重建后首帧真实渲染并发布（`WriteFinish::Published`）时递增 `recoveries_completed`；任一步骤失败记入 `recoveries_failed` 并记录错误。

### 3.5 事件驱动唤醒与呈现时序

- `mpv_render_context_set_update_callback` 仅唤醒渲染线程 `Condvar`；渲染线程发布新帧后经 `async_channel::bounded(1)`（满则合并）推送 GPUI 主线程执行 `window.refresh()`，严禁使用短周期 `timer` 轮询驱动视频帧；
- `mpv_render_context_report_swap()` 严格在 `swap_chain.Present()` 返回后由 `video_layer::notify_presented()` 回调触发；
- `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12` 按同步模式切换：默认 `video-sync=audio`（开启音频）传 `1` 遵循 `mpv/render.h` 同步契约，开启 `display-resample` 插帧预设时传 `0` 避免高刷阻塞。

## 4. `video_layer`、双层材质与按需 Dual-Kawase 实时模糊

`vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs` 在 GPUI 主渲染目标绘制视频矩形后，仅当 `blur_rects` 非空时才执行 4-Pass Dual-Kawase 金字塔模糊（`原图 → 1/2 → 1/4 → 1/8 → 1/4`）与 `ps_glass` 圆角混合：

- **双层材质（默认 `Acrylic`，可选 `Glass` / `Mica`）**：
  - 窗口外框与实色侧栏：Windows 11 原生 `DWMWCP_ROUND`（`8px`，全屏 `DWMWCP_DONOTROUND`）配合 `DWMSBT_TRANSIENTWINDOW`（亚克力）/ `Blurred`（毛玻璃）/ `DWMSBT_MAINWINDOW`（云母），支持运行期实时切换与 `0.40–0.98` 背景透明度调节；
  - 视频上方 HUD 与全部可见二级浮层（顶栏、全屏/胶囊底栏、抽屉、右键分级菜单、设置弹窗、控制浮层、跳过胶囊、悬停缩略图卡、OSD Toast）：统一纳入 `blur_rects`，通过 `material_params` 在 `ps_glass` 内呈现亚克力（饱和度 + 微噪点 + 亮度混合 + 顶部微高光）/ 毛玻璃基线 / 云母质感；
- 默认透明度（`Acrylic 0.76` / `Glass 0.76` / `Mica 0.80`）均经单测数学验证在纯黑/纯白视频底上满足 WCAG AA `>= 4.5:1`；
- HUD 自动隐藏（2.5s 无交互）时 `blur_rects` 严格为空，模糊与混合 Pass 完全跳过（`0` GPU 开销）；
- GPU 耗时统计采用 4 槽 `D3D11_QUERY_TIMESTAMP_DISJOINT` + `D3D11_QUERY_TIMESTAMP` 环形缓冲，通过裸 COM vtable 调用 `GetData` 并严格校验三项均返回 `S_OK (0)` 后才回收计时槽。

## 5. 单播放页 UI 外壳与 `PlayerController` 协作

- **解耦边界**：`crates/loom-player-ui` 不依赖 `loom-mpv`，通过不可变快照结构体（`state.rs`）接收状态，通过 `PlayerCommand` 回调将用户意图派发给 `apps/loomplay/src/controller.rs`。
- **3 态独立播放器视图状态机**：`ViewState` 收敛为 `Standard`（单一 `sidebar_collapsed` 控制侧栏收放，移除原独立宽屏/铺满拆分）、`MiniOnTop` 与 `Fullscreen`，配合统一 `Esc` 消费栈（`TextInput → SettingsModal → ContextMenu → Popover → OverlayDrawer → Fullscreen → MiniOnTop`）。
- **低占用同步**：目录扫描阶段缓存剧集 `path_hash` 与伴生字幕/弹幕标记（零逐帧磁盘 stat）；弹幕时间轴通过 `Arc<Vec<(f64, String)>>` 共享；UI 同步任务仅在播放且有已启用的本地弹幕时以 33ms 驱动弹幕位置，其余场景以 200–250ms 轻量检查，且 `PlayerShellView::sync_ui_state` 仅在快照字段实际变化时才调用 `cx.notify()`。
- **瞬态交互安全**：视频左键单击播放/暂停（`ClickDisambiguator`，`220ms` 单次定时器消歧，关浮层/菜单优先且双击无闪断）与长按 `→` 临时 `2.0x`（`265ms` 单次定时器）均通过 `observe_window_activation` 与 `on_blur` 在窗口失焦时安全取消并结束进行中的拖动 Seek。
- **单线程异步缩略图**：`ThumbnailService` 使用单一后台工作线程 + `Condvar` 合并最新 `2s` 分桶请求（等待剩余 `60ms` 防抖），Windows 进程标志设 `CREATE_NO_WINDOW (0x08000000)`，完成后经 `async_channel` 主动推送 UI 回填静止悬停卡片。

## 6. 无冲突本地弹幕与双字幕

- `loom-player-core::danmaku` 负责 B 站 `.xml` 与 `.ass` 解析以及按当前媒体时间确定性排布 `osd-overlay`（`format=ass-events`，`1920×1080`）；
- `PlayerController::last_danmaku_payload: Option<String>` 仅在 `set_danmaku_overlay` 返回 `Ok(())` 后更新，确保关闭弹幕（`D`）或过滤结果为空时稳定下发 `format=none` 清屏；
- 主字幕（`sid`）与副字幕（`secondary-sid`）由 mpv 独立维护，与弹幕层彻底隔离；同目录同名 `.ass` 严格归属外挂字幕，仅 `.xml` 与 `*.danmaku.ass` 自动识别为伴生弹幕。

## 7. 持久化、配置安全与隔离边界

- 数据根解析优先级：`--root <dir>` > `LOOMPLAY_ROOT` > `%APPDATA%\Loomplay`（自动化验证模式未传 `--root` 时默认落入 `%TEMP%\loomplay-verify`）；
- 启动时 `config=no`，在锁定 `load-scripts=no`、`osc=no`、`vo=libmpv` 之前可选加载隔离目录内的 `<data_root>/mpv.conf`；
- `Settings::load_safe` 与 `HistoryStore::load_safe` 明确区分文件不存在与解析错误：解析失败时以默认值运行、在界面给出告警并阻塞写入，保护原文件不被静默覆写；
- 正常写入统一经临时文件 + 原子重命名（`save_atomic`）。

## 8. 源码入口

| 路径 | 说明 |
| --- | --- |
| [apps/loomplay/src/main.rs](../../apps/loomplay/src/main.rs) | 应用入口、CLI 解析、窗口/设备绑定、事件驱动刷新与自适应同步循环 |
| [apps/loomplay/src/controller.rs](../../apps/loomplay/src/controller.rs) | `PlayerController`：播放生命周期、EOF 自动连播、轨道恢复、弹幕驱动、历史与设置持久化 |
| [apps/loomplay/src/verify.rs](../../apps/loomplay/src/verify.rs) | 走正式控制器路径的 Phase 1 / Phase 3 自动化门禁与硬断言 |
| [crates/loom-mpv/src/engine.rs](../../crates/loom-mpv/src/engine.rs) | `MpvEngine`：渲染线程、命令合并、`Device Lost` 恢复、超分文件校验与 mpv 控制 |
| [crates/loom-mpv/src/mailbox.rs](../../crates/loom-mpv/src/mailbox.rs) | 3 槽 `VideoMailbox`、`MailboxSchedule` 与 `GenerationRetainer` |
| [crates/loom-mpv/src/dxgi.rs](../../crates/loom-mpv/src/dxgi.rs) | DXGI 适配器/显示器 LUID 选卡与裸 vtable 严格 `AcquireSync` |
| [crates/loom-mpv/src/thumbnail.rs](../../crates/loom-mpv/src/thumbnail.rs) | 单工作线程 `CREATE_NO_WINDOW` 有界 LRU 缩略图服务 |
| [vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs](../../vendor-gpui/gpui_renderer_d3d11/src/video_layer.rs) | 视频底层合成、按需 Dual-Kawase 毛玻璃与严格 `S_OK` GPU 计时 |
| [crates/loom-player-core/src/](../../crates/loom-player-core/src) | 视图状态机、播控、选集、弹幕调度、画质预设、历史与设置 |
| [crates/loom-player-ui/src/](../../crates/loom-player-ui/src) | 主题/毛玻璃 Token、顶栏、底栏与浮层、三大侧栏、单页外壳 |
