//! The system tray (Windows): while "AI connector (preview)" is on, a
//! notification-area icon stands in for the macOS menu bar item
//! ([`crate::shelf::menu_bar`], whose rules it follows). A click
//! on it, or Enter or Space, toggles the companion; its menu has Open
//! mdoc, Settings and Quit; and with "Keep mdoc in the system tray" on,
//! closing the window hides it there. With the preview off Windows has
//! no tray, so nothing new is reachable.
//!
//! This module holds what is platform-free: the setting's words, whether
//! the icon shows, where a popup sits by the icon, and the guard against
//! a repeated select. `native.rs` makes the Win32 calls.

#[cfg(all(windows, not(test)))]
mod native;
#[cfg(all(windows, debug_assertions, not(test)))]
pub(crate) use native::icon_status;
#[cfg(all(windows, not(test)))]
pub(crate) use native::{anchor, hide_window, remove, show, show_window};

use gpui::{App, Bounds, Global, Pixels, point, px, size};
use std::time::{Duration, Instant};

pub(crate) use crate::shelf::text::{NOTE_TITLE, SETTING};

/// Closing the window hides it while the item shows. On Windows this is
/// the maintainer's choice for item 17 (#1164); `!cfg!(windows)` keeps the
/// icon there while closing quits.
pub(crate) const CLOSE_TO_TRAY: bool = true;

/// Space between a popup and the taskbar or the screen's edge.
const MARGIN: f32 = 6.;

/// The switch and the preview as last told, so either changing decides
/// whether the item shows.
#[derive(Default)]
struct Inputs {
    setting: bool,
    preview: bool,
}

impl Global for Inputs {}

/// Whether the item shows for the switch `setting` and the preview: on
/// macOS the switch alone decides; on Windows the preview must be on too;
/// elsewhere there is none.
fn shows(setting: bool, preview: bool) -> bool {
    if cfg!(target_os = "macos") {
        setting
    } else {
        cfg!(windows) && setting && preview
    }
}

/// The switch is `setting` now: whether the item shows.
pub(crate) fn item_enabled(setting: bool, cx: &mut App) -> bool {
    let inputs = cx.default_global::<Inputs>();
    inputs.setting = setting;
    shows(setting, inputs.preview)
}

/// The preview is `on` now. On Windows the item comes and goes with it.
pub(crate) fn preview_changed(on: bool, cx: &mut App) {
    let inputs = cx.default_global::<Inputs>();
    inputs.preview = on;
    if cfg!(windows) {
        let setting = inputs.setting;
        crate::shelf::menu_bar::set_enabled(setting, cx);
    }
}

/// Whether the item can bring a hidden window back: on Windows, whether
/// the icon is in the notification area (Explorer may not be up yet).
pub(crate) fn icon_usable() -> bool {
    #[cfg(all(windows, not(test)))]
    let usable = native::usable();
    #[cfg(not(all(windows, not(test))))]
    let usable = true;
    usable
}

/// Whether Settings › General shows the switch: always on macOS; on
/// Windows only while the preview is on, as only then does it act.
pub(crate) fn setting_shown(preview: bool) -> bool {
    cfg!(target_os = "macos") || (cfg!(windows) && preview)
}

/// The most a popup by the icon may grow inside `work`, the display's
/// area without the taskbar; a taller one scrolls.
pub(crate) fn popup_max_height(work: Bounds<Pixels>) -> f32 {
    (work.size.height.as_f32() - 2. * MARGIN).max(120.)
}

/// A popup's bounds by the icon at `anchor`, inside `work`, on the
/// taskbar's side of the screen: above a bottom taskbar, below a top one,
/// beside a side one, and near the icon along it. With the taskbar hidden
/// the icon is inside `work`: the popup opens towards the screen's middle.
pub(crate) fn popup_bounds(
    anchor: Bounds<Pixels>,
    work: Bounds<Pixels>,
    width: f32,
    height: f32,
) -> Bounds<Pixels> {
    let height = height.min(popup_max_height(work));
    let (left, top) = (work.origin.x.as_f32(), work.origin.y.as_f32());
    let (right, bottom) = (
        left + work.size.width.as_f32(),
        top + work.size.height.as_f32(),
    );
    let anchor_top = anchor.origin.y.as_f32();
    let anchor_bottom = anchor_top + anchor.size.height.as_f32();
    let center = anchor.center();
    let (center_x, center_y) = (center.x.as_f32(), center.y.as_f32());
    let max_x = (right - width - MARGIN).max(left + MARGIN);
    let max_y = (bottom - height - MARGIN).max(top + MARGIN);
    let side = center_x < left || center_x > right;
    let x = if center_x < left {
        left + MARGIN
    } else if center_x > right {
        max_x
    } else {
        (center_x - width / 2.).clamp(left + MARGIN, max_x)
    };
    let y = if side {
        // Its bottom level with the icon's.
        anchor_bottom - height
    } else if center_y > top + work.size.height.as_f32() / 2. {
        anchor_top.min(bottom) - height - MARGIN
    } else {
        anchor_bottom.max(top) + MARGIN
    };
    Bounds {
        origin: point(px(x), px(y.clamp(top + MARGIN, max_y))),
        size: size(px(width), px(height)),
    }
}

/// A popup's new top and bottom when it grows by `delta`: the edge next
/// to the taskbar stays put, so a popup in the lower half of `work` grows
/// upwards. Device pixels.
// Only `native.rs` and the Windows companion call these, and neither is
// built for tests.
#[cfg_attr(any(not(windows), test), allow(dead_code))]
pub(crate) fn resized(
    top: i32,
    bottom: i32,
    work_top: i32,
    work_bottom: i32,
    delta: i32,
) -> (i32, i32) {
    if top + bottom > work_top + work_bottom {
        (top - delta, bottom)
    } else {
        (top, bottom + delta)
    }
}

/// The shell may report one select twice (Enter, or a double click):
/// one within `within` of the last is the same.
#[derive(Debug, Default)]
#[cfg_attr(any(not(windows), test), allow(dead_code))]
pub(crate) struct SelectGuard {
    last: Option<Instant>,
}

#[cfg_attr(any(not(windows), test), allow(dead_code))]
impl SelectGuard {
    pub(crate) fn accept(&mut self, now: Instant, within: Duration) -> bool {
        let repeat = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < within);
        if !repeat {
            self.last = Some(now);
        }
        !repeat
    }
}
