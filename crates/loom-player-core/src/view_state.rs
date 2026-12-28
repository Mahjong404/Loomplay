//! Orthogonal view state machine and unified `Esc` consumption stack.

/// Responsive breakpoint below which the docked sidebar turns into an overlay drawer
/// without mutating the user's preferred [`BaseLayout`].
pub const SIDEBAR_DOCK_BREAKPOINT_PX: f32 = 960.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BaseLayout {
    #[default]
    Standard,
    Wide,
}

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
    Wide,
    MiniOnTop,
    WindowFill,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscAction {
    CloseModal,
    ClosePopover,
    CloseDrawer,
    ExitFullscreen,
    ExitWindowFill,
    ExitMiniOnTop,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewState {
    pub base_layout: BaseLayout,
    pub window_fill: bool,
    pub fullscreen: bool,
    pub mini_ontop: bool,
    pub active_tab: SidebarTab,
    pub drawer_open: bool,
}

impl ViewState {
    pub fn effective_mode(&self) -> EffectiveMode {
        if self.fullscreen {
            EffectiveMode::Fullscreen
        } else if self.window_fill {
            EffectiveMode::WindowFill
        } else if self.mini_ontop {
            EffectiveMode::MiniOnTop
        } else {
            match self.base_layout {
                BaseLayout::Standard => EffectiveMode::Standard,
                BaseLayout::Wide => EffectiveMode::Wide,
            }
        }
    }

    /// Whether the right sidebar is rendered as a permanently docked panel.
    /// Crossing `< 960px` only switches presentation to overlay drawer and never
    /// overwrites `base_layout`.
    pub fn is_sidebar_docked(&self, window_width_px: f32) -> bool {
        self.effective_mode() == EffectiveMode::Standard
            && window_width_px >= SIDEBAR_DOCK_BREAKPOINT_PX
    }

    /// Whether floating HUD surfaces (top bar / bottom capsule / overlay drawer)
    /// should use real-time video backdrop blur.
    pub fn uses_video_glass_hud(&self) -> bool {
        matches!(
            self.effective_mode(),
            EffectiveMode::WindowFill | EffectiveMode::Fullscreen | EffectiveMode::MiniOnTop
        )
    }

    pub fn toggle_wide(&mut self) {
        self.base_layout = match self.base_layout {
            BaseLayout::Standard => BaseLayout::Wide,
            BaseLayout::Wide => BaseLayout::Standard,
        };
    }

    pub fn toggle_window_fill(&mut self) {
        if self.fullscreen {
            self.fullscreen = false;
            self.window_fill = true;
            self.mini_ontop = false;
        } else {
            self.window_fill = !self.window_fill;
            if self.window_fill {
                self.mini_ontop = false;
            }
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
            self.window_fill = false;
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
    /// Modal -> Popover -> Overlay Drawer (all modes) -> Fullscreen -> WindowFill -> MiniOnTop.
    pub fn consume_escape(&mut self, modal_open: bool, popover_open: bool) -> EscAction {
        if modal_open {
            return EscAction::CloseModal;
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
        if self.window_fill {
            self.window_fill = false;
            return EscAction::ExitWindowFill;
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
    fn orthogonal_chain_unwind_restores_previous_modes() {
        let mut s = ViewState::default();
        assert_eq!(s.effective_mode(), EffectiveMode::Standard);

        s.toggle_wide();
        assert_eq!(s.effective_mode(), EffectiveMode::Wide);

        s.toggle_window_fill();
        assert_eq!(s.effective_mode(), EffectiveMode::WindowFill);

        s.toggle_fullscreen();
        assert_eq!(s.effective_mode(), EffectiveMode::Fullscreen);

        s.activate_tab(SidebarTab::Enhance, 2560.0);
        assert!(s.drawer_open);

        assert_eq!(s.consume_escape(false, false), EscAction::CloseDrawer);
        assert_eq!(s.effective_mode(), EffectiveMode::Fullscreen);

        assert_eq!(s.consume_escape(false, false), EscAction::ExitFullscreen);
        assert_eq!(s.effective_mode(), EffectiveMode::WindowFill);

        assert_eq!(s.consume_escape(false, false), EscAction::ExitWindowFill);
        assert_eq!(s.effective_mode(), EffectiveMode::Wide);
    }

    #[test]
    fn narrow_breakpoint_preserves_base_layout() {
        let mut s = ViewState::default();
        assert!(s.is_sidebar_docked(1280.0));
        assert!(!s.is_sidebar_docked(880.0));
        // Opening drawer in narrow window and closing via Esc leaves Standard intact
        s.activate_tab(SidebarTab::Danmaku, 880.0);
        assert!(s.drawer_open);
        assert_eq!(s.consume_escape(false, false), EscAction::CloseDrawer);
        assert_eq!(s.base_layout, BaseLayout::Standard);
        assert!(s.is_sidebar_docked(1280.0));
    }

    #[test]
    fn modal_and_popover_take_escape_priority() {
        let mut s = ViewState {
            fullscreen: true,
            drawer_open: true,
            ..Default::default()
        };
        assert_eq!(s.consume_escape(true, true), EscAction::CloseModal);
        assert!(s.drawer_open && s.fullscreen);
        assert_eq!(s.consume_escape(false, true), EscAction::ClosePopover);
        assert!(s.drawer_open && s.fullscreen);
    }
}
