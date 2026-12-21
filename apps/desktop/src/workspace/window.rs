//! The window's own state: its focus, theme and title, the handles it keeps
//! for itself, and the preferences it reads.
use crate::ui::style::{self, Theme};
use mdoc_store::session_store::ThemeChoice;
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
