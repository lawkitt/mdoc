//! The Project page: a header (colour, title, counts, Add document, ⋯) over
//! three segments, `Documents`, `Replies` and `Names`, from the window's
//! Projects and the Vault's summaries; it opens no document. The
//! page's struct is here; its state, view and actions each have their file.
mod actions;
mod names;
mod state;
mod view;

use crate::document::markdown_search::SearchInput;
use gpui::{Entity, FocusHandle, Subscription};
#[cfg(test)]
pub(in crate::workspace) use names::Refusal;
pub(crate) use state::Segment;
pub(in crate::workspace) use state::{Place, created_date};
use std::{cell::RefCell, collections::HashMap};

/// View state only: never serialized and cleared on any tab activation.
pub(in crate::workspace) struct ProjectPage {
    id: String,
    segment: Segment,
    swatches: bool,
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    place: Place,
    filter: Entity<SearchInput>,
    add: Entity<SearchInput>,
    scroll: gpui::ScrollHandle,
    color_focus: FocusHandle,
    category_focus: FocusHandle,
    controls: RefCell<HashMap<String, FocusHandle>>,
    /// The names list's Rename, while its field shows.
    renaming: Option<(crate::names::NameId, Entity<SearchInput>)>,
    /// What the last action on a names row refused, under that row.
    refusal: Option<(crate::names::NameId, names::Refusal)>,
    _filter_changes: Subscription,
}

/// Controls of the header and the segment row, kept across segments.
fn header_control(id: &str) -> bool {
    id.starts_with("project-segment-")
        || id.starts_with("project-swatch-")
        || matches!(
            id,
            "project-page-rename"
                | "project-page-add-document"
                | "project-page-menu"
                | "project-page-ask"
        )
}

impl ProjectPage {
    pub(in crate::workspace) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn segment(&self) -> Segment {
        self.segment
    }

    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn categories(&self) -> bool {
        matches!(self.place, Place::Categories)
    }

    /// The names list's Rename field and the refusal under its row.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn rename_state(
        &self,
    ) -> (Option<Entity<SearchInput>>, Option<names::Refusal>) {
        let field = self.renaming.as_ref().map(|(_, input)| input.clone());
        (
            field,
            self.refusal.as_ref().map(|(_, refusal)| refusal.clone()),
        )
    }
}
