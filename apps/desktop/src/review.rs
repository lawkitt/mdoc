//! The pseudonymization review on a document tab. The review model is
//! `mdoc_pii`; offline detection and its setup are `mdoc_detect`.
//! The review's state on a tab, its popup and its keys; what it does is
//! in `actions`, its highlights in `highlights`, its toolbar in `view`.
mod actions;
mod card_place;
mod chooser;
mod compare;
mod decisions;
mod project_names;
#[cfg(all(
    debug_assertions,
    feature = "headless-renders",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) use compare::CompareMode;
pub(crate) use compare::CompareState;
mod discovery;
pub(crate) mod drawing;
mod edit_scan;
mod hand_copy;
mod highlights;
#[cfg(test)]
pub(crate) use edit_scan::TEST_SCAN;
pub(crate) use hand_copy::{CopyFrom, check_hand_copies};
mod mapping;
pub(crate) mod refusal;
mod reply;
mod view;
pub(crate) use reply::{ReplyBox, SavedReplyRow, reply_marks, unresolved_alias};
pub(crate) mod restore;
pub(crate) mod restored_clipboard;
mod scan;
mod source_alias;
pub(crate) mod text;
pub(crate) use restore::UNRESOLVED_ID;
use scan::ScanJob;
#[cfg(test)]
mod tests;

use crate::document::DocumentView;
use gpui::{App, Context, FocusHandle, KeyBinding, Pixels, actions, px};
use mdoc_pii::Review;
use mdoc_store::settings;
use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
};
actions!(
    mdoc,
    [
        CopyForAi,
        CloseCompare,
        Pseudonymize,
        PiiAddCandidate,
        PiiAddCandidateAs,
        PiiReviewCandidate,
        PiiNextCandidate,
        PiiPreviousCandidate,
        PiiConfirm,
        PiiApplyAll,
        PiiNextChoice,
        PiiPreviousChoice,
        PiiOpenChoice,
        PiiClosePopup,
        PanelUp,
        PanelDown,
        PanelFirst,
        PanelLast,
        PanelEnterList,
        PanelEscape,
        PanelMoveUp,
        PanelMoveDown,
        PanelToggle,
        PanelOpen,
        PanelExpand,
        PanelCollapse,
        PanelKeep,
        ApplyThis,
        KeepThis,
        KeepSame,
        KeepAll,
        PopupPreviousMention,
        PopupNextMention,
        PopupFirstMention,
        PopupLastMention,
    ]
);

