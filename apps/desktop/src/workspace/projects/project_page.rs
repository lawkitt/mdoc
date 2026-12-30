//! The Project page: a header (colour, title, counts, Add document, ⋯) over
//! three segments, `Documents`, `Replies` and `Names`, from the window's
//! Projects and the Vault's summaries; it opens no document. The
//! page's struct is here; its state, view and actions each have their file.
mod actions;
mod leaving;
mod names;
pub(in crate::workspace) mod same_as_menu;
mod scan_settings;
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
    filter: Entity<SearchInput>,
    add: Entity<SearchInput>,
    scroll: gpui::ScrollHandle,
    /// The title: where the page's focus starts.
    title_focus: FocusHandle,
    controls: RefCell<HashMap<String, FocusHandle>>,
    /// The documents grid's width at its last frame, for its columns.
    grid_width: std::rc::Rc<std::cell::Cell<f32>>,
    /// The names list's Rename, while its field shows.
    renaming: Option<(Number, Entity<SearchInput>)>,
    /// The alias that field was opened with.
    renaming_from: String,
    /// What the last action on a name refused, in its details.
    refusal: Option<(Number, names::Refusal)>,
    names: names::NamesTab,
    /// Its sheet, while it is open.
    scan_settings: Option<scan_settings::ScanSettings>,
    /// What a page that was left gets back once it is drawn again.
    back_to: Option<BackTo>,
    _filter_changes: Subscription,
}

/// Where the keyboard and the scroll were.
struct BackTo {
    focus: Option<Focused>,
    /// None once the reader scrolls before all of it is back.
    offset: Option<gpui::Point<gpui::Pixels>>,
    /// What has the keyboard until then.
    meanwhile: FocusHandle,
}

enum Focused {
    /// One of the page's [`ProjectPage::controls`].
    Control(String),
    Fixed(FocusHandle),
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
                | "project-page-scan-settings"
                | "project-page-stop-sharing"
        )
}

/// Controls outside of what scrolls on the Names tab: the list's, and the
/// answers under a question.
fn names_list_control(id: &str) -> bool {
    id.starts_with("project-names-")
        || matches!(
            id,
            "project-page-add" | "project-not-the-same" | "project-name-later"
        )
}

impl ProjectPage {
    /// What scrolls control `id` into view: the sheet for its own. The header
    /// stays, and on the Names tab the list scrolls by itself: for those a
    /// handle that nothing tracks.
    fn scroll_of(&self, id: &str) -> gpui::ScrollHandle {
        if let Some(sheet) = (self.scan_settings.as_ref()).filter(|_| id.starts_with("scan-")) {
            return sheet.scroll.clone();
        }
        let list = self.segment == Segment::Names && names_list_control(id);
        match header_control(id) || list {
            true => gpui::ScrollHandle::new(),
            false => self.scroll.clone(),
        }
    }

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
    pub(in crate::workspace) fn filter(&self) -> &Entity<SearchInput> {
        &self.filter
    }

    /// The field of Add name.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn add_field(&self) -> &Entity<SearchInput> {
        &self.add
    }

    /// A name's Rename field and the refusal under it.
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
