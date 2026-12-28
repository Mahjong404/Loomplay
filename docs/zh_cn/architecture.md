# Loomplay 架构

## 模块边界

- `crates/loom-player-core`（零 `gpui` 依赖）：正交视图状态机、统一 `Esc` 消费栈、播控与长按倍速/HUD 自动隐藏、同目录自然序选集、`osd-overlay` 活动窗口弹幕调度器、互斥超分与幂等插帧预设、`history.json` 与 `settings.toml` 原子持久化。
- `crates/loom-mpv`（零 `gpui` 依赖）：`libmpv-2.dll` 动态 FFI（`d3d11:gpu-next`、`MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12`、`mpv_command_node`）、DXGI LUID 选卡、裸 COM vtable 严格 `HRESULT == S_OK` `AcquireSync`、3 槽 Mailbox（`Free | Writing | Published | Displayed`）、事件驱动渲染线程与 `Device Lost` 恢复、有界 LRU 异步缩略图缓存、Win32 原生对话框与置顶小窗/刷新率探测。
- `vendor-gpui/gpui_renderer_d3d11`：基于 `ely-gpui-pre`（`gpui 0.3.0`）的最小 D3D11 视频底层 + 按需 4-Pass Dual-Kawase 实时视频毛玻璃与 `Present` 后回调补丁（`gpui` 核心 crate 零改动）。
- `crates/loom-player-ui`（纯 GPUI 0.3.0）：`ThemeTokens`、独立高对比 `GlassTokens`（WCAG AA）、`MotionTokens`、自绘 `40px` 顶栏、交互式进度条与悬停缩略图、底栏与双字幕/音轨/倍速/音量浮层、右侧三栏（选集/弹幕/增强）。
- `apps/loomplay`：Windows x64 单窗口应用入口与 `PlayerController` 装配层。

## 核心工程契约

1. **INV-01 零 GPUI 污染**：`loom-player-core` 与 `loom-mpv` 依赖树严禁出现 `gpui`。
2. **双设备 3 槽 Mailbox**：`mpv` 与 `GPUI` 同 DXGI LUID、双独立 `ID3D11Device`，暂停态消费端持续持有 `Displayed` 槽位，Resize 保留旧代际帧直至新尺寸首帧发布，`Device Lost` 自动快照进度并重建生产端续播。
3. **事件驱动与呈现时序**：`Condvar` + `async_channel::bounded(1)` 推送唤醒，严禁短周期 `timer` 轮询；`mpv_render_context_report_swap()` 仅在 `swap_chain.Present()` 返回后触发。
4. **双字幕与弹幕无冲突**：弹幕经 `osd-overlay`（`format=ass-events`）渲染，与 `sid` / `secondary-sid` 完全隔离；同目录同名 `.ass` 默认归属外挂字幕。
5. **配置隔离**：所有配置、历史与着色器缓存隔离在 `%APPDATA%\Loomplay\`（或 `LOOMPLAY_ROOT` / `--root`），可选加载 `<data_root>/mpv.conf` 透传，不触碰外部 mpv 安装目录。
