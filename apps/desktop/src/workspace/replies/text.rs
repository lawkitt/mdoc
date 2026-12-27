//! Saved replies' words: each string a user reads of saving an AI reply
//! and of the Reply page is a constant or a function here, with its counts
//! worded only here.
use crate::i18n::{phrase, translation};
use std::fmt::Display;

// Saving.

/// The notice when Paste AI Reply runs before its document is in mdoc.
pub(crate) const NOT_IN_MDOC_PASTE: &str = "The AI reply could not be saved: its document is not \
     in mdoc yet. Type in it first, then paste the reply again.";
/// A saved reply's title, from the name its document shows.
pub(crate) fn reply_title(name: &str) -> String {
    let name = name.strip_suffix(".md").unwrap_or(name);
    phrase("Reply to {name}", &[("name", &name)])
}
/// The notice when a reply could not be saved, and why (`why`).
pub(crate) fn could_not_save(why: impl Display) -> String {
    phrase("Could not save the AI reply: {why}.", &[("why", &why)])
}

/// The notice when the record of what left from Projects and Unfiled
/// documents `names` was damaged or gone.
pub(crate) fn copies_lost(names: &[String]) -> String {
    phrase(
        "mdoc's record of the texts that left {names} was damaged or gone, so mdoc started a new \
         one. In an AI's answer to an earlier text, choose yourself who an alias means.",
        &[("names", &quoted(names))],
    )
}

/// The notice when the names of Projects and Unfiled documents `names` were
/// damaged or gone.
pub(crate) fn names_lost(names: &[String]) -> String {
    phrase(
        "mdoc's list of the names in {names} was damaged or gone, so mdoc built it again from the \
         documents. Combined names are separate again, an alias you changed may be the old one \
         again, and names that no document has are missing.",
        &[("names", &quoted(names))],
    )
}

/// The notice when a Forget couldn't reach documents `titles`.
pub(crate) fn missed_by_forget(titles: &[String]) -> String {
    phrase(
        "mdoc can't open {titles}, so the name wasn't forgotten there. If the document opens \
         again, the name comes back with it.",
        &[("titles", &quoted(titles))],
    )
}

fn quoted(titles: &[String]) -> String {
    let titles: Vec<_> = titles.iter().map(|title| format!("“{title}”")).collect();
    titles.join(", ")
}

// Promote to Document.

/// Why a promoted document can't be opened: its id.
pub(crate) const INVALID_ID: &str = "Invalid id.";
/// The notice when Promote failed with `error`.
pub(crate) fn could_not_promote(error: impl Display) -> String {
    phrase(
        "Could not promote the AI reply: {error}.",
        &[("error", &error)],
    )
}

// Delete.

/// Use a complete question when the reply's title is unavailable.
pub(crate) fn delete_title(title: Option<&str>) -> String {
    match title {
        Some(title) => phrase("Delete “{title}”?", &[("title", &title)]),
        None => crate::i18n::t("Delete this reply?").into(),
    }
}
/// The delete question's detail.
pub(crate) const DELETE_DETAIL: &str =
    "Its text is deleted from this computer. This cannot be undone.";
/// The delete question's button.
pub(crate) const DELETE: &str = "Delete";
/// The notice when the delete failed with `error`.
pub(crate) fn could_not_delete(error: impl Display) -> String {
    phrase(
        "Could not delete the AI reply: {error}",
        &[("error", &error)],
    )
}

// The Reply page.

/// The page's title.
pub(crate) const AI_REPLY: &str = "AI reply";
/// The page when its reply can't be read, with `error`.
pub(crate) fn cant_be_opened(error: impl Display) -> String {
    phrase("This reply can't be opened: {error}", &[("error", &error)])
}
/// The place of a reply whose document is Unfiled.
pub(crate) const UNFILED: &str = "Unfiled";
/// The place of a reply in Project `place`.
pub(crate) fn in_project(place: impl Display) -> String {
    phrase("Project “{name}”", &[("name", &place)])
}
/// The summary: `values` restored, `unrecognized` not.
pub(crate) fn restored(values: usize, unrecognized: usize) -> String {
    let key = "{restored} values restored · {unrecognized} unrecognized";
    if translation(key).is_some() {
        return phrase(
            key,
            &[("restored", &values), ("unrecognized", &unrecognized)],
        );
    }
    format!(
        "{values} {} restored · {} unrecognized",
        if values == 1 { "value" } else { "values" },
        unrecognized
    )
}
/// Under a reply that restores nothing; `first`: no alias left its document or
/// Project yet.
pub(crate) fn nothing_restored(first: bool) -> &'static str {
    crate::i18n::t(match first {
        true => {
            "No alias from this document was copied for AI yet, so nothing can be restored. \
             Copy it for AI first, then paste the answer again."
        }
        false => "No alias in this reply could be matched to a name, so nothing can be restored.",
    })
}
/// Between the parts of the page's line about the reply, and of where
/// it came from.
pub(crate) const SEPARATOR: &str = " · ";
/// The page's Copy.
pub(crate) const COPY_REPLY: &str = "Copy reply";
/// The page's move to the next value not restored.
pub(crate) const NEXT_UNRECOGNIZED: &str = "Next unrecognized";
/// The page's Promote.
pub(crate) const PROMOTE_TO_DOCUMENT: &str = "Promote to Document";
/// The page's Delete.
pub(crate) const DELETE_REPLY: &str = "Delete Reply…";
/// Where a reply came from: a document whose title is unknown.
pub(crate) const FROM_A_DOCUMENT: &str = "From a document";
/// Where a reply came from: document `title`.
pub(crate) fn from_document(title: impl Display) -> String {
    phrase("From “{title}”", &[("title", &title)])
}
/// Where a reply came from: its Project.
pub(crate) const FROM_THE_PROJECT: &str = "From the Project";

// Who an alias is, in one reply (#1785).

/// The menu's question about `alias`.
pub(crate) fn who_is(alias: impl Display) -> String {
    phrase("Who is {alias} in this reply?", &[("alias", &alias)])
}
/// The menu when its reply's place has no name to give.
pub(crate) const NO_NAMES_TO_CHOOSE: &str = "No names to choose from here.";
/// The menu's way out, which leaves the alias as it is.
pub(crate) const LEAVE_UNRESOLVED: &str = "Leave unresolved";
/// The notice when the name could not be given, with `error`.
pub(crate) fn could_not_assign(error: impl Display) -> String {
    phrase(
        "Could not give the name in this reply: {error}",
        &[("error", &error)],
    )
}
