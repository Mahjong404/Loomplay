# Loomplay 当前设计

简体中文 · [English](../en_us/design.md)

> **文档角色说明**：本文件仅记录**已确认、即将实施但尚未落地的活跃设计专题**。已完成的 Phase 1–4 渲染底座、播控交互、弹幕、侧栏与打包架构均已归档至 [架构](architecture.md) 与 [ADR](adr.md)；未确认的远期设想仅保存在本地忽略的 `docs/maybe-todo.md`。

---

## 专题 1：单播放页 UI 视觉与交互精修（待 Figma 定稿后实施）

- **状态**：已排期（紧随文档体系 PR 之后），尚未进入编码。
- **目标范围**：仅作用于 `crates/loom-player-ui` 的视觉层级、间距、圆角、排版、图标质感、毛玻璃参数微调与微交互细节，不改变底层 D3D11 渲染管线、Mailbox 契约或 `loom-player-core` / `loom-mpv` 的 INV-01 边界。

### 工作流约束

1. **设计稿先行**：使用 Figma 配合 Figwright 插件产出单播放页（标准模式、宽屏、全屏毛玻璃 HUD、三大侧栏、底栏浮层与空引导页）的视觉定稿；
2. **纯 GPUI 手写落地**：严格对照定稿画面、Token 与交互状态，在 `crates/loom-player-ui` 内以纯 GPUI `0.3.0` 手写绘制，继续保持零 `Ely-GPUI-Components` 依赖；
3. **不变量守卫**：
   - 保持独立于明暗主题的 `GlassTokens` 对比度单测（纯黑/纯白视频底均满足 WCAG AA `>= 4.5:1`）；
   - 保持 HUD 自动隐藏时 `blur_rects` 为空（0 GPU 模糊开销）；
   - 保持正交 `ViewState`、统一 `Esc` 消费栈、拖动 Seek、长按 `→` 临时 2×（含失焦复位）、滚动选集与输入框快捷键隔离行为不回归；
   - 保持 `settings.toml` 的 `reduced_motion` 与 `double_click_fullscreen` 选项持续生效。

### 验收门槛

- `./scripts/loomplay-msvc.ps1 -Action All -Release -Locked` 全绿（含 INV-01、Clippy `-D warnings` 与全部单元测试）；
- 实机桌面目检与交互回归（明/暗主题切换、全屏毛玻璃 2.5s 显隐、长列表选集/弹幕滚动与搜索、窄窗断点抽屉、置顶小窗与跨屏缩放）；
- 精修落地并合入 `main` 后，将稳定视觉规范并入 [架构](architecture.md)，并从本文件移除本专题。
