# Future Features & Follow-ups (TODO)

[简体中文](../zh_cn/todo.md) · English

## UI Refinement & Visual Polish

- **Figma + Figwright Design-to-Code Polish Pass**: Following the documentation-system PR, perform a dedicated visual and interaction refinement pass using Figma with the Figwright plugin (single player page, real-time frosted glass HUD, Playlist / Danmaku / Enhance sidebars, and popovers), then implement the finalized visuals and interaction logic faithfully in `crates/loom-player-ui` with pure GPUI.

## Maintenance Rules

- Group user-confirmed follow-up items and explicitly deferred polish work by functional area.
- Every addition or expansion requires explicit user confirmation and records only the level of detail confirmed by the user.
- Unconfirmed long-term ideas belong strictly in the Git-ignored local `docs/maybe-todo.md`; never copy them here or pre-abstract interfaces for them.
- Routine bug fixes, engineering debt, and short-term tasks are tracked via Git / Issues / PRs rather than this file.
