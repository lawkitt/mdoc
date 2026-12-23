//! The sidebar: its state, its view and its actions, with the tree,
//! navigation, the switcher, the outline and the window's F6 regions beside
//! them.
pub(super) mod actions;
pub(super) mod focus_regions;
pub(super) mod navigation;
pub(super) mod navigation_ui;
mod outline_ui;
mod rail;
pub(super) mod state;
pub(super) mod switcher;
pub(super) mod switcher_ui;
mod text;
pub(super) mod tree;
pub(super) mod tree_ui;
pub(super) mod view;

pub(in crate::workspace) use outline_ui::OutlineFocus;
pub(in crate::workspace) use state::Sidebar;
pub(in crate::workspace) use view::{SidebarControls, can_drop_files};
