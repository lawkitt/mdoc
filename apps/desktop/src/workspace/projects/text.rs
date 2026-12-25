//! Projects' words: each string a user reads on the Project page, in the
//! Open Project list, New Project, the folder sheet, moves, delete and export
//! is a constant or a function here, with its counts and plurals worded only
//! here.

use crate::i18n::{localized, phrase, t};

// ---- Export ---------------------------------------------------------------

/// An export that could not read its Project.
pub(crate) fn export_failed(error: impl std::fmt::Display) -> String {
    phrase(
        "Could not export the Project: {error}",
        &[("error", &error)],
    )
}
/// The folder picker's button.
pub(crate) fn export_here(name: &str) -> String {
    phrase("Export “{name}” Here", &[("name", &name)])
}
/// The folder picker did not open.
pub(crate) fn chooser_failed(name: &str, error: impl std::fmt::Display) -> String {
    phrase(
        "Could not export “{name}”: the folder chooser didn't open. {error}",
        &[("name", &name), ("error", &error)],
    )
}
/// A title in curly quotes, as a notice lists it.
pub(crate) fn quoted(title: impl std::fmt::Display) -> String {
    format!("\u{201c}{title}\u{201d}")
}

/// Why an export did not start: these could not be saved first.
pub(crate) fn unsaved_notice(name: &str, unsaved: &[String]) -> String {
    phrase(
        "Could not export “{name}”: {unsaved} could not be saved, so the export would miss the latest changes. Nothing was exported.",
        &[("name", &name), ("unsaved", &unsaved.join(", "))],
    )
}

/// What an export wrote, and what it could not.
pub(crate) fn exported_notice(
    name: &str,
    exported: Result<mdoc_vault::Exported, mdoc_vault::VaultError>,
) -> String {
    let exported = match exported {
        Ok(exported) => exported,
        Err(error) => {
            return phrase(
                "Could not export “{name}”: {error}",
                &[("name", &name), ("error", &error)],
            );
        }
    };
    let folder = dunce::simplified(&exported.folder).display().to_string();
    let n = exported.documents;
    let written = localized("{n} documents", &[("n", &n)], || match n {
        1 => "1 document".to_string(),
        n => format!("{n} documents"),
    });
    let mut notice = phrase(
        "Exported {written} of “{name}” to {folder}.",
        &[("written", &written), ("name", &name), ("folder", &folder)],
    );
    if !exported.failed.is_empty() {
        let failed: Vec<String> = (exported.failed.iter())
            .map(|(title, error)| format!("\u{201c}{title}\u{201d} ({error})"))
            .collect();
        notice.push_str(&phrase(
            " Not written in full: {failed}.",
            &[("failed", &failed.join(", "))],
        ));
    }
    notice
}

// ---- The folder sheet -----------------------------------------------------

