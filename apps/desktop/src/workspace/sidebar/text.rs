//! The sidebar's words: the panel controls, the tree's rows and
//! menus, the delete question, navigation's stops and the switcher, with their
//! counts worded here.
use std::fmt::Display;

pub(crate) const COLLAPSE_SIDEBAR: &str = "Collapse sidebar";
pub(crate) const EXPAND_SIDEBAR: &str = "Expand sidebar";
pub(crate) const FILES_CANNOT_OPEN: &str = "These files can't be opened";
pub(crate) const PROJECTS_AND_DOCUMENTS: &str = "Projects and documents";
pub(crate) const SEARCH_OR_RUN: &str = "Search or run an action";
pub(crate) const NEW_DOCUMENT: &str = crate::commands::table::NEW.label;
pub(crate) const SEARCH: &str = "Search…";
pub(crate) const LIBRARY: &str = "Library";
pub(crate) const OUTLINE: &str = "Outline";
pub(crate) const LIBRARY_OR_OUTLINE: &str = "Library or outline";
pub(crate) const NO_HEADINGS: &str = "This document has no headings.";
pub(crate) const RECENT_DOCUMENTS: &str = "Recent documents";
pub(crate) const MOVED_BEFORE_DELETED: &str = "A document moved into a Project before it was deleted, so nothing was \
     deleted. Choose again.";
pub(crate) const DOCUMENTS_ONCE_VAULT_OPENS: &str = "Documents show here once the Vault opens.";
pub(crate) const NO_PROJECTS_YET: &str = "No Projects yet";
pub(crate) const SHOW_FEWER: &str = "Show fewer";
/// A Project row's chevron, as a screen reader names it.
pub(crate) const COLLAPSE_PROJECT: &str = "Collapse Project";
pub(crate) const EXPAND_PROJECT: &str = "Expand Project";
/// The delete question's button.
pub(crate) const DELETE: &str = "Delete";
/// Navigation's directions, and Home as a stop.
pub(crate) const BACK: &str = "Back";
pub(crate) const FORWARD: &str = "Forward";
pub(crate) const HOME: &str = "Home";
/// The foot's Settings row.
pub(crate) const SETTINGS: &str = crate::commands::table::SETTINGS.label;
/// The tree's sections, and the button that adds a Project.
pub(crate) const PROJECTS: &str = "Projects";
pub(crate) const UNFILED: &str = "Unfiled";
pub(crate) const NEW_PROJECT: &str = "New Project";

/// A Back or Forward control's label, with the stop it goes to.
pub(crate) fn stop_toward(direction: impl Display, destination: impl Display) -> String {
    crate::i18n::phrase(
        "{direction} to {destination}",
        &[("direction", &direction), ("destination", &destination)],
    )
}

/// A document row's tooltip: its title, then a line for each state it is in.
pub(crate) fn document_tooltip(
    title: &str,
    recognized: bool,
    pseudonymized: bool,
    busy: bool,
    error: bool,
) -> String {
    let mut tip = title.to_owned();
    for (show, label) in [
        (recognized, "Recognized with OCR"),
        (pseudonymized, "Pseudonymized"),
        (busy, "Processing…"),
        (error, "Needs attention"),
    ] {
        if show {
            tip.push('\n');
            tip.push_str(crate::i18n::t(label));
        }
    }
    tip
}

/// A Project as a Back or Forward stop.
pub(crate) fn project_stop(name: impl Display) -> String {
    crate::i18n::phrase("Project “{name}”", &[("name", &name)])
}

/// The delete question for one document, by its title.
pub(crate) fn delete_one(title: impl Display) -> String {
    crate::i18n::phrase("Delete “{title}”?", &[("title", &title)])
}

/// The delete question for several documents.
pub(crate) fn delete_many(count: impl Display) -> String {
    crate::i18n::phrase("Delete {count} documents?", &[("count", &count)])
}

/// What the delete question says goes and what stays, for `count` Unfiled
/// documents: the names and replies a Project they were in holds are its own.
pub(crate) fn delete_detail(count: usize) -> &'static str {
    crate::i18n::t(if count == 1 {
        "Its text, original, names and AI replies are deleted. Any Project it was in keeps \
         the names and AI replies saved there. This cannot be undone."
    } else {
        "Their text, originals, names and AI replies are deleted. Any Project they were in \
         keeps the names and AI replies saved there. This cannot be undone."
    })
}

pub(crate) fn could_not_delete(error: impl Display) -> String {
    crate::i18n::phrase(
        "Could not delete every document: {error}",
        &[("error", &error)],
    )
}

/// A Project row, as a screen reader names it.
pub(crate) fn project_row(name: impl Display, documents: impl Display) -> String {
    crate::i18n::phrase(
        "Project {name}, {documents} documents",
        &[("name", &name), ("documents", &documents)],
    )
}

/// A Project row's tooltip.
pub(crate) fn project_row_tooltip(name: impl Display) -> String {
    crate::i18n::phrase(
        "Project “{name}” · its names are kept in the Vault",
        &[("name", &name)],
    )
}

/// Unfiled's delete button for the chosen documents.
pub(crate) fn delete_chosen(chosen: impl Display) -> String {
    crate::i18n::phrase("Delete {chosen}…", &[("chosen", &chosen)])
}

/// That button, as a screen reader names it.
pub(crate) fn delete_chosen_label(chosen: impl Display) -> String {
    crate::i18n::phrase("Delete {chosen} documents", &[("chosen", &chosen)])
}

/// Unfiled's row that shows the documents past its newest seven.
pub(crate) fn show_all(hidden: impl Display) -> String {
    crate::i18n::phrase("Show all ({hidden} more)", &[("hidden", &hidden)])
}

/// A sidebar row's Delete, for the `count` documents it deletes.
/// Why a Project's document offers no Delete.
pub(crate) const DELETE_FROM_UNFILED: &str = "Move it to Unfiled first.";

pub(crate) fn delete_documents(count: usize) -> String {
    if count > 1 {
        crate::i18n::phrase("Delete {count} Documents…", &[("count", &count)])
    } else {
        crate::i18n::t("Delete Document…").to_string()
    }
}
