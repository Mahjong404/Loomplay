# Loomplay Active Design

[简体中文](../zh_cn/design.md) · English

> **Document Role**: This file tracks only **confirmed, upcoming design topics awaiting implementation**. Shipped Phase 1–4 rendering, playback, danmaku, sidebar, and packaging designs live in [Architecture](architecture.md) and [ADR](adr.md); unconfirmed long-term ideas stay in the locally ignored `docs/maybe-todo.md`.

---

## Topic 1: Single-Page UI Visual & Interaction Refinement (Pending Figma Finalization)

- **Status**: Scheduled immediately after the documentation-system PR; implementation has not started.
- **Scope**: Visual hierarchy, spacing, radii, typography, iconography, glass tuning, and micro-interaction polish strictly inside `crates/loom-player-ui`. The D3D11 render pipeline, mailbox contracts, and INV-01 boundaries in `loom-player-core` / `loom-mpv` remain unchanged.

### Workflow Constraints

1. **Design First**: Finalize the visual and interaction specification for the single player page (Standard, Wide, Fullscreen glass HUD, three sidebars, bottom popovers, and empty state) in Figma using the Figwright plugin;
2. **Pure GPUI Implementation**: Hand-implement the finalized design tokens, layout, and states in `crates/loom-player-ui` with pure GPUI `0.3.0` (maintaining zero `Ely-GPUI-Components` dependency);
3. **Invariant Guardrails**:
   - Preserve theme-independent `GlassTokens` WCAG AA (`>= 4.5:1`) contrast unit tests on both pure black and pure white video backgrounds;
   - Keep `blur_rects` empty whenever the HUD auto-hides (`0` GPU blur cost);
   - Preserve orthogonal `ViewState`, unified `Esc` stack, drag-to-seek, decoupled hold-`→` `2.0x` (with focus-loss cancel), scrollable playlists, and text-input shortcut isolation;
   - Preserve `reduced_motion` and `double_click_fullscreen` behavior from `settings.toml`.

### Acceptance Criteria

- `./scripts/loomplay-msvc.ps1 -Action All -Release -Locked` passes cleanly (including INV-01, Clippy `-D warnings`, and all unit tests);
- Manual desktop visual & interaction regression (Dark/Light toggle, 2.5s fullscreen glass auto-hide, long playlist/danmaku scrolling and search, narrow-window drawer collapse, mini always-on-top, and cross-monitor scaling);
- Once merged to `main`, consolidate durable visual specifications into [Architecture](architecture.md) and remove this completed topic from `design.md`.
