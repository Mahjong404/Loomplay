//! Minimal reusable pure-GPUI UI primitives shared across top bar, bottom bar,
//! sidebars, context menu, and settings modal.

use crate::icons::{IconKind, svg_icon};
use crate::tokens::{LayoutTokens, RadiusTokens};
use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, Rgba, Stateful, div,
    prelude::*, px, rgba,
};

#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    id: impl Into<ElementId>,
    kind: IconKind,
    size_px: f32,
    active: bool,
    accent: Rgba,
    fg: Rgba,
    hover_bg: Rgba,
    active_bg: Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(30.0))
        .h(px(LayoutTokens::CONTROL_H))
        .rounded(px(RadiusTokens::MD))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(active, |d| d.bg(active_bg))
        .hover(move |s| s.bg(hover_bg))
        .child(svg_icon(kind, size_px, if active { accent } else { fg }))
}

pub fn text_pill(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    accent: Rgba,
    fg: Rgba,
    selected_bg: Rgba,
    hover_bg: Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(LayoutTokens::CONTROL_SM_H))
        .px(px(8.0))
        .rounded(px(RadiusTokens::SM))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_xs()
        .text_color(if active { accent } else { fg })
        .when(active, |d| d.bg(selected_bg))
        .hover(move |s| s.bg(hover_bg))
        .child(label.into())
}

pub fn badge(label: impl Into<gpui::SharedString>, bg: Rgba, fg: Rgba) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.5))
        .rounded(px(4.0))
        .bg(bg)
        .text_xs()
        .text_color(fg)
        .child(label.into())
}

pub fn status_dot(color: Rgba) -> Div {
    div()
        .w(px(7.0))
        .h(px(7.0))
        .rounded(px(3.5))
        .flex_shrink_0()
        .bg(color)
}

pub fn section_card(bg: Rgba, border: Rgba) -> Div {
    div()
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .flex_col()
        .gap(px(7.0))
}

pub fn section_header(title: &'static str, fg: Rgba) -> Div {
    div().text_xs().text_color(fg).child(title)
}

#[allow(clippy::too_many_arguments)]
pub fn toggle_row<V: 'static>(
    id: impl Into<ElementId>,
    label: &'static str,
    checked: bool,
    text_color: Rgba,
    accent: Rgba,
    track_off: Rgba,
    hover_bg: Rgba,
    on_toggle: impl Fn(&mut V, &mut gpui::Window, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let knob_left = if checked { 14.0 } else { 2.0 };
    div()
        .id(id)
        .h(px(28.0))
        .px(px(6.0))
        .rounded(px(RadiusTokens::SM))
        .flex()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |v, _, window, cx| on_toggle(v, window, cx)))
        .child(div().text_xs().text_color(text_color).child(label))
        .child(
            div()
                .w(px(30.0))
                .h(px(16.0))
                .rounded(px(8.0))
                .relative()
                .bg(if checked { accent } else { track_off })
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(knob_left))
                        .w(px(12.0))
                        .h(px(12.0))
                        .rounded(px(6.0))
                        .bg(rgba(0xF5F7_FAFF)),
                ),
        )
}

/// Interactive slider whose viewport left-edge `origin_x_px` is explicitly supplied,
/// giving pixel-accurate click & drag tracking inside GPUI without any extra state.
#[allow(clippy::too_many_arguments)]
pub fn anchored_slider<V: 'static>(
    id: impl Into<ElementId>,
    value: f32,
    min: f32,
    max: f32,
    origin_x_px: f32,
    track_w: f32,
    track_bg: Rgba,
    fill_color: Rgba,
    on_change: impl Fn(&mut V, f32, &mut Context<V>) + Clone + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let span = (max - min).max(0.0001);
    let ratio = ((value - min) / span).clamp(0.0, 1.0);
    let w = track_w.max(60.0);
    let fill_w = (w * ratio).clamp(0.0, w);
    let thumb_sz = 12.0f32;
    let thumb_left = (fill_w - thumb_sz * 0.5).clamp(0.0, (w - thumb_sz).max(0.0));
    let on_down = on_change.clone();
    let on_move = on_change;

    div()
        .id(id)
        .w(px(w))
        .h(px(20.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                let r = ((f32::from(ev.position.x) - origin_x_px) / w).clamp(0.0, 1.0);
                on_down(v, min + r * span, cx);
            }),
        )
        .on_mouse_move(cx.listener(move |v, ev: &MouseMoveEvent, _, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                let r = ((f32::from(ev.position.x) - origin_x_px) / w).clamp(0.0, 1.0);
                on_move(v, min + r * span, cx);
            }
        }))
        .child(
            div()
                .w(px(w))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(track_bg)
                .relative()
                .child(div().h_full().w(px(fill_w)).rounded(px(2.0)).bg(fill_color))
                .child(
                    div()
                        .absolute()
                        .top(px(-4.0))
                        .left(px(thumb_left))
                        .w(px(thumb_sz))
                        .h(px(thumb_sz))
                        .rounded(px(6.0))
                        .bg(rgba(0xF5F7_FAFF)),
                ),
        )
}
