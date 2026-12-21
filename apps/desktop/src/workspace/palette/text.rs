//! The palette's and the shortcuts sheet's own words: each string a user
//! reads in them is a constant or a function here, with the palette's
//! document count worded only here, except the commands' names, which come
//! from the command table, and the Reply page's actions, in its own words.

/// The search field's placeholder.
pub(crate) const SEARCH_OR_RUN: &str = "Search or run an action…";
/// The list with no row for the query.
pub(crate) const NOTHING_MATCHES: &str = "Nothing matches.";

/// The sections, in the palette's order.
pub(crate) const PAGE: &str = "Page";
pub(crate) const ACTIONS: &str = "Actions";
pub(crate) const FORMAT: &str = "Format";
/// A Format row's detail where the text already has it.
pub(crate) const FORMAT_ON: &str = "On";
pub(crate) const GO_TO: &str = "Go to";
pub(crate) const GO_TO_HEADING: &str = "Go to heading";
pub(crate) const DOCUMENTS: &str = "Documents";
pub(crate) const PROJECTS: &str = "Projects";

/// The Actions rows the command table doesn't name.
pub(crate) const PASTE_TEXT: &str = "Paste text as new document";
pub(crate) const WHAT_YOU_DID: &str = "What you did";
pub(crate) const EXPAND_IDENTITIES: &str = "Expand all names";
pub(crate) const COLLAPSE_IDENTITIES: &str = "Collapse all names";
pub(crate) const CANCEL_CONVERSION: &str = "Cancel conversion";

/// A Settings category's row, under Go to.
pub(crate) fn settings_category(category: impl std::fmt::Display) -> String {
    format!(
        "{} › {category}",
        crate::i18n::t(crate::commands::table::SETTINGS.label)
    )
}
/// A heading row's detail: its level.
pub(crate) fn heading_level(level: impl std::fmt::Display) -> String {
    format!("H{level}")
}

/// A document row's place for a document in no Project.
pub(crate) const UNFILED: &str = "Unfiled";
/// A document row's detail: its place and its kind.
pub(crate) fn document_detail(place: &str, kind: impl std::fmt::Display) -> String {
    format!("{place} · {kind}")
}
/// A Project row's detail: how many documents it holds.
pub(crate) fn documents(n: usize) -> String {
    crate::workspace::home::text::document_count(n)
}

/// The Page rows of the Reply page, in the Reply page's words.
pub(crate) const COPY_REPLY: &str = crate::workspace::replies::text::COPY_REPLY;
pub(crate) const PROMOTE_TO_DOCUMENT: &str = crate::workspace::replies::text::PROMOTE_TO_DOCUMENT;
pub(crate) const DELETE_REPLY: &str = crate::workspace::replies::text::DELETE_REPLY;

/// The shortcuts sheet's title, also its name for a screen reader.
pub(crate) const KEYBOARD_SHORTCUTS_TITLE: &str = "Keyboard Shortcuts";
/// The sheet's filter field's placeholder.
pub(crate) const FILTER_SHORTCUTS: &str = "Filter shortcuts";
/// The sheet's list, as a screen reader names it.
pub(crate) const SHORTCUTS: &str = "Shortcuts";
/// The sheet with no row for the filter.
pub(crate) const NO_SHORTCUT_MATCHES: &str = "No shortcut matches.";
/// A sheet row, as a screen reader reads it: its label, then its keys.
pub(crate) fn shortcut_row(label: &str, keys: &[String]) -> String {
    format!("{label}, {}", keys.join(", "))
}
