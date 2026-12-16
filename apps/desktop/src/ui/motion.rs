//! The one level of motion (#1357 decision 16): switching is instant;
//! menus, toasts and toggles fade in; only a drag moves. Reduce Motion
//! turns the fade off.
use gpui::{Animation, AnimationExt, AnyElement, App, IntoElement, ParentElement, Styled, div};

use super::tokens::{FADE, MOTION_FPS};

/// `element` fading in over FADE as it appears, at most MOTION_FPS
/// frames a second; at once under Reduce Motion.
pub fn fade_in(id: impl Into<gpui::ElementId>, element: impl IntoElement, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    div()
        .child(element)
        .with_animation(
            id,
            Animation::new(FADE).with_max_fps(MOTION_FPS),
            |v, delta| v.opacity(delta),
        )
        .into_any_element()
}
