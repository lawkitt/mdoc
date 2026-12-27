//! Home: the library (#1435), the empty Vault's drop zone and Continue
//! strip, whose rows, like the palette's search over the Vault, are read
//! from the manifest's summaries in memory, so no document record is opened.
//! The owner's state, view, actions and words each have their file.

mod actions;
mod library;
mod state;
pub(super) mod text;
mod view;

pub(super) use state::{
    Card, Library, ProjectCard, Strip, age, date_of, day_of, library, needs_review, now, proposals,
    search, strip,
};

use gpui::actions;

actions!(mdoc_shell, [ShowHome, PasteAsNewTab]);

/// Home's own fields on the window: what is dragged over it, its scroll,
/// its cards' focus and the local note's hover.
pub(in crate::workspace) struct Home {
    /// Files dragged over the window while Home shows: how many are droppable.
    pub(in crate::workspace) drop: Option<usize>,
    pub(in crate::workspace) drop_generation: u64,
    pub(in crate::workspace) home_scroll: gpui::ScrollHandle,
    /// Focus for each card of Home's Continue strip, by its document's or
    /// reply's id, so a reordered strip keeps focus on the same card.
    pub(in crate::workspace) card_focus:
        std::cell::RefCell<std::collections::HashMap<String, gpui::FocusHandle>>,
    /// The pointer is over Home's "Documents stay on this Mac".
    pub(in crate::workspace) local_note_hover: bool,
    /// The Projects section shows all its cards, not its first two rows.
    pub(in crate::workspace) projects_expanded: bool,
    /// The library's width at its last frame, for its columns.
    pub(in crate::workspace) grid_width: std::rc::Rc<std::cell::Cell<f32>>,
    /// Renders: `drop` stays with no drag under way.
    #[cfg(feature = "headless-renders")]
    pub(in crate::workspace) hold_drop: bool,
}

impl Home {
    /// Whether `drop` outlasts the drag, as only a render needs.
    pub(in crate::workspace) fn drop_held(&self) -> bool {
        #[cfg(feature = "headless-renders")]
        return self.hold_drop;
        #[cfg(not(feature = "headless-renders"))]
        false
    }
}

impl Home {
    pub(in crate::workspace) fn new() -> Self {
        Self {
            drop: None,
            drop_generation: 0,
            home_scroll: gpui::ScrollHandle::new(),
            card_focus: Default::default(),
            local_note_hover: false,
            projects_expanded: false,
            grid_width: Default::default(),
            #[cfg(feature = "headless-renders")]
            hold_drop: false,
        }
    }
}