/// Said when a tick would go over the cap.
pub(crate) const CAP_NOTE: &str = "Up to 20 files at a time";
/// A dropped folder with no name of its own.
pub(crate) const FOLDER: &str = "Folder";
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
/// "2 subfolders".
pub(crate) fn subfolders(n: usize) -> String {
    plural(n, "subfolder", "subfolders")
}
/// "1 hidden file".
pub(crate) fn hidden_files(n: usize) -> String {
    plural(n, "hidden file", "hidden files")
}
/// "2 subfolders, 1 hidden file skipped".
pub(crate) fn skipped(parts: &[String]) -> String {
    parts.join(", ") + " skipped"
}
/// A folder with nothing to open.
pub(crate) fn no_supported_files(folder: &str) -> String {
    format!("“{}” has no supported files", folder)
}
/// Its subfolders, skipped.
pub(crate) fn subfolders_inside_skipped(n: usize, folder: &str) -> String {
    format!("{} inside “{}” skipped", subfolders(n), folder)
}
/// Its hidden files, skipped.
pub(crate) fn hidden_files_skipped(n: usize) -> String {
    format!("{} skipped", hidden_files(n))
}
/// The notes of an empty folder's notice, as one sentence.
pub(crate) fn notes(notes: &[String]) -> String {
    notes.join("; ") + "."
}
/// A row whose file already has a tab, Unfiled.
pub(crate) const ALREADY_OPEN: &str = "Already open";
/// A row whose file is open in a Project.
pub(crate) fn in_project(name: &str) -> String {
    format!("In “{name}”")
}
/// The sheet's primary button with a Project to add to.
pub(crate) fn add_to(name: &str) -> String {
    format!("Add to “{}”", name)
}
/// The sheet's primary button otherwise.
pub(crate) const OPEN_AS_NEW_PROJECT: &str = "Open as New Project";
/// A dropped folder's Project could not be made.
pub(crate) fn could_not_become_project(folder: &str, error: impl std::fmt::Display) -> String {
    format!("“{}” could not become a Project: {error}", folder)
}
/// A row, as a screen reader reads it with its status.
pub(crate) fn row_label(name: &str, status: &str) -> String {
    format!("{}, {status}", name)
}
/// How many rows are ticked.
pub(crate) fn selected(ticked: usize, total: usize) -> String {
    format!("{ticked} of {total} selected")
}
/// The count with the cap's note.
pub(crate) fn with_cap_note(count: &str, note: &str) -> String {
    format!("{count}. {note}.")
}
/// The sheet, as a screen reader names it.
pub(crate) fn open_folder(folder: &str) -> String {
    format!("Open folder “{}”", folder)
}
/// The sheet's title: the folder's name in quotes.
pub(crate) fn quoted_name(folder: &str) -> String {
    format!("“{}”", folder)
}
/// The sheet's list, as a screen reader names it.
pub(crate) const FILES: &str = "Files";
/// The sheet's button that opens the ticked files as they are.
pub(crate) const OPEN_FILES: &str = "Open files";

// ---- New Project ----------------------------------------------------------

/// The sheet's title, also its name for a screen reader.
pub(crate) const NEW_PROJECT: &str = "New Project";
/// The line under the title.
pub(crate) const NEW_PROJECT_NOTE: &str = "Documents you add from its page land in it.";
/// The name field's placeholder and label.
pub(crate) const PROJECT_NAME: &str = "Project name";
pub(crate) const NAME: &str = "Name";
/// The sheet's button.
pub(crate) const CREATE: &str = "Create";
/// A Project that could not be made.
pub(crate) fn could_not_create(name: &str, error: impl std::fmt::Display) -> String {
    format!("Could not create “{name}”: {error}")
}
/// A change to a Project's names that its table refused or couldn't keep.
pub(crate) fn names_not_written(error: impl std::fmt::Display) -> String {
    phrase("Names not changed: {error}", &[("error", &error)])
}
/// A Project member whose names couldn't be read: it doesn't open.
pub(crate) fn names_not_read(error: impl std::fmt::Display) -> String {
    phrase(
        "Could not read its Project's names: {error}",
        &[("error", &error)],
    )
}
/// A taken name, numbered: "Lease 2".
pub(crate) fn numbered(name: &str, n: usize) -> String {
    format!("{name} {n}")
}

// ---- The Project page -----------------------------------------------------

/// The segments.
pub(crate) const DOCUMENTS: &str = "Documents";
pub(crate) const REPLIES: &str = "Replies";
pub(crate) const NAMES: &str = "Names";
pub(crate) const AI_ACTIVITY: &str = "AI activity";
/// The segment row, as a screen reader names it.
pub(crate) const PROJECT_VIEW: &str = "Project view";
/// The header's title bar label.
pub(crate) const PROJECT: &str = "Project";
/// The ⋯ menu.
pub(crate) const RENAME: &str = "Rename";
pub(crate) const CATEGORIES_TO_DETECT: &str = "Categories to detect";
pub(crate) const EXPORT_PROJECT: &str = crate::commands::table::EXPORT_PROJECT.label;
pub(crate) const DELETE_PROJECT: &str = crate::commands::table::DELETE_PROJECT.label;
/// The header's controls, as a screen reader names them.
pub(crate) fn rename(name: &str) -> String {
    format!("Rename {}", name)
}
pub(crate) const ADD_DOCUMENT: &str = "Add document";
pub(crate) fn actions_for(name: &str) -> String {
    format!("Actions for Project {}", name)
}

