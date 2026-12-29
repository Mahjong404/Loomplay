//! Rounded monochrome inline SVG icons rendered via `gpui::svg().data(...)`
//! (zero extra UI crate dependencies, crisp across 100%–200% DPI).

use gpui::{AnyElement, Rgba, prelude::*, px, svg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Pause,
    NextEp,
    Volume,
    Muted,
    Danmaku,
    Enhance,
    Subtitle,
    Audio,
    Pin,
    Sidebar,
    Fullscreen,
    ExitFullscreen,
    Settings,
    ThemeDark,
    ThemeLight,
    Folder,
    Minimize,
    Maximize,
    Restore,
    Close,
    ChevronRight,
    ChevronDown,
    Check,
    Search,
    Sort,
    Speed,
    Info,
    Camera,
    Sparkle,
    Sliders,
}

impl IconKind {
    pub const fn svg_markup(self) -> &'static [u8] {
        match self {
            Self::Play => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M7.4 5.4v13.2a1 1 0 0 0 1.54.84l10.2-6.6a1 1 0 0 0 0-1.68l-10.2-6.6A1 1 0 0 0 7.4 5.4Z"/></svg>"##,
            Self::Pause => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="4.5" width="4.4" height="15" rx="1.8"/><rect x="13.6" y="4.5" width="4.4" height="15" rx="1.8"/></svg>"##,
            Self::NextEp => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M5.2 5.7v12.6a1 1 0 0 0 1.56.83l9.2-6.3a1 1 0 0 0 0-1.66l-9.2-6.3a1 1 0 0 0-1.56.83Z"/><rect x="16.8" y="5" width="2.5" height="14" rx="1.25"/></svg>"##,
            Self::Volume => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5.2 6.8 9H4a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2.8l4.2 3.8a.6.6 0 0 0 1-.45V5.65a.6.6 0 0 0-1-.45Z"/><path d="M15.6 8.8a4.5 4.5 0 0 1 0 6.4"/><path d="M18.6 6.2a8.2 8.2 0 0 1 0 11.6"/></svg>"##,
            Self::Muted => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5.2 6.8 9H4a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2.8l4.2 3.8a.6.6 0 0 0 1-.45V5.65a.6.6 0 0 0-1-.45Z"/><path d="m16 9.2 4.8 5.6"/><path d="m20.8 9.2-4.8 5.6"/></svg>"##,
            Self::Danmaku => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="3.4"/><path d="M7 9.5h5.8"/><path d="M10.8 14h6.2"/><path d="M15.4 9.5h1.6"/><path d="M7 14h1.3"/></svg>"##,
            Self::Enhance | Self::Sparkle => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M11.6 3.8 13.5 9 18.8 11l-5.3 2-1.9 5.2L9.7 13 4.4 11l5.3-2 1.9-5.2Z"/><path d="M18.6 4.6v3.2"/><path d="M17 6.2h3.2"/></svg>"##,
            Self::Subtitle => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="3.4"/><path d="M7.2 11h9.6"/><path d="M7.2 14.8h5.8"/></svg>"##,
            Self::Audio => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 17.5V6.6l9.5-1.9v10.8"/><circle cx="7" cy="17.5" r="2.5"/><circle cx="16.5" cy="15.5" r="2.5"/></svg>"##,
            Self::Pin => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M8.8 4h6.4l-1.1 6 3 3H6.9l3-3L8.8 4Z"/><path d="M12 13v7"/></svg>"##,
            Self::Sidebar => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4.5" width="18" height="15" rx="3.4"/><path d="M14.5 4.5v15"/></svg>"##,
            Self::Fullscreen => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 9.2V6a2 2 0 0 1 2-2h3.2"/><path d="M14.6 4h3.2a2 2 0 0 1 2 2v3.2"/><path d="M19.8 14.8V18a2 2 0 0 1-2 2h-3.2"/><path d="M9.4 20H6.2a2 2 0 0 1-2-2v-3.2"/></svg>"##,
            Self::ExitFullscreen => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9.2 4.2V7.2a2 2 0 0 1-2 2H4.2"/><path d="M14.8 4.2V7.2a2 2 0 0 0 2 2h3"/><path d="M19.8 14.8h-3a2 2 0 0 0-2 2v3"/><path d="M4.2 14.8h3a2 2 0 0 1 2 2v3"/></svg>"##,
            Self::Settings => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3.1"/><path d="M19.3 15a1.65 1.65 0 0 0 .33 1.82l.06.06a1 1 0 0 1 0 1.42l-1.1 1.1a1 1 0 0 1-1.42 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V20.6a1 1 0 0 1-1 1h-1.6a1 1 0 0 1-1-1v-.08a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a1 1 0 0 1-1.42 0l-1.1-1.1a1 1 0 0 1 0-1.42l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3.4a1 1 0 0 1-1-1v-1.6a1 1 0 0 1 1-1h.08a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a1 1 0 0 1 0-1.42l1.1-1.1a1 1 0 0 1 1.42 0l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3.4a1 1 0 0 1 1-1h1.6a1 1 0 0 1 1 1v.08a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a1 1 0 0 1 1.42 0l1.1 1.1a1 1 0 0 1 0 1.42l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1h.08a1 1 0 0 1 1 1v1.6a1 1 0 0 1-1 1h-.08a1.65 1.65 0 0 0-1.51 1Z"/></svg>"##,
            Self::ThemeDark => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M20.2 14.2A8.5 8.5 0 0 1 9.8 3.8a8.5 8.5 0 1 0 10.4 10.4Z"/></svg>"##,
            Self::ThemeLight => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 3v2"/><path d="M12 19v2"/><path d="M4.9 4.9l1.4 1.4"/><path d="M17.7 17.7l1.4 1.4"/><path d="M3 12h2"/><path d="M19 12h2"/><path d="M4.9 19.1l1.4-1.4"/><path d="M17.7 6.3l1.4-1.4"/></svg>"##,
            Self::Folder => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 7.5a2.3 2.3 0 0 1 2.3-2.3h3.8l2 2h6.6a2.3 2.3 0 0 1 2.3 2.3v7.2a2.3 2.3 0 0 1-2.3 2.3H5.8a2.3 2.3 0 0 1-2.3-2.3V7.5Z"/></svg>"##,
            Self::Minimize => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round"><path d="M6.5 12h11"/></svg>"##,
            Self::Maximize => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="2.6"/></svg>"##,
            Self::Restore => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="5.5" y="8.5" width="10" height="10" rx="2.2"/><path d="M8.5 8.5V7a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H15.5"/></svg>"##,
            Self::Close => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="m7.2 7.2 9.6 9.6"/><path d="m16.8 7.2-9.6 9.6"/></svg>"##,
            Self::ChevronRight => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9.5 6.5 5.5 5.5-5.5 5.5"/></svg>"##,
            Self::ChevronDown => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6.5 9.5 5.5 5.5 5.5-5.5"/></svg>"##,
            Self::Check => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="m5.5 12.4 4.2 4.3 8.8-9.2"/></svg>"##,
            Self::Search => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="6.2"/><path d="m15.7 15.7 4 4"/></svg>"##,
            Self::Sort => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M7 5v14"/><path d="m4.5 16.5 2.5 2.5 2.5-2.5"/><path d="M17 19V5"/><path d="m14.5 7.5 2.5-2.5 2.5 2.5"/></svg>"##,
            Self::Speed => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M12 13l4-4"/><path d="M4.8 18a8.5 8.5 0 1 1 14.4 0"/></svg>"##,
            Self::Info => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11.2v5"/><path d="M12 8h.01"/></svg>"##,
            Self::Camera => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="6.5" width="18" height="13" rx="3"/><path d="M8.5 6.5l1.2-2h4.6l1.2 2"/><circle cx="12" cy="13" r="3.2"/></svg>"##,
            Self::Sliders => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round"><path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 17h3"/><path d="M11 17h9"/><circle cx="9" cy="17" r="2"/></svg>"##,
        }
    }
}

pub fn svg_icon(kind: IconKind, size_px: f32, color: Rgba) -> AnyElement {
    svg()
        .data(kind.svg_markup())
        .size(px(size_px))
        .text_color(color)
        .into_any_element()
}
