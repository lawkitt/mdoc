//! The sidebar's words: the panel controls, the tree's rows and
//! menus, the delete question, navigation's stops and the switcher, with their
//! counts worded here.
use std::fmt::Display;

pub(crate) const COLLAPSE_SIDEBAR: &str = "Collapse sidebar";
pub(crate) const PIN_SIDEBAR: &str = "Pin sidebar";
pub(crate) const APPEARANCE_HELP: &str = "Appearance and Help";
pub(crate) const EXPAND_SIDEBAR: &str = "Expand sidebar";
pub(crate) const FILES_CANNOT_OPEN: &str = "These files can't be opened";
pub(crate) const PROJECTS_AND_DOCUMENTS: &str = "Projects and documents";
pub(crate) const SEARCH_OR_RUN: &str = "Search or run an action";
pub(crate) const NEW_DOCUMENT: &str = crate::commands::table::NEW.label;
pub(crate) const SEARCH: &str = "Search…";
pub(crate) const LIBRARY: &str = "Library";
pub(crate) const BACK_TO_LIBRARY: &str = "Back to Library";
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

#[derive(Clone, Copy)]
pub(super) enum DocumentStatus {
    Attention,
    Processing,
    Queued,
    Pseudonymized,
    Ocr,
}

pub(super) fn active_document(title: &str) -> String {
    crate::i18n::phrase("Active document: {title}", &[("title", &title)])
}

/// The visible mark is the first state. Speech and the tip include them all.
pub(super) fn document_tooltip(
    title: &str,
    kind: &'static str,
    states: &[DocumentStatus],
    active: bool,
) -> String {
    let mut tip = if active {
        active_document(title)
    } else {
        title.to_owned()
    };
    tip.push('\n');
    tip.push_str(crate::i18n::t(kind));
    for state in states {
        tip.push('\n');
        tip.push_str(crate::i18n::t(match state {
            DocumentStatus::Attention => "Needs attention",
            DocumentStatus::Processing => "Processing…",
            DocumentStatus::Queued => "Queued",
            DocumentStatus::Pseudonymized => "Pseudonymized",
            DocumentStatus::Ocr => "Recognized with OCR",
        }));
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

/// A damaged document's title, where anybody can say it.
pub(super) fn damaged_title(title: &str) -> String {
    match title {
        "" => crate::i18n::t("Damaged document").into(),
        title => title.into(),
    }
}

/// What a damaged document's row says beside its title.
pub(super) const DAMAGED: &str = "Can't be opened";

/// The question about a damaged document.
pub(super) fn damaged_question(title: &str) -> String {
    match title {
        "" => crate::i18n::t("mdoc can't open this document").into(),
        title => crate::i18n::phrase("mdoc can't open “{title}”", &[("title", &title)]),
    }
}

/// What it says below: what is wrong, and what a delete takes. One without a
/// title may be of any Project.
pub(super) fn damaged_detail(title: &str, project: bool) -> String {
    let mut wrong = crate::i18n::t(
        "Its file is damaged or gone. To open the document again, put the file back from a backup.",
    )
    .to_owned();
    if title.is_empty() {
        wrong.push(' ');
        wrong.push_str(crate::i18n::t(
            "mdoc doesn't know which Project it belongs to. Until it opens again or is deleted, \
             no Project's text goes to an AI.",
        ));
    }
    let goes = crate::i18n::t(if project {
        "Deleting it also deletes its original and its AI replies. The Project's AI replies are \
         kept. This cannot be undone."
    } else {
        "Deleting it also deletes its original and its AI replies. This cannot be undone."
    });
    format!("{wrong}\n\n{goes}")
}
/// The notice when it opened again before it was deleted.
pub(super) const OPENS_AGAIN: &str = "The document opens again, so nothing was deleted.";

/// The delete question for several documents.
pub(crate) fn delete_many(count: impl Display) -> String {
    crate::i18n::phrase("Delete {count} documents?", &[("count", &count)])
}

/// What the delete question says goes and what stays, for `count` Unfiled
/// documents: the names and replies a Project they were in holds are its own.
pub(crate) fn delete_detail(count: usize) -> &'static str {
    crate::i18n::t(if count == 1 {
        "Its text, original, names and AI replies are deleted. Any Project it was in keeps \
         its own names and AI replies. This cannot be undone."
    } else {
        "Their text, originals, names and AI replies are deleted. Any Project they were in \
         keeps its own names and AI replies. This cannot be undone."
    })
}

pub(crate) fn could_not_delete(error: impl Display) -> String {
    crate::i18n::phrase(
        "Could not delete every document: {error}",
        &[("error", &error)],
    )
}

/// A Project's full description even when the name is truncated.
pub(super) fn project_row(name: &str, documents: usize, active: Option<&str>) -> String {
    let project = crate::i18n::phrase(
        "Project “{name}” · its names are kept in the Vault",
        &[("name", &name)],
    );
    let count = crate::workspace::home::text::project_counts(documents, 0);
    let mut description = format!("{project}\n{count}");
    if let Some(title) = active {
        description.push('\n');
        description.push_str(&active_document(title));
    }
    description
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