/// A Project page row's ⋯, for its document.
pub(crate) fn actions_for_document(title: &str) -> String {
    format!("Actions for “{title}”")
}

/// A Project page row's ⋯, for its reply.
pub(crate) fn actions_for_reply(title: &str) -> String {
    format!("Actions for the reply “{title}”")
}
/// Add document's file picker button.
pub(crate) fn add_to_curly(name: &str) -> String {
    format!("Add to \u{201c}{name}\u{201d}")
}
/// The file picker did not open.
pub(crate) fn chooser_did_not_show(error: impl std::fmt::Display) -> String {
    format!("Could not show the file chooser: {error}")
}
/// The Documents segment.
pub(crate) const NO_DOCUMENTS: &str =
    "No documents yet. Add a document, or drop files on this page.";
pub(crate) const MOVE_TO_UNFILED: &str = "Move to Unfiled";
/// The Documents segment's grid or list (#1434).
pub(crate) const DOCUMENTS_VIEW: &str = "Show documents as";
pub(crate) const GRID_VIEW: &str = "Grid view";
pub(crate) const LIST_VIEW: &str = "List view";
pub(crate) const NEEDS_REVIEW: &str = "Needs review";
pub(crate) const REVIEWED: &str = "Reviewed";
/// What a card says to a screen reader: "Services Agreement, PDF, needs
/// review, changed 27 Nov".
pub(crate) fn card_label(title: &str, kind: &str, needs_review: bool, day: &str) -> String {
    let status = if needs_review {
        "needs review"
    } else {
        "reviewed"
    };
    format!("{title}, {kind}, {status}, changed {day}")
}
/// The Replies segment.
pub(crate) const NO_REPLIES: &str = "No saved replies. An AI reply pasted into one of this Project's documents is \
                 kept here.";
pub(crate) const DELETE: &str = "Delete…";
/// The Names segment: the search field and the add field.
pub(crate) const SEARCH_NAMES: &str = "Search names";
pub(crate) const ADD_A_NAME: &str = "Add a name";
/// An identity's count in one open member.
pub(crate) fn open_count(title: &str, count: usize) -> String {
    format!("{title}: {count}")
}
/// What joins a row's parts.
pub(crate) const DOT: &str = " · ";
/// An identity's alias and its first original.
pub(crate) fn identity_line(alias: &str, original: &str) -> String {
    format!("{} · {}", alias, original)
}
/// An identity's variants, with its counts in the open members.
pub(crate) fn variants(n: usize, counts: &str) -> String {
    format!(
        "{} {}{}",
        n,
        if n == 1 { "variant" } else { "variants" },
        if counts.is_empty() {
            String::new()
        } else {
            format!(" · {counts}")
        }
    )
}
pub(crate) const FORGET_IDENTITY_MENU: &str = "Forget identity…";
/// Forgetting an identity, with the names merged into it: the question,
/// naming each alias it erases, its detail and its button.
pub(crate) fn forget_identity_question(aliases: &[String]) -> String {
    let quoted: Vec<String> = aliases.iter().map(|alias| format!("“{alias}”")).collect();
    match quoted.as_slice() {
        [] => t("Forget identity?").into(),
        [one] => phrase("Forget identity {alias}?", &[("alias", one)]),
        [rest @ .., last] => localized(
            "Forget identities {aliases}?",
            &[("aliases", &quoted.join(", "))],
            || format!("Forget identities {} and {last}?", rest.join(", ")),
        ),
    }
}
/// The detail under Forget's question for `count` identities; `changed`:
/// it asks again because the identities changed while it asked (#1665).
pub(crate) fn forget_identity_detail(count: usize, changed: bool) -> String {
    // After forgetting a merged group each name shows its own alias again.
    let detail = if count > 1 {
        t(
            "mdoc permanently forgets these identities' originals in this Project. In document text, each merged name shows its own alias again. A document that came from Unfiled or another Project can show the originals again once it is back there.",
        )
    } else {
        t(
            "mdoc permanently forgets this identity's originals in this Project. Document text is untouched. A document that came from Unfiled or another Project can show the originals again once it is back there.",
        )
    };
    if changed {
        format!(
            "{} {detail}",
            t("The identities to forget changed since you were asked.")
        )
    } else {
        detail.into()
    }
}
pub(crate) fn forget_button(count: usize) -> &'static str {
    if count > 1 {
        "Forget Identities"
    } else {
        "Forget Identity"
    }
}
/// Forget's answer after another window or app merged or forgot that
/// identity meanwhile (#1706).
pub(crate) fn forget_identity_gone(alias: &str) -> String {
    phrase(
        "Nothing was forgotten: another window or app changed “{alias}” since you were asked.",
        &[("alias", &alias)],
    )
}
pub(crate) const NO_NAMES: &str =
    "No names yet. Names replaced in this Project's documents appear here.";
