//! Home's words: each string a user reads on Home is a constant or a
//! function here, with its counts and ages worded only here.

/// The header's title.
pub(crate) const HOME: &str = "Home";
/// The library's title (#1435).
pub(crate) const LIBRARY: &str = "Library";
/// The library's line under its title: "3 Projects · 7 documents · 2 need
/// review", each part only when there is one.
pub(crate) fn library_summary(projects: usize, documents: usize, need_review: usize) -> String {
    let mut parts = Vec::new();
    match projects {
        0 => {}
        1 => parts.push("1 Project".to_string()),
        n => parts.push(format!("{n} Projects")),
    }
    parts.push(match documents {
        1 => "1 document".to_string(),
        n => format!("{n} documents"),
    });
    if need_review > 0 {
        parts.push(self::need_review(need_review));
    }
    parts.join(" · ")
}
/// The Add button and its menu.
pub(crate) const ADD: &str = "Add";
pub(crate) const ADD_MENU: &str = "Add documents, a Project or a reply";
pub(crate) const PASTE_AS_DOCUMENT: &str = "Paste text as new document";
pub(crate) const NEW_PROJECT: &str = crate::commands::table::NEW_PROJECT.label;
/// The library's sections.
pub(crate) const PROJECTS: &str = "Projects";
/// The Projects section's link past its first rows, and back.
pub(crate) fn show_all(n: usize) -> String {
    format!("Show all {n}")
}
pub(crate) const SHOW_FEWER: &str = "Show fewer";
/// A Project card's counts: "5 documents · 1 reply".
pub(crate) fn project_counts(documents: usize, replies: usize) -> String {
    let documents = match documents {
        0 => "No documents".to_string(),
        1 => "1 document".to_string(),
        n => format!("{n} documents"),
    };
    match replies {
        0 => documents,
        1 => format!("{documents} · 1 reply"),
        n => format!("{documents} · {n} replies"),
    }
}
/// A Project card's status with nothing to review.
pub(crate) const ALL_REVIEWED: &str = "All reviewed";
/// A Project card as a screen reader reads it.
pub(crate) fn project_card_label(name: &str, counts: &str, status: &str, day: &str) -> String {
    format!("{name}, Project, {counts}, {status}, changed {day}")
}
/// The sample's card, whose press opens the sample (#1437).
pub(crate) fn sample_card_label(name: &str, counts: &str) -> String {
    format!("{name}, sample Project, {counts}, Try the sample")
}
/// The empty library's heading and line.
pub(crate) const ADD_FIRST_DOCUMENT: &str = "Add your first document";
/// The drop pill while files are dragged over a full library.
pub(crate) fn add_files(n: usize) -> String {
    match n {
        1 => "Drop 1 file into Unfiled".to_string(),
        n => format!("Drop {n} files into Unfiled"),
    }
}

/// The banner after an update installed.
pub(crate) fn installed(version: impl std::fmt::Display) -> String {
    format!("mdoc {version} is installed.")
}
/// The banner's link to the release notes.
pub(crate) const WHATS_NEW: &str = "What's new";

/// The drop zone's title with no Vault this run.
pub(crate) const DOCUMENTS_UNAVAILABLE: &str = "Documents are unavailable";
/// The drop zone's title while nothing dragged over it can be opened.
pub(crate) const CANT_BE_OPENED: &str = "These files can't be opened";
/// The drop zone's title while `n` droppable files (one or more) are
/// dragged over it.
pub(crate) fn drop_files(n: usize) -> String {
    match n {
        1 => "Drop to open".to_string(),
        n => format!("Drop {n} files"),
    }
}
/// The drop zone's button.
pub(crate) const OPEN_FILES: &str = crate::commands::table::OPEN.label;
/// The drop zone's line under the supported formats.
pub(crate) const SEVERAL_AT_ONCE: &str = "Each file opens as its own document in Unfiled";

/// Where documents stay, on macOS.
pub(crate) const THIS_MAC: &str = "this Mac";
/// Where documents stay, elsewhere.
pub(crate) const THIS_COMPUTER: &str = "this computer";
/// The local note's tooltip, on `machine`.
pub(crate) fn local_detail(machine: &str) -> String {
    format!(
        "Detection, conversion and Projects run on {machine}. mdoc goes online only \
         to check for updates and to download models you choose."
    )
}
/// The local note, as a screen reader reads it with its tooltip.
pub(crate) fn local_label(machine: &str, detail: &str) -> String {
    format!("Documents stay on {machine}. {detail}")
}
/// The local note.
pub(crate) fn local_note(machine: &str) -> String {
    format!("Documents stay on {machine}")
}

/// The quick actions.
pub(crate) const NEW_DOCUMENT: &str = crate::commands::table::NEW.label;
pub(crate) const PASTE_TEXT: &str = "Paste text";
pub(crate) const PASTE_AI_REPLY: &str = crate::commands::table::PASTE_AI_REPLY.label;

/// The Continue strip's label.
pub(crate) const CONTINUE: &str = "Continue";
/// Its label while every row needs review.
pub(crate) const CONTINUE_REVIEWING: &str = "Continue reviewing";
/// The strip's count of documents needing review beyond those shown.
pub(crate) fn need_review(n: usize) -> String {
    match n {
        1 => "1 needs review".to_string(),
        n => format!("{n} need review"),
    }
}
/// A card's place for a document in no Project.
pub(crate) const UNFILED: &str = "Unfiled";
/// A reply card's status.
pub(crate) const SAVED_REPLY: &str = "Saved reply";
/// A card as a screen reader reads it.
pub(crate) fn card_label(
    title: &str,
    format: Option<&str>,
    place: &str,
    status: &str,
    age: &str,
) -> String {
    let format = format.map_or_else(String::new, |format| format!(", {format}"));
    format!("{title}{format}, {place}, {status}, {age}")
}

/// How long ago, under an hour, a day and a week.
pub(crate) const JUST_NOW: &str = "just now";
pub(crate) fn minutes_ago(minutes: u64) -> String {
    format!("{minutes} min ago")
}
pub(crate) fn hours_ago(hours: u64) -> String {
    format!("{hours} h ago")
}
pub(crate) const YESTERDAY: &str = "yesterday";
/// A card's date, by day.
pub(crate) const TODAY: &str = "Today";
pub(crate) const YESTERDAY_DAY: &str = "Yesterday";
pub(crate) fn days_ago(days: u64) -> String {
    format!("{days} days ago")
}
/// An older date, this year and earlier (chrono's format).
pub(crate) const DATE_THIS_YEAR: &str = "%-d %b";
pub(crate) const DATE_OTHER_YEAR: &str = "%-d %b %Y";

/// The notice when Paste text finds no text.
pub(crate) const NO_TEXT_TO_PASTE: &str = "The clipboard has no text to paste.";
/// The notice when a clipboard action needs a document and none is open.
pub(crate) fn needs_a_document(action: &str) -> String {
    format!("{action} works from a pseudonymized document. Open one, or open a Project, first.")
}
/// Home's heading while the Vault is sealed with another key.
pub(crate) const VAULT_NEEDS_A_RECOVERY_KEY: &str = "Your Vault needs a recovery key";
/// The one line under it.
pub(crate) const RECOVERY_WHY: &str =
    "This computer's key is not the one your Vault was saved with.";
