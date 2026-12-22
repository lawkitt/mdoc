//! The window's Projects: every Project record in the Vault, read when it
//! opens and kept here while the window edits them. A change marks the
//! Project for the window's one writer, which saves the record as it is
//! when its write starts; moves and deletes run through the same writer and
//! hand back the records they wrote. Here are the owner's struct on the
//! window; its state, view, actions and words, and each
//! job's own folder or file, sit beside.

mod actions;
mod delete;
pub(super) mod export_project;
pub(super) mod folder_sheet;
mod moves;
pub(super) mod new_project;
pub(super) mod project_page;
mod state;
pub(in crate::workspace) mod text;
mod view;

use crate::ui::text_field;
use gpui::{App, Entity};
pub(super) use mdoc_session::projects::ProjectChange;
use mdoc_store::document_id::VaultId;
pub(crate) use state::ProjectLink;
pub(super) use state::Projects;
pub(in crate::workspace) use text::MOVE_TO_UNFILED;

gpui::actions!(
    projects,
    [
        ConfirmProjectName,
        CancelProjectName,
        AddProjectName,
        ClearProjectName
    ]
);

pub(crate) fn bind_keys(cx: &mut App) {
    let bindings =
        crate::commands::shortcuts::bindings(crate::commands::shortcuts::Owner::Projects, cx);
    cx.bind_keys(bindings);
}

pub(in crate::workspace) struct ProjectsState {
    pub(in crate::workspace) page: Option<crate::workspace::projects::project_page::ProjectPage>,
    /// The Project page's Ask menu (Milestone 2 item 10).
    pub(in crate::workspace) ask_menu: Option<(String, gpui::Point<gpui::Pixels>)>,
    pub(in crate::workspace) renaming: Option<(String, Entity<text_field::SearchInput>)>,
    /// Saves the rename when focus leaves its field.
    rename_blur: Option<gpui::Subscription>,
    /// Each document Move to New Project moved, and the Project it made:
    /// its name is ready to edit once the document's tab has loaded again.
    naming: std::collections::HashMap<VaultId, String>,
    pub(in crate::workspace) list_open: bool,
    /// The Project page shows documents as a list, not cards (#1434).
    pub(in crate::workspace) as_list: bool,
    /// Member loader invocations, including attempts that would fail to read.
    #[cfg(test)]
    pub(in crate::workspace) member_reads: usize,
    /// The Open Project list holds focus while open, and gives it back on
    /// close.
    pub(in crate::workspace) project_list_focus: gpui::FocusHandle,
    pub(in crate::workspace) project_list_return: Option<gpui::FocusHandle>,
    /// Dropped folders' sheets, one at a time.
    pub(in crate::workspace) folder_sheets: folder_sheet::FolderSheets,
    pub(in crate::workspace) folder_sheet_focus: Option<folder_sheet::SheetFocus>,
    /// New Project's name question, while it shows.
    pub(in crate::workspace) new_project: Option<new_project::NewProjectSheet>,
    pub(in crate::workspace) new_project_group: gpui::FocusHandle,
}

impl ProjectsState {
    /// Nothing open yet: no page, menu, sheet or toast.
    pub(in crate::workspace) fn new(cx: &mut gpui::App) -> Self {
        Self {
            page: None,
            ask_menu: None,
            renaming: None,
            rename_blur: None,
            naming: Default::default(),
            list_open: false,
            as_list: false,
            #[cfg(test)]
            member_reads: 0,
            project_list_focus: cx.focus_handle(),
            project_list_return: None,
            folder_sheets: Default::default(),
            folder_sheet_focus: None,
            new_project: None,
            new_project_group: cx.focus_handle(),
        }
    }
}
