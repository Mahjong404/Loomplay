# Loomplay Active Design

[简体中文](../zh_cn/design.md) · English

> **Document Role**: This file tracks only **confirmed, upcoming or actively iterating design topics**. Shipped UI polish, dual-layer materials (Acrylic / Glass / Mica + adjustable opacity), 3-mode view state, unified Classic/Capsule control bar, mpv-style context menu, and Settings modal are archived in [Architecture](architecture.md), [Features](features.md), and [Keys](keys.md); unconfirmed long-term ideas stay in locally ignored `docs/maybe-todo.md`.

---

## Topic 1: Figma + Figwright Pixel Refinement & Next UI Iteration

- **Status**: Foundational UI polish is implemented and merged; ready for subsequent Figma refinement in a standalone folder once Figwright is enabled.
- **Scope & Follow-Up Candidates**:
  - Continue refining Classic / Capsule bottom bars, hierarchical context menu, Settings modal, and sidebar details from real-device review;
  - Run an isolated spike evaluating `morpheusicons` pure interpolation core for SVG icon transitions (zero extra `gpui` dependency, zero idle polling, respecting `reduced_motion`);
  - Preserve all existing invariants: `GlassTokens` WCAG AA (`>= 4.5:1`) unit tests, empty `blur_rects` on HUD auto-hide (`0` GPU blur cost), and INV-01 zero-`gpui` closure.
