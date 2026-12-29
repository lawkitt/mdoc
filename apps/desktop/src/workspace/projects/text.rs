//! Projects' words: each string a user reads on the Project page, in the
//! Open Project list, New Project, the folder sheet, moves, delete and export
//! is a constant or a function here, with its counts and plurals worded only
//! here.

use crate::i18n::{localized, phrase, t};
pub(crate) use crate::review::text::{
    COMPARE, MAY_BE_THE_SAME, NONE_OF_THEM, NOT_THE_SAME, ONE_ALIAS_FOR_BOTH, both_will_use,
    counts_for, may_be, now_is_in, same_one, so_many_fit,
};
use mdoc_pii::Category;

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
pub(crate) fn names_not_read(error: impl std::fmt::Display) -> String {
    phrase(
        "This Project's names can't be read, and nothing in it can leave for an AI: {error}",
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
/// The Names tab's own search, over its list.
pub(crate) const SEARCH_NAMES_OR_ALIASES: &str = "Search names or aliases";
pub(crate) const ADD_NAME: &str = "Add name";
pub(crate) const ADD: &str = "Add";
pub(crate) const SCAN_SETTINGS: &str = "Scan settings";
/// The edge between the list and the details, as a screen reader names it.
pub(crate) const LIST_WIDTH: &str = "Width of the list";
/// Before the words that a search found, where the line doesn't show them:
/// "also Dan 2".
pub(crate) const ALSO: &str = "also";
/// A name's details: nothing chosen, what the AI gets, and its places.
pub(crate) const CHOOSE_A_NAME: &str = "Choose a name to see where it stands.";
pub(crate) fn ai_sees(alias: &str) -> String {
    phrase("AI sees {alias}", &[("alias", &alias)])
}
pub(crate) fn actions_for_name(name: &str) -> String {
    phrase("Actions for “{name}”", &[("name", &name)])
}
pub(crate) const ALL: &str = "All";
pub(crate) const JOINED_NAMES: &str = "Joined names";
pub(crate) const IN_NO_DOCUMENT: &str = "This name isn't in the text of any document.";
/// The heading over those, and the same beside one of them.
pub(crate) const NOWHERE: &str = "In no document";
pub(crate) const DOCUMENT_NOT_READ: &str = "This document can't be read.";
pub(crate) const PLACE_GONE: &str = "This place is not in the document any more.";
pub(crate) fn places(places: usize) -> String {
    localized(
        "Places: {places}",
        &[("places", &places)],
        || match places {
            1 => "1 place".into(),
            n => format!("{n} places"),
        },
    )
}
pub(crate) fn places_in(all: usize, documents: usize) -> String {
    let values: &[(&str, &dyn std::fmt::Display)] = &[("places", &all), ("documents", &documents)];
    localized("Places: {places} · Documents: {documents}", values, || {
        let documents = match documents {
            1 => "1 document".into(),
            n => format!("{n} documents"),
        };
        format!("{} in {documents}", places(all))
    })
}
pub(crate) fn places_of(shown: usize, all: usize) -> String {
    phrase(
        "{shown} of {places} places",
        &[("shown", &shown), ("places", &all)],
    )
}
pub(crate) fn show_more(more: usize) -> String {
    phrase("Show {n} more", &[("n", &more)])
}
pub(crate) const SHOW_FEWER: &str = "Show fewer";
pub(crate) const FORGET_IDENTITY_MENU: &str = "Forget…";
/// Forgetting a name, with those joined to it: the question, naming each one
/// it erases, by its words and its alias, its detail and its
/// button.
pub(crate) fn forget_identity_question(names: &[mdoc_session::names::Listed]) -> String {
    let quoted = names.iter().map(|one| match one.words.first() {
        Some(words) => format!("“{words}” ({})", one.alias),
        None => format!("“{}”", one.alias),
    });
    let quoted: Vec<String> = quoted.collect();
    match quoted.as_slice() {
        [] => t("Forget name?").into(),
        [one] => phrase("Forget {name}?", &[("name", one)]),
        [rest @ .., last] => localized("Forget {names}?", &[("names", &quoted.join(", "))], || {
            format!("Forget {} and {last}?", rest.join(", "))
        }),
    }
}
/// The detail under Forget's question for `count` names; `changed`:
/// it asks again because the names changed while it asked (#1665).
pub(crate) fn forget_identity_detail(count: usize, changed: bool) -> String {
    // After forgetting a merged group each name shows its own alias again.
    let detail = if count > 1 {
        t(
            "mdoc permanently forgets these names in this Project. In document text, each joined name shows its own alias again. A document outside this Project keeps the names and brings them back when you move it here.",
        )
    } else {
        t(
            "mdoc permanently forgets this name in this Project. In document text, its alias stays. A document outside this Project keeps the name and brings it back when you move it here.",
        )
    };
    if changed {
        format!(
            "{} {detail}",
            t("The names to forget changed since you were asked.")
        )
    } else {
        detail.into()
    }
}
pub(crate) fn forget_button(count: usize) -> &'static str {
    if count > 1 {
        "Forget Names"
    } else {
        "Forget Name"
    }
}
/// Forget's answer after another window or app merged or forgot that
/// name meanwhile (#1706).
pub(crate) fn forget_identity_gone(alias: &str) -> String {
    phrase(
        "Nothing was forgotten: another window or app changed “{alias}” since you were asked.",
        &[("alias", &alias)],
    )
}
pub(crate) const NO_NAMES: &str =
    "No names yet. Names replaced in this Project's documents appear here.";
pub(crate) const NO_NAMES_MATCH: &str = "No names match.";
/// The names page before it has names: what comes next.
pub(crate) const NO_DOCUMENTS_NO_NAMES: &str =
    "Add a document. mdoc then lists the names it finds.";
pub(crate) fn wait_for_a_scan(documents: usize) -> String {
    localized(
        "Documents that wait for a scan: {n}. Open one to find its names.",
        &[("n", &documents)],
        || match documents {
            1 => "1 document waits for a scan. Open it to find its names.".into(),
            n => format!("{n} documents wait for a scan. Open one to find its names."),
        },
    )
}
pub(crate) fn nothing_has(typed: &str) -> String {
    phrase("No name or alias has “{typed}”.", &[("typed", &typed)])
}
pub(crate) const CLEAR_SEARCH: &str = "Clear search";
pub(crate) fn who_is(name: &str, category: Category) -> String {
    match category {
        Category::Person => phrase("Who does “{name}” refer to?", &[("name", &name)]),
        _ => phrase("What does “{name}” refer to?", &[("name", &name)]),
    }
}
pub(crate) fn is_the_same(name: &str, other: &str) -> String {
    let values: &[(&str, &dyn std::fmt::Display)] = &[("name", &name), ("other", &other)];
    phrase("Is “{name}” the same as “{other}”?", values)
}
pub(crate) const LATER: &str = "Later";
/// None of them, while a search shows only some.
pub(crate) fn none_of_all(people: usize) -> String {
    phrase("None of the {n}", &[("n", &people)])
}
pub(crate) const SEARCH_THESE: &str = "Search these names";
pub(crate) fn so_many_of(shown: usize, all: usize) -> String {
    phrase("{at} of {of}", &[("at", &shown), ("of", &all)])
}
pub(crate) fn show_all_places(places: usize) -> String {
    phrase("Show all {n} places", &[("n", &places)])
}
/// What an answer did, and what a screen reader adds to it.
pub(crate) fn now_is(name: &crate::names::Row, other: &crate::names::Row) -> String {
    let aliases = [&name.name.alias, &other.name.alias].map(String::as_str);
    crate::review::text::now_is([&name.title, &other.title], aliases)
}
pub(crate) fn both_use(alias: &str) -> String {
    phrase("Both use {alias}.", &[("alias", &alias)])
}
pub(crate) fn both_would_use(alias: &str) -> String {
    let alias: &[(&str, &dyn std::fmt::Display)] = &[("alias", &alias)];
    phrase("If they are the same, both use {alias}.", alias)
}
pub(crate) use crate::review::text::{on_its_own, on_its_own_in};
pub(crate) const ASKED_AGAIN: &str = "mdoc may ask again in a new document.";
pub(crate) const NOT_ASKED_AGAIN: &str = "mdoc won't ask about these names again.";
pub(crate) const KEPT_FOR_LATER: &str = "The question stays in the list";
pub(crate) fn next_question(name: &str) -> String {
    phrase("Next question: {name}", &[("name", &name)])
}
pub(crate) const UNDO_ANSWER: &str = "Undo";
pub(crate) const SAME_AS: &str = "Same as…";
/// Those that go with a name when it is separated.
pub(crate) fn comes_along(names: &str) -> String {
    phrase("Comes along: {names}", &[("names", &names)])
}
pub(crate) const CHANGE_CATEGORY: &str = "Change category…";
/// Adding a name: the Project has its words already, or scans leave its
/// category out.
pub(crate) fn already_here(name: &str, alias: &str) -> String {
    let values: &[(&str, &dyn std::fmt::Display)] = &[("name", &name), ("alias", &alias)];
    phrase("Already here: {name}, {alias}", values)
}
pub(crate) const SHOW_NAME: &str = "Show";
pub(crate) fn off_in_scan_settings(category: &str) -> String {
    phrase(
        "{category} is off in this Project's scan settings.",
        &[("category", &category)],
    )
}
/// Why a label is refused.
pub(crate) fn known_word(label: &str) -> String {
    phrase(
        "“{word}” is part of a name. AI would see it.",
        &[("word", &label)],
    )
}
pub(crate) const SEPARATE: &str = "Separate";
pub(crate) const CHANGE_ALIAS: &str = "Change alias…";
pub(crate) const NEW_ALIAS: &str = "New alias";
pub(crate) const SAVE_ALIAS: &str = "Save";
/// Any other refusal: the list changed under the action.
pub(crate) const NAME_CHANGED: &str = "That name changed meanwhile. Try again.";
/// Scan settings, in its sheet.
pub(crate) fn scan_settings_off(off: usize) -> String {
    phrase("Scan settings · {off} off", &[("off", &off)])
}
pub(crate) fn scan_settings_for(project: &str) -> String {
    phrase("Scan settings for {project}", &[("project", &project)])
}
pub(crate) const SCAN_SETTINGS_NOTE: &str =
    "For the next scans. Names you already replaced stay replaced.";
pub(crate) const WHAT_TO_LOOK_FOR: &str = "What to look for";
pub(crate) const TURN_ALL_ON: &str = "Turn all on";
pub(crate) const SKIP_DURING_SCANS: &str = "Skip during scans";
pub(crate) const ALWAYS_SUGGEST: &str = "Always suggest";
/// Beside the phrases: they are changed there.
pub(crate) const FROM_SETTINGS: &str = "Settings › Detection";
/// Under a phrase that scans leave out while its category is off.
pub(crate) fn off_because(category: &str) -> String {
    phrase("Off, because {category} is off", &[("category", &category)])
}
pub(crate) const DONE: &str = "Done";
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
/// A move the Vault refused.
pub(crate) fn could_not_move(title: &str, error: impl std::fmt::Display) -> String {
    phrase(
        "Could not move “{title}”: {error}",
        &[("title", &title), ("error", &error)],
    )
}
/// Where a document went, for the toast.
pub(crate) const UNFILED: &str = "Unfiled";
/// The toast after an Undo.
pub(crate) fn moved_back(title: &str, place: &str) -> String {
    phrase(
        "“{title}” moved back to {place}.",
        &[("title", &title), ("place", &place)],
    )
}
/// The toast after a move.
pub(crate) fn moved(title: &str, place: &str) -> String {
    phrase(
        "“{title}” moved to {place}.",
        &[("title", &title), ("place", &place)],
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

/// The detail where `unopened` of its `count` documents don't open: nobody
/// can move those.
pub(crate) fn delete_unopened_detail(count: usize, unopened: &[String], replies: usize) -> String {
    let titles: Vec<_> = unopened.iter().map(|title| format!("“{title}”")).collect();
    let choice = phrase(
        "mdoc can't open {titles}. While that is so, the Project's documents can't move to \
         Unfiled, only be deleted with it. This cannot be undone.",
        &[("titles", &titles.join(", "))],
    );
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