pub(crate) const NO_NAMES_MATCH: &str = "No names match.";
/// A name no document of the Project refers to (Decision 34).
pub(crate) const UNUSED: &str = "Unused";
/// Another name that shows apart and holds a wording of this one
/// (Decision 25), with its category when that differs (Decision 75).
pub(crate) fn same_name_as(alias: &str, category: Option<&str>) -> String {
    match category {
        Some(category) => phrase(
            "Same name as {alias} ({category})",
            &[("alias", &alias), ("category", &category)],
        ),
        None => phrase("Same name as {alias}", &[("alias", &alias)]),
    }
}
pub(crate) const MERGE: &str = "Merge";
/// A name linked into the row's, with its Separate.
pub(crate) fn merged_name(alias: &str, wording: &str) -> String {
    phrase(
        "Merged: {alias} · {wording}",
        &[("alias", &alias), ("wording", &wording)],
    )
}
pub(crate) const SEPARATE: &str = "Separate";
pub(crate) const RENAME_NAME: &str = "Rename";
pub(crate) const NEW_ALIAS: &str = "New alias";
pub(crate) const SAVE_ALIAS: &str = "Save";
/// A rename to an alias another name holds or held (Decision 27).
pub(crate) fn alias_held(alias: &str) -> String {
    phrase(
        "{alias} is another name's alias, given to it or used before. Choose another alias.",
        &[("alias", &alias)],
    )
}
pub(crate) const INVALID_ALIAS: &str =
    "An alias starts with a letter and holds only letters, digits, - and _.";
/// A custom alias that reads as a generated one, or holds one (#1955,
/// correction 8).
pub(crate) const GENERATED_ALIAS: &str =
    "An alias may not look like one mdoc gives, such as PERSON_1 or NAME_P1.";
/// Merge refused across categories (Decision 48): the user changes one first.
pub(crate) fn other_category(theirs: &str) -> String {
    phrase(
        "That name's category is {theirs}. Give this one the same category first, then merge.",
        &[("theirs", &theirs)],
    )
}
/// Gives the row's name the other's category.
pub(crate) fn make_it(category: &str) -> String {
    phrase("Change to {category}", &[("category", &category)])
}
/// Any other refusal: the list changed under the action.
pub(crate) const NAME_CHANGED: &str = "That name changed meanwhile. Try again.";
/// The categories to detect.
pub(crate) const CATEGORIES_NOTE: &str =
    "Scans skip categories that are off. Names you mark yourself are still replaced.";
/// The Project's lists.
pub(crate) const ALWAYS_AND_NEVER: &str = "Always and never replace";
pub(crate) const LISTS_NOTE: &str = "Scans in this Project's documents propose what you marked yourself and skip \
                 what you kept.";
pub(crate) const ALWAYS_REPLACE: &str = "Always replace";
pub(crate) const NEVER_REPLACE: &str = "Never replace";
pub(crate) const NO_ALWAYS: &str = "Nothing yet. Words you mark yourself appear here.";
pub(crate) const NO_NEVER: &str =
    "Nothing yet. Names you keep everywhere in a document appear here.";
