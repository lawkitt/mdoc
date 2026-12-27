//! The window's own state: its focus, theme and title, the handles it keeps
//! for itself, and the preferences it reads.
use crate::ui::style::{self, Theme};
use gpui::{App, Bounds, DisplayId, Window, WindowBounds, point, px, size};
use mdoc_store::session_store::{ThemeChoice, WindowPlace};
use mdoc_store::settings;
use std::{cell::Cell, rc::Rc};

pub(in crate::workspace) struct WindowState {
    pub(in crate::workspace) focus: gpui::FocusHandle,
    pub(in crate::workspace) theme: Rc<Cell<Theme>>,
    /// The sidebar's theme pick; `theme` holds what it resolves to.
    pub(in crate::workspace) theme_choice: ThemeChoice,
    /// The theme button's tooltip reads the choice live.
    pub(in crate::workspace) theme_tip: Rc<Cell<ThemeChoice>>,
    /// Shared with document headers: title-bar inset and drag state.
    pub(in crate::workspace) title: style::TitleBar,
    /// The title last given to the window: "mdoc" on Home, else the active
    /// document's.
    pub(in crate::workspace) window_title: String,
    /// Where the window is, for the next start.
    pub(in crate::workspace) place: Option<WindowPlace>,
    /// The window, for writes that end after the call that queued them.
    pub(in crate::workspace) window_handle: gpui::AnyWindowHandle,
    /// The sidebar's Settings row; Settings returns focus here.
    pub(in crate::workspace) settings_focus: gpui::FocusHandle,
    /// The notices popover takes Esc.
    pub(in crate::workspace) notices_focus: gpui::FocusHandle,
    pub(in crate::workspace) preferences: settings::Shared,
    pub(in crate::workspace) ready: bool,
    pub(in crate::workspace) menu_language: crate::i18n::Language,
    /// The live views the Window menu lists, as last handed to it (#1160).
    pub(in crate::workspace) live_view_menu: Vec<crate::commands::menus::LiveViewItem>,
}

pub(in crate::workspace) fn place(window: &Window, cx: &App) -> WindowPlace {
    let at = window.window_bounds();
    let bounds = at.get_bounds();
    let display = window.display(cx).and_then(|display| display.uuid().ok());
    WindowPlace {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
        maximized: matches!(at, WindowBounds::Maximized(_)),
        display: display.map(|id| id.to_string()),
    }
}

/// How the window opens: where it was, all of it on that display, or in the
/// middle where the display is gone.
pub(crate) fn opening(place: Option<WindowPlace>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let middle = |width, height| Bounds::centered(None, size(px(width), px(height)), cx);
    let Some(place) = place else {
        return (WindowBounds::Windowed(middle(1100., 760.)), None);
    };
    let was = Bounds::new(
        point(px(place.x), px(place.y)),
        size(px(place.width), px(place.height)),
    );
    let mut displays = cx.displays().into_iter();
    let display = displays.find(|display| {
        let id = display.uuid().ok().map(|id| id.to_string());
        id.is_some() && id == place.display && display.bounds().contains(&was.center())
    });
    let bounds = match &display {
        Some(display) => {
            let room = display.visible_bounds();
            let size = was.size.min(&room.size);
            let most = room.bottom_right() - point(size.width, size.height);
            Bounds::new(was.origin.min(&most).max(&room.origin), size)
        }
        None => middle(place.width, place.height),
    };
    let open = match place.maximized {
        true => WindowBounds::Maximized(bounds),
        false => WindowBounds::Windowed(bounds),
    };
    (open, display.map(|display| display.id()))
}
