# Loomplay 当前设计

简体中文 · [English](../en_us/design.md)

> **文档角色说明**：本文件仅记录**已确认、即将实施或持续演进的活跃设计专题**。已落地的 UI 视觉精修、双层材质（Acrylic / Glass / Mica + 可调透明度）、3 态视图、统一经典/胶囊底栏、mpv 风格右键菜单与设置弹窗均已归档至 [架构](architecture.md)、[功能](features.md) 与 [快捷键](keys.md)；未确认的远期设想仅保存在本地忽略的 `docs/maybe-todo.md`。

---

## 专题 1：Figma + Figwright 像素精调与下一轮 UI 迭代

- **状态**：基础精修版已落地合入；待后续启用 Figwright 后在 Figma 新建独立文件夹进一步精调。
- **范围与后续候选方向**：
  - 按真机体验持续打磨经典 / 胶囊底栏、右键分级菜单、设置弹窗与三大侧栏排版细节；
  - 独立评估 `morpheusicons` 纯计算核心用于 SVG 图标切换动效（零额外 `gpui` 依赖、零常驻轮询、遵循 `reduced_motion`）；
  - 保持所有既有不变量：`GlassTokens` WCAG AA `>= 4.5:1` 单测、HUD 自动隐藏时 `blur_rects` 为空（`0` GPU 模糊开销）、INV-01 零 `gpui` 依赖闭包。