pub(crate) const REMOVE: &str = "Remove";
pub(crate) fn remove_named(wording: &str) -> String {
    format!("Remove “{wording}”")
}
/// A document's file family, as its icon's tooltip names it.
pub(crate) const PDF: &str = "PDF document";
pub(crate) const DOC: &str = "Word document";
pub(crate) const XLS: &str = "Spreadsheet";
pub(crate) const PPT: &str = "Presentation";
pub(crate) const BOOK: &str = "E-book";
pub(crate) const IMG: &str = "Image";
pub(crate) const SCAN: &str = "Scanned document";
pub(crate) const MD: &str = "Markdown document";
pub(crate) const TXT: &str = "Text document";
/// "4 documents · 2 replies · 11 names · created 3 Nov".
pub(crate) fn project_counts(
    documents: usize,
    replies: usize,
    names: usize,
    created: &str,
) -> String {
    let plural = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    format!(
        "{} · {} · {} · created {}",
        plural(documents, "document", "documents"),
        plural(replies, "reply", "replies"),
        plural(names, "name", "names"),
        created
    )
}
/// A date as the page writes it: "3 Nov".
pub(crate) fn day_month(day: impl std::fmt::Display, month: usize) -> String {
    format!(
        "{day} {}",
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
        ][month]
    )
}

// ---- Loading, moves and delete --------------------------------------------

/// Projects that could not be read when the Vault opened.
pub(crate) fn projects_not_opened(failed: usize) -> String {
    localized(
        "{failed} Projects could not be opened. They are damaged or saved with another key.",
        &[("failed", &failed)],
        || {
            if failed == 1 {
                "1 Project could not be opened. It is damaged or saved with another key.".into()
            } else {
                format!(
                    "{failed} Projects could not be opened. They are damaged or saved with another key."
                )
            }
        },
    )
}
/// A move that could not start.
pub(crate) fn could_not_move_curly(title: &str, error: impl std::fmt::Display) -> String {
    phrase(
        "Could not move “{title}”: {error}",
        &[("title", &title), ("error", &error)],
    )
}
/// A move the Vault refused.
pub(crate) fn could_not_move(title: &str, error: impl std::fmt::Display) -> String {
    phrase(
        "Could not move “{title}”: {error}",
        &[("title", &title), ("error", &error)],
    )
}
/// Asks before a move to Project `place`, which forgot `names`.
pub(crate) fn forgotten_there(names: &[&str], place: &str) -> String {
    let names = match names {
        _ if crate::i18n::translation("You forgot {names} in “{place}”.").is_some() => {
            names.join(", ")
        }
        [one] => one.to_string(),
        [one, two] => format!("{one} and {two}"),
        [more @ .., last] => format!("{}, and {last}", more.join(", ")),
        [] => String::new(),
    };
    phrase(
        "You forgot {names} in “{place}”.",
        &[("names", &names), ("place", &place)],
    )
}
/// What that move does, and how to take it back.
pub(crate) fn forgotten_there_detail(names: usize) -> &'static str {
    t(if names == 1 {
        "If you move this document there, mdoc can't restore the name in it or in its replies. \
         You can move the document back to restore it."
    } else {
        "If you move this document there, mdoc can't restore these names in it or in its replies. \
         You can move the document back to restore them."
    })
}
/// The question's button that moves it.
pub(crate) const MOVE: &str = "Move";
/// Where a document went, for the toast.
pub(crate) const UNFILED: &str = "Unfiled";
/// The toast after an Undo.
pub(crate) fn moved_back(title: &str, place: &str) -> String {
    phrase(
        "“{title}” moved back to {place}.",
        &[("title", &title), ("place", &place)],
    )
}
/// The toast after a move, with the aliases it renumbered.
pub(crate) fn moved(title: &str, place: &str, renumbered: usize) -> String {
    if renumbered > 0 {
        localized(
            "“{title}” moved to {place}. {renumbered} aliases renumbered to fit.",
            &[
                ("title", &title),
                ("place", &place),
                ("renumbered", &renumbered),
            ],
            || {
                format!(
                    "“{title}” moved to {place}. {renumbered} {} renumbered to fit.",
                    if renumbered == 1 { "alias" } else { "aliases" }
                )
            },
        )
    } else {
        phrase(
            "“{title}” moved to {place}.",
            &[("title", &title), ("place", &place)],
        )
    }
}
/// A move took apart names merged where the document came from: the place
/// it joined holds them apart, and a move links no two names there (#1527
/// Decision 21).
pub(crate) fn merged_names_apart(title: &str) -> String {
    phrase(
        "Names merged where “{title}” came from are apart here. You can merge them again.",
        &[("title", &title)],
    )
}
/// Deleting a Project: the question.
pub(crate) fn delete_project_question(name: &str) -> String {
    phrase("Delete the Project “{name}”?", &[("name", &name)])
}
/// The question's detail for a Project with no documents and `replies` of
/// its own, and its button.
pub(crate) fn delete_empty_detail(replies: usize) -> String {
    let names = t("Its names are deleted with it. This cannot be undone.");
    with_reply_warning(names.to_string(), 0, replies)
}
pub(crate) const DELETE_BUTTON: &str = "Delete";
/// Moving a document keeps its replies, but the Project's own replies
/// are lost whichever action is chosen.
pub(crate) fn delete_detail(count: usize, replies: usize) -> String {
    let choice = if count == 1 {
        t("Move its document to Unfiled, keeping its name replacements, or delete it with the Project. This cannot be undone.").into()
    } else {
        phrase(
            "Move its {count} documents to Unfiled, keeping their name replacements, or delete them with the Project. This cannot be undone.",
            &[("count", &count)],
        )
    };
    with_reply_warning(choice, count, replies)
}

