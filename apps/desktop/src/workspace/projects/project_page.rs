//! The Project page: a header (colour, title, counts, Add document, ⋯) over
//! three segments, `Documents`, `Replies` and `Names`, from the window's
//! Projects and the Vault's summaries; it opens no document. The
//! page's struct is here; its state, view and actions each have their file.
mod actions;
pub(in crate::workspace) mod merge_menu;
mod names;
mod state;
mod view;

use crate::ui::text_field::SearchInput;
use gpui::{Entity, FocusHandle, Subscription};
use mdoc_pii::rules::Number;
pub(crate) use state::Segment;
pub(in crate::workspace) use state::{Place, kind_label};
pub(in crate::workspace) const SCAN_LABEL: &str = super::text::SCAN;
use std::{cell::RefCell, collections::HashMap};

/// View state only: never serialized and cleared on any tab activation.
pub(in crate::workspace) struct ProjectPage {
    id: String,
    segment: Segment,
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    place: Place,
    filter: Entity<SearchInput>,
    add: Entity<SearchInput>,
    scroll: gpui::ScrollHandle,
    /// The title: where the page's focus starts.
    title_focus: FocusHandle,
    category_focus: FocusHandle,
    controls: RefCell<HashMap<String, FocusHandle>>,
    /// The documents grid's width at its last frame, for its columns.
    grid_width: std::rc::Rc<std::cell::Cell<f32>>,
    /// The names list's Rename, while its field shows.
    renaming: Option<(Number, Entity<SearchInput>)>,
    /// The alias that field was opened with.
    renaming_from: String,
    /// What the last action on a names row refused, under that row.
    refusal: Option<(Number, names::Refusal)>,
    _filter_changes: Subscription,
}

/// Controls of the header and the segment row, kept across segments.
fn header_control(id: &str) -> bool {
    id.starts_with("project-segment-")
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
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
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