/// The word popup edits the workspace selection; the chooser disambiguates
/// several hidden fields that share one visual row.
#[derive(Clone)]
pub(crate) enum Popup {
    Selection,
    Choose {
        ids: Arc<[u64]>,
        selected: usize,
    },
    /// Places of a source selection in the Markdown to pick from (#1562).
    ChoosePlace(Box<source_alias::PlaceChoice>),
}
pub(crate) const APPLIED_ID: u64 = 1 << 63;
/// Window origin of the popup layer and the scroll offset it was laid out at.
type PopupLayer = Rc<Cell<Option<(gpui::Point<Pixels>, gpui::Point<Pixels>)>>>;
/// Annotation ids of kept-mention markers carry this bit over the start offset.
const KEPT_ID: u64 = 1 << 61;
pub(crate) struct ReviewUi {
    /// Derived data (panel projection, before/after view, spelling
    /// exclusions) is keyed on `review.revision()`, which its mutators advance.
    review: Review,
    /// Candidate highlights are shown; Close review hides them.
    reviewing: bool,
    popup: Option<Popup>,
    /// The popup was opened by a manual addition, so Enter applies.
    enter_applies: bool,
    /// The next activation comes from a manual addition (alias cue choice).
    manual_activation: bool,
    /// The selection pill's category menu is open for this selection;
    /// it closes when the selection changes.
    selection_menu: Option<Range<usize>>,
    selection_menu_focus: FocusHandle,
    focus: FocusHandle,
    job: Option<ScanJob>,
    /// When the running scan started, for the toolbar stage label.
    scan_started: std::time::Instant,
    discovery_job: Option<discovery::DiscoveryJob>,
    discovery_pending: bool,
    edit_scan: edit_scan::EditScan,
    scans: Vec<settings::PiiConfig>,
    error: Option<String>,
    /// The panel shows the setup consent card instead of a review.
    setup: bool,
    /// Download & scan was chosen here: scan this document once setup succeeds.
    setup_subscription: Option<gpui::Subscription>,
    mapping: mapping::MappingUi,
    generation: u64,
    popup_previous: Option<FocusHandle>,
    popup_scroll: gpui::ScrollHandle,
    /// The popup's last measured anchor. Right after an edit the editor has
    /// not measured the new chip yet; holding this keeps the popup in place.
    popup_anchor: Cell<Option<(gpui::Bounds<Pixels>, gpui::Bounds<Pixels>)>>,
    /// The side of its name the open card took, in a view of this size: it
    /// keeps that side while it fits, so a step or a question doesn't move
    /// the card.
    popup_side: Cell<Option<(card_place::Side, gpui::Size<Pixels>)>>,
    /// The text shows For AI: aliases as they leave, read-only. Otherwise
    /// it is Text, each replaced name drawn in its real wording.
    for_ai: bool,
    /// The popup layer's window origin and the document scroll offset when it
    /// was last laid out; with the current offset this places the mention on
    /// screen in the frame being built.
    /// The mention bar's size at its last layout, for placing it.
    popup_size: Rc<Cell<gpui::Size<Pixels>>>,
    pub(crate) popup_layer: PopupLayer,
    chooser_scroll: gpui::UniformListScrollHandle,
    popup_controls: std::cell::RefCell<std::collections::HashMap<gpui::ElementId, FocusHandle>>,
    /// What you did: memory only, as long as the tab.
    decisions: mdoc_pii::decisions::DecisionLog,
    /// Where the review's names live: its owner's table in the Vault, or
    /// a table in memory with no Vault. A review that replaces this one
    /// asks it too.
    door: ReviewDoor,
    /// Its document's stored review did not open: it alone records what
    /// the document's aliases stand for, so no save replaces it
    /// (names-saved.md, `restore`).
    pub(crate) unopened: bool,
    /// The aliases each exit carried before the document's first save,
    /// read over its table in memory: its first save records them.
    unsaved_exits: Vec<mdoc_vault::exits::Unsaved>,
    /// Writes an entry's time; renders and tests fix it.
    clock: fn() -> String,
}
/// Where a review's names live (docs/specs/names-commit.md).
#[derive(Clone)]
pub(crate) enum ReviewDoor {
    /// A table in memory: a review with no Vault, or one loading.
    Memory(std::sync::Arc<mdoc_pii::local_names::LocalNames>),
    /// Its owner's table in the Vault, each action one transaction that
    /// checks the document is still the owner's (`Vault::names_of`); and
    /// the Project it opened in (`None`: Unfiled), which its writes check
    /// under the Vault's lock (#1706).
    Vault(std::sync::Arc<dyn mdoc_pii::names::Names>, Option<String>),
}
impl ReviewDoor {
    fn attach(&self, review: &mut Review) {
        match self {
            Self::Memory(names) => names.attach(review),
            Self::Vault(names, _) => review.set_names(names.clone()),
        }
    }
}
impl Drop for ReviewUi {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl ReviewUi {
    /// The text shows For AI.
    pub(crate) fn for_ai(&self) -> bool {
        self.for_ai
    }

