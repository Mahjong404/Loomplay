# Default Keybindings & Mouse Controls

[简体中文](../zh_cn/keys.md) · English

## Keyboard Shortcuts

While the playlist filter, danmaku keyword input, or danmaku timeline search box is active, keystrokes are captured by that input and will not trigger playback shortcuts. Press `Enter` or `Esc` to exit text input mode.

| Key | Action |
| --- | --- |
| `Space` / `K` | Play / Pause |
| `→` (short tap) | Seek forward `5s` |
| `→` (hold `>= 260ms`) | Temporary `2.0x` speed (restores prior speed on release or window blur) |
| `←` | Seek backward `5s` |
| `↑` / `↓` | Volume `+5%` / `-5%` (up to `150%`) |
| `M` | Toggle mute |
| `D` | Toggle danmaku and clear overlay immediately (independent of subtitles) |
| `C` / `X` / `Z` | Speed `+0.25x` / `-0.25x` (`0.25x–3.0x`) / Reset `1.0x` |
| `,` / `.` | Frame step backward / forward |
| `PageUp` / `PageDown` or `[` / `]` | Previous / Next episode |
| `W` / `T` | Toggle right sidebar |
| `F` | Toggle Fullscreen |
| `P` | Toggle Single-Window Mini Always-on-Top |
| `Alt+1` / `Alt+2` / `Alt+3` | Open or switch Playlist / Danmaku / Enhance sidebar or drawer |
| `Ctrl+I` | Toggle GPU & render stats card in Enhance panel |
| `S` | Save screenshot to `<data_root>/screenshots/` (**OFF by default**; enable in Settings) |
| `Ctrl+Q` | Quit Loomplay |
| `Esc` | Unified unwind stack (Input → Settings Modal → Context Menu → Popover → Drawer → Fullscreen → Mini) |

## Mouse Controls

| Action | Behavior |
| --- | --- |
| Left-click video canvas | Dismiss open overlays/menus/input focus; otherwise toggle Play / Pause after `220ms` disambiguation (`left_click_pause`) |
| Double-click video canvas | Toggle Fullscreen by default (cancels pending single-click pause); toggles Play / Pause when `double_click_fullscreen = false` in `settings.toml` |
| Right-click video canvas | Open hierarchical context menu (mpv-inspired layout, `Quit Ctrl+Q` at bottom) |
| Drag / double-click top bar | Move window / maximize or restore |
| Hover / click / drag timeline | Show timestamp & thumbnail preview / jump / live drag-to-seek (`65ms` throttle + exact release commit) |
| Click time readout | Toggle elapsed/total vs elapsed/remaining time |
| Drag-and-drop files or folders | Automatically opens videos, folders, external subtitles, or local danmaku |