fn with_reply_warning(choice: String, documents: usize, n: usize) -> String {
    if n == 0 {
        return choice;
    }
    let key = if documents == 0 {
        "{n} saved AI replies will be permanently deleted."
    } else {
        "{n} saved AI replies will be permanently deleted, even if you move the documents to Unfiled."
    };
    let warning = localized(key, &[("n", &n)], || {
        let replies = if n == 1 { "reply" } else { "replies" };
        let suffix = match documents {
            0 => ".",
            1 => ", even if you move the document to Unfiled.",
            _ => ", even if you move the documents to Unfiled.",
        };
        format!("{n} saved AI {replies} will be permanently deleted{suffix}")
    });
    format!("{choice}\n\n{warning}")
}
/// The question's buttons with documents.
pub(crate) const DELETE_DOCUMENTS: &str = "Delete Documents";
/// A delete whose member could not be saved first.
pub(crate) fn delete_member_not_saved(name: &str, error: impl std::fmt::Display) -> String {
    phrase(
        "Could not delete the Project: “{name}” could not be saved first, so nothing was moved. {error}",
        &[("name", &name), ("error", &error)],
    )
}
/// A delete the Vault refused.
pub(crate) fn could_not_delete(error: impl std::fmt::Display) -> String {
    phrase(
        "Could not delete the Project: {error}",
        &[("error", &error)],
    )
}
/// A delete whose members changed after its question.
pub(crate) const DELETE_CHANGED: &str = "The Project's documents or AI replies changed before it was deleted, \
             so nothing was deleted. Choose again for them as they are now.";

// ---- The Open Project list ------------------------------------------------

/// The list's title and close button.
pub(crate) const OPEN_PROJECT: &str = "Open Project";
pub(crate) const CLOSE_PROJECT_LIST: &str = "Close Project list";
/// A row, as a screen reader names it.
pub(crate) fn open_named(name: &str) -> String {
    format!("Open {}", name)
}
/// A row's detail: its names and documents, and whether it is open.
pub(crate) fn list_row_detail(names: usize, documents: usize, open: bool) -> String {
    format!(
        "{names} {} · {documents} {}{}",
        if names == 1 { "name" } else { "names" },
        if documents == 1 {
            "document"
        } else {
            "documents"
        },
        if open { " · open" } else { "" }
    )
}
/// The list with no Project.
pub(crate) const NO_PROJECTS: &str = "No Projects yet. Choose New Project, or right-click a document \
                             and choose Move to New Project.";
/// The list while the Vault waits for its key.
pub(crate) const LOCKED: &str = "Your documents are locked.";
pub(crate) const UNLOCK: &str = "Unlock…";