    pub fn new(theme: Rc<Cell<crate::ui::style::Theme>>, cx: &mut Context<DocumentView>) -> Self {
        let door = ReviewDoor::Memory(mdoc_pii::local_names::LocalNames::new());
        let mut review = Review::default();
        door.attach(&mut review);
        Self {
            review,
            reviewing: false,
            popup: None,
            enter_applies: false,
            manual_activation: false,
            selection_menu: None,
            selection_menu_focus: cx.focus_handle(),
            focus: cx.focus_handle(),
            job: None,
            scan_started: std::time::Instant::now(),
            discovery_job: None,
            discovery_pending: false,
            edit_scan: Default::default(),
            scans: Vec::new(),
            error: None,
            setup: false,
            setup_subscription: None,
            mapping: mapping::MappingUi::new(theme, cx),
            generation: 0,
            popup_previous: None,
            popup_scroll: gpui::ScrollHandle::new(),
            popup_anchor: Cell::new(None),
            popup_side: Cell::new(None),
            for_ai: false,
            popup_layer: Default::default(),
            popup_size: Rc::new(Cell::new(gpui::size(px(480.), px(36.)))),
            chooser_scroll: gpui::UniformListScrollHandle::new(),
            popup_controls: Default::default(),
            decisions: Default::default(),
            clock: decisions::local_time,
            door,
            unopened: false,
            unsaved_exits: Vec::new(),
        }
    }
    /// An exit before the first save carried `aliases`: kept for it.
    pub(crate) fn keep_exit(&mut self, aliases: Vec<mdoc_vault::HandedAlias>) {
        // In no Project: a document is filed once it is saved.
        let project = None;
        let exit = mdoc_vault::exits::Unsaved { project, aliases };
        if !exit.aliases.is_empty() && !self.unsaved_exits.contains(&exit) {
            self.unsaved_exits.push(exit);
        }
    }
    /// What the exits kept for the first save handed out.
    pub(crate) fn handed_before(&self) -> impl Iterator<Item = &mdoc_vault::HandedAlias> {
        self.unsaved_exits.iter().flat_map(|exit| &exit.aliases)
    }
    /// The exits kept for the first save, taken to be recorded.
    pub(crate) fn take_unsaved_exits(&mut self) -> Vec<mdoc_vault::exits::Unsaved> {
        std::mem::take(&mut self.unsaved_exits)
    }
    /// The review names through `door` from now on.
    pub(crate) fn set_door(&mut self, door: ReviewDoor) {
        door.attach(&mut self.review);
        self.door = door;
    }
    /// Its new names take the numbers of `vault`, now open, so filing it
    /// renumbers none of them.
    pub(crate) fn number_in(&self, vault: &mdoc_vault::Vault) {
        if let ReviewDoor::Memory(names) = &self.door {
            names.draw_from(vault.counter());
        }
    }
    /// The table in memory it names in; none once it names in the Vault.
    pub(crate) fn memory_names(&self) -> Option<std::sync::Arc<mdoc_pii::local_names::LocalNames>> {
        match &self.door {
            ReviewDoor::Memory(names) => Some(names.clone()),
            ReviewDoor::Vault(..) => None,
        }
    }
    /// Its owner's table in the Vault, through which a stored review
    /// reopens; none while it names in memory.
    pub(crate) fn vault_names(&self) -> Option<std::sync::Arc<dyn mdoc_pii::names::Names>> {
        match &self.door {
            ReviewDoor::Vault(names, _) => Some(names.clone()),
            ReviewDoor::Memory(_) => None,
        }
    }
    /// The Project its document was read in (`None`: Unfiled), which a
    /// write of a Vault document checks (#1706). Naming in memory, it is
    /// a document this window made, Unfiled until it joins its table.
    pub(crate) fn vault_place(&self) -> Option<String> {
        match &self.door {
            ReviewDoor::Vault(_, place) => place.clone(),
            ReviewDoor::Memory(_) => None,
        }
    }
    /// `review` takes this one's place, asking the same door.
    pub(crate) fn replace_review(&mut self, review: Review) {
        self.review = review;
        self.door.attach(&mut self.review);
    }
    fn cancel(&mut self) {
        if let Some(job) = &self.discovery_job {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.discovery_pending = false;
        self.edit_scan.cancel();
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.generation = self.generation.wrapping_add(1);
    }
    /// The document's review: identities, decisions and their history.
    pub(crate) fn review(&self) -> &Review {
        &self.review
    }

    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn review_mut(&mut self) -> &mut Review {
        &mut self.review
    }

    /// Candidate highlights are shown; Close review hides them.
    pub(crate) fn reviewing(&self) -> bool {
        self.reviewing
    }

    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn set_reviewing(&mut self, reviewing: bool) {
        self.reviewing = reviewing;
    }

    #[cfg(test)]
    pub(crate) fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    /// Show or hide the setup card, for renders of it.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn show_setup(&mut self, setup: bool) {
        self.setup = setup;
    }

    /// Show a scan running with `done` of `windows` model windows read, or
    /// stop it, for renders of it (#309). No detector runs.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn show_scan(&mut self, count: Option<(usize, usize)>) {
        self.cancel();
        let Some((done, windows)) = count else {
            return;
        };
        let progress = std::sync::Arc::new(scan::ScanCount::default());
        progress.set(done, windows);
        self.reviewing = true;
        self.mapping.begin_review();
        self.scan_started = std::time::Instant::now();
        self.job = Some(ScanJob {
            cancel: Default::default(),
            revision: 0,
            generation: self.generation,
            config: Default::default(),
            progress,
        });
    }

    pub(crate) fn scans(&self) -> &[settings::PiiConfig] {
        &self.scans
    }

    /// Record a scan that ran, for fixtures whose finds stand for one
    /// (#1821).
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn add_scan(&mut self, scan: settings::PiiConfig) {
        self.scans.push(scan);
    }

