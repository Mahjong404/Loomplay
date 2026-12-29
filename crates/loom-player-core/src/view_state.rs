//! Simplified 3-mode view state machine for standalone desktop playback
//! (`Standard` with collapsible sidebar, `MiniOnTop`, `Fullscreen`)
//! and unified `Esc` consumption stack.

/// Responsive breakpoint below which the docked sidebar turns into an overlay drawer
/// without mutating the user's preferred `sidebar_collapsed` state.
pub const SIDEBAR_DOCK_BREAKPOINT_PX: f32 = 960.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Playlist,
    Danmaku,
    Enhance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveMode {
    Standard,
    MiniOnTop,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscAction {
    CloseModal,
    CloseContextMenu,
    ClosePopover,
    CloseDrawer,
    ExitFullscreen,
    ExitMiniOnTop,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewState {
    /// Unified sidebar collapse toggle (replaces separate Wide / WindowFill modes).
    pub sidebar_collapsed: bool,
    pub fullscreen: bool,
    pub mini_ontop: bool,
    pub active_tab: SidebarTab,
    pub drawer_open: bool,
}

impl ViewState {
    pub fn effective_mode(&self) -> EffectiveMode {
        if self.fullscreen {
            EffectiveMode::Fullscreen
        } else if self.mini_ontop {
            EffectiveMode::MiniOnTop
        } else {
            EffectiveMode::Standard
        }
    }

    /// Whether the right sidebar is rendered as a permanently docked panel.
    /// Crossing `< 960px` switches presentation to an overlay drawer without
    /// mutating `sidebar_collapsed`.
    pub fn is_sidebar_docked(&self, window_width_px: f32) -> bool {
        self.effective_mode() == EffectiveMode::Standard
            && !self.sidebar_collapsed
            && window_width_px >= SIDEBAR_DOCK_BREAKPOINT_PX
    }

    /// Whether floating HUD surfaces (top bar / bottom bar / overlay drawer)
    /// float directly over the full-bleed video surface.
    pub fn uses_video_glass_hud(&self) -> bool {
        matches!(
            self.effective_mode(),
            EffectiveMode::Fullscreen | EffectiveMode::MiniOnTop
        )
    }

    /// Single toggle for showing/hiding the right sidebar (docked or drawer).
    pub fn toggle_sidebar(&mut self, window_width_px: f32) {
        if self.effective_mode() == EffectiveMode::Standard
            && window_width_px >= SIDEBAR_DOCK_BREAKPOINT_PX
        {
            self.sidebar_collapsed = !self.sidebar_collapsed;
            self.drawer_open = false;
        } else {
            self.drawer_open = !self.drawer_open;
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            self.mini_ontop = false;
        }
    }

    pub fn toggle_mini_ontop(&mut self) {
        if self.mini_ontop {
            self.mini_ontop = false;
        } else {
            self.fullscreen = false;
            self.drawer_open = false;
            self.mini_ontop = true;
        }
    }

    pub fn activate_tab(&mut self, tab: SidebarTab, window_width_px: f32) {
        if self.is_sidebar_docked(window_width_px) {
            self.active_tab = tab;
        } else if self.drawer_open && self.active_tab == tab {
            self.drawer_open = false;
        } else {
            self.active_tab = tab;
            self.drawer_open = true;
        }
    }

    /// Unified `Esc` consumption stack:
    /// Modal -> ContextMenu -> Popover -> OverlayDrawer -> Fullscreen -> MiniOnTop.
    pub fn consume_escape(
        &mut self,
        modal_open: bool,
        context_menu_open: bool,
        popover_open: bool,
    ) -> EscAction {
        if modal_open {
            return EscAction::CloseModal;
        }
        if context_menu_open {
            return EscAction::CloseContextMenu;
        }
        if popover_open {
            return EscAction::ClosePopover;
        }
        if self.drawer_open {
            self.drawer_open = false;
            return EscAction::CloseDrawer;
        }
        if self.fullscreen {
            self.fullscreen = false;
            return EscAction::ExitFullscreen;
        }
        if self.mini_ontop {
            self.mini_ontop = false;
            return EscAction::ExitMiniOnTop;
        }
        EscAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_mode_chain_unwind_restores_sidebar_preference() {
        let mut s = ViewState::default();
        assert_eq!(s.effective_mode(), EffectiveMode::Standard);
        assert!(s.is_sidebar_docked(1280.0));

        s.toggle_sidebar(1280.0);
        assert!(s.sidebar_collapsed);
        assert!(!s.is_sidebar_docked(1280.0));

        s.toggle_fullscreen();
        assert_eq!(s.effective_mode(), EffectiveMode::Fullscreen);

        s.activate_tab(SidebarTab::Enhance, 1920.0);
        assert!(s.drawer_open);

        assert_eq!(
            s.consume_escape(false, false, false),
            EscAction::CloseDrawer
        );
        assert_eq!(s.effective_mode(), EffectiveMode::Fullscreen);

        assert_eq!(
            s.consume_escape(false, false, false),
            EscAction::ExitFullscreen
        );
        assert_eq!(s.effective_mode(), EffectiveMode::Standard);
        assert!(s.sidebar_collapsed);
    }

    #[test]
    fn narrow_breakpoint_preserves_sidebar_collapsed_pref() {
        let mut s = ViewState::default();
        assert!(s.is_sidebar_docked(1280.0));
        assert!(!s.is_sidebar_docked(880.0));
        s.activate_tab(SidebarTab::Danmaku, 880.0);
        assert!(s.drawer_open);
        assert_eq!(
            s.consume_escape(false, false, false),
            EscAction::CloseDrawer
        );
        assert!(!s.sidebar_collapsed);
        assert!(s.is_sidebar_docked(1280.0));
    }

    #[test]
    fn escape_priority_respects_modal_context_menu_and_popover() {
        let mut s = ViewState {
            fullscreen: true,
            drawer_open: true,
            ..Default::default()
        };
        assert_eq!(s.consume_escape(true, true, true), EscAction::CloseModal);
        assert_eq!(
            s.consume_escape(false, true, true),
            EscAction::CloseContextMenu
        );
        assert_eq!(
            s.consume_escape(false, false, true),
            EscAction::ClosePopover
        );
        assert!(s.drawer_open && s.fullscreen);
    }
}