    pub(crate) fn scanning(&self) -> bool {
        self.job.is_some()
    }
    /// Discovery or the edited paragraphs' scan is waiting or running: the
    /// review may still gain proposals.
    pub(crate) fn finding_names(&self) -> bool {
        self.discovery_job.is_some() || self.discovery_pending || self.edit_scan.pending()
    }
    /// Open a popup, remembering where focus returns when it closes.
    /// Retargeting an open popup (stepping, a click on another mention, a
    /// chooser pick) keeps the focus it returns to: the focus at that moment
    /// is the popup's own.
    fn show_popup(&mut self, popup: Popup, previous_focus: Option<FocusHandle>) {
        self.enter_applies = false;
        self.popup_anchor.set(None);
        if self.popup.is_none() {
            self.popup_side.set(None);
            self.popup_previous = previous_focus;
        }
        self.popup = Some(popup);
    }
    /// Re-show the selection popup after an edit, keeping the original return focus.
    fn keep_selection_popup(&mut self) {
        self.popup = Some(Popup::Selection);
    }
    /// Move the chooser highlight cyclically, returning the new index.
    fn step_choice(&mut self, backwards: bool) -> Option<usize> {
        let Some(Popup::Choose { ids, selected }) = &mut self.popup else {
            return None;
        };
        *selected = if backwards {
            selected.checked_sub(1).unwrap_or(ids.len() - 1)
        } else {
            (*selected + 1) % ids.len()
        };
        Some(*selected)
    }
    pub(crate) fn dismiss_popup(&mut self) {
        self.enter_applies = false;
        self.popup = None;
    }
    /// Close the popup, returning the focus it should restore.
    fn close_popup(&mut self) -> Option<FocusHandle> {
        self.enter_applies = false;
        self.popup = None;
        self.popup_previous.take()
    }
}

/// The Replacements checklist: Space ticks, Enter jumps to the
/// mention, →/← show and hide mentions, ⌫ keeps the original.
pub(crate) const LIST: &str =
    "IdentityPanel && !ReplacementSearch && !SettingsInput && !UiControl && !ReplyBox && !NotesBox";
/// The mention bar: Enter applies in the selected scope and moves on, Space
/// unticks in it, ⌫ / ⌘⌫ / ⇧⌘⌫ keep this / same wording / all.
pub(crate) const POPUP: &str = "PseudonymReview && !PseudonymReplacement && !UiControl && !UiMenu";
/// ← → step through the entity's mentions, ⌘← ⌘→ to its ends; the alias
/// field and menus keep their own arrows.
pub(crate) const STEP: &str = "PseudonymReview && !PseudonymReplacement && !PiiChooser && !UiMenu";
/// Document undo in the popup; the alias field keeps its own text undo.
pub(crate) const POPUP_UNDO: &str = "PseudonymReview && !PseudonymReplacement";

/// The review keys come from the shortcuts table; moving inside
/// the chooser and the popup's and panel's menus stays here. Registered
/// after the table's popup keys: the chooser is also `PseudonymReview`, and
/// the later binding wins its Enter.
pub(crate) fn bind_keys(cx: &mut App) {
    let bindings = crate::commands::shortcuts::bindings(crate::commands::shortcuts::Owner::Pii, cx);
    cx.bind_keys(bindings);
    cx.bind_keys([
        // This multiline field is a Share control: Tab moves between
        // controls instead of indenting the pasted reply.
        KeyBinding::new("tab", crate::ui::NextControl, Some("ReplyBox > Editor")),
        KeyBinding::new(
            "shift-tab",
            crate::ui::PreviousControl,
            Some("ReplyBox > Editor"),
        ),
        // The Notes field too: Tab and Shift+Tab move on (Esc closes the
        // Inspector, from the shortcuts table).
        KeyBinding::new("tab", crate::ui::NextControl, Some("NotesBox > Editor")),
        KeyBinding::new(
            "shift-tab",
            crate::ui::PreviousControl,
            Some("NotesBox > Editor"),
        ),
        // The field's keys: a focused menu row takes its own (#1432 review).
        KeyBinding::new("down", PiiNextChoice, Some("PiiChooser && !UiMenu")),
        KeyBinding::new("up", PiiPreviousChoice, Some("PiiChooser && !UiMenu")),
        KeyBinding::new("enter", PiiOpenChoice, Some("PiiChooser && !UiMenu")),
    ]);
}
