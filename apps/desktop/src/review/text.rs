//! The words the pseudonymization review shows: the toolbar's scan, the
//! Replacements panel and its setup card, the replacement popup, the field
//! chooser, the view switcher and Side by side, the Inspector's tabs and
//! Share, the AI reply, the Project's names, refusals and the clipboard's
//! notices, each a constant or a function, with their counts and plurals
//! worded here.
use super::mapping::PanelFilter;
use super::refusal::Step;
use crate::i18n::{localized, phrase, t};
use crate::shelf::Readiness;
use mdoc_pii::Category;
use mdoc_session::leaving::InTextCause;
use mdoc_store::settings;
use std::fmt::Display;

// ---- The toolbar's scan -------------------------------------------------------

/// The running scan's stages, as the toolbar shows them in turn.
pub(super) const SCAN_STAGES: [&str; 4] = [
    "Reading…",
    "Analyzing…",
    "Finding names…",
    "Linking mentions…",
];

/// A scan of several windows: the one being read.
pub(super) fn finding_names_of(done: usize, windows: usize) -> String {
    format!("Finding names… {} of {windows}", done)
}

/// What a screen reader says for the scan status, which cancels it.
pub(super) fn cancel_pseudonymization(stage: impl Display) -> String {
    format!("{} Cancel pseudonymization", stage)
}

/// An edit cancelled the running scan.
pub(super) const SCAN_CANCELLED: &str =
    "The document changed, so finding names stopped. Find names again when ready.";
/// The model's setup waits for another model job.
pub(super) const ANOTHER_MODEL_JOB: &str = "Another model job is running. Retry when it finishes.";

// ---- The selection pill ---------------------------------------------------------

pub(super) const REPLACE: &str = "Replace";
pub(super) const REPLACE_WITH_ALIAS: &str = "Replace with alias";

// ---- Replace with alias from the source pane (#1562) -------------------------------

/// The list's question for several places of `wording`.
pub(super) fn source_which(wording: &str) -> String {
    crate::i18n::phrase("Replace which “{wording}”?", &[("wording", &wording)])
}
/// The list's detail: the same words may name different people.
pub(super) const SOURCE_WHICH_DETAIL: &str = "The same words can name different people. Pick one to mark only that one; the others stay as written.";
/// One place, numbered, in its words around.
pub(super) fn source_place(number: usize, around: &str) -> String {
    format!("{number}. {around}")
}
/// Mark every place.
pub(super) fn source_all(count: usize) -> String {
    crate::i18n::localized("All {n} places", &[("n", &count)], || {
        format!("All {count}")
    })
}
pub(super) const SOURCE_TEXT_CHANGED: &str = "The text changed. Select it again.";
pub(super) const SOURCE_ONLY_REFUSED: &str = "This place can't be marked alone without changing another. Choose All, or mark it in the text.";

// ---- The crash report's description of the tab ----------------------------------

pub(super) const SOURCE_ONLY: &str = "source only";
pub(super) const PDF: &str = "PDF";
pub(super) const CONVERTED: &str = "converted";
pub(super) const MARKDOWN: &str = "Markdown";
pub(super) const SOURCE_SHOWN: &str = "source shown";
pub(super) const REVIEW_TAB: &str = "Names tab";
pub(super) const SHARE_TAB: &str = "Share tab";
pub(super) const NOTES_TAB: &str = "Notes tab";
pub(super) const POPUP_OPEN: &str = "popup open";
pub(super) const BEFORE_AFTER_VIEW: &str = "before/after view";
pub(super) const FIND_OPEN: &str = "find open";

/// The tab's kind, size and zoom.
pub(super) fn crash_kind(kind: &str, bytes: usize, zoom: i32) -> String {
    format!("{kind}, {} bytes, zoom {}%", bytes, zoom)
}

/// The review's counts.
pub(super) fn crash_counts(proposed: usize, applied: usize) -> String {
    format!("{} proposed, {} applied", proposed, applied)
}

// ---- The field chooser ------------------------------------------------------------

pub(super) fn choose_a_field(count: usize) -> String {
    format!("Choose a field · {count}")
}
pub(super) const CLOSE_FIELD_CHOOSER: &str = "Close field chooser";
pub(super) const FIELD_NO_LONGER_AVAILABLE: &str = "Field no longer available";

// ---- The view switcher and Side by side ---------------------------------------------

pub(super) const TEXT: &str = crate::commands::table::SHOW_EDIT_VIEW.label;
pub(super) const READ_ONLY: &str = "Read-only";
pub(super) const PSEUDONYMIZED: &str = crate::commands::table::SHOW_PSEUDONYMIZED_VIEW.label;
pub(super) const CLOSE_REPLY: &str = "Close reply (Esc)";

// ---- The Replacements panel and its setup card --------------------------------------

/// The pseudonymization setup card's words. A profile whose model is here
/// but whose shared runtime is an earlier release's is asked for an update,
/// not a first setup.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct SetupCopy {
    pub(super) title: &'static str,
    pub(super) text: &'static str,
    /// The primary button while setup is needed and nothing failed.
    pub(super) action: &'static str,
    pub(super) note: String,
}

impl SetupCopy {
    pub(super) fn new(
        model: Option<settings::Model>,
        pending: mdoc_import::model_download::Pending,
    ) -> Self {
        let note = match model {
            Some(m) if pending.total() > 0 => format!(
                "{} · {}, once",
                crate::app::models::short_name(m),
                pending.download_label()
            ),
            Some(m) => format!(
                "{} · runs on this computer",
                crate::app::models::short_name(m)
            ),
            None => String::new(),
        };
        Self {
            title: "Set up pseudonymization",
            text: "Detects names, organizations and identifiers on this computer. Review the whole document before sharing.",
            action: "Download & scan",
            note,
        }
    }
}

pub(super) const PSEUDONYMIZE: &str = crate::commands::table::PSEUDONYMIZE.label;
pub(super) const RETRY: &str = "Retry";
pub(super) const COLLAPSE_ALL_IDENTITIES: &str = "Collapse all names";
pub(super) const EXPAND_ALL_IDENTITIES: &str = "Expand all names";

impl PanelFilter {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Proposed => "To replace",
            Self::Applied => "Replaced",
            Self::Kept => "Kept",
        }
    }
}

/// The filter button's name.
pub(super) fn show_filter(filter: &str) -> String {
    format!("Show: {}", filter)
}

/// The search field's and the alias fields' placeholders.
pub(super) const FIND_ALIAS_OR_ORIGINAL: &str = "Find a name or alias";
pub(super) const ALIAS: &str = "Alias";
pub(super) const FIND_AN_IDENTITY: &str = "Find an identity";
pub(super) const NEW_ALIAS: &str = "New alias";

/// The latest step's notice and its way back.
pub(super) fn added(original: impl Display) -> String {
    format!("Added “{}”", original)
}
pub(super) fn kept(kept: usize) -> String {
    format!("Kept {kept}")
}
pub(super) fn merged_into(wording: impl Display) -> String {
    format!("Merged into {wording}")
}
pub(super) fn applied(n: usize) -> String {
    format!("Replaced {n}")
}
pub(super) const UNDO: &str = "Undo";

pub(super) const DROP_FOR_A_NEW_ALIAS: &str = "Drop to give it a new alias";
pub(super) const NO_MATCHING_REPLACEMENTS: &str = "No matching replacements.";
pub(super) const NOTHING_FOUND: &str = "Nothing found. Select text to add it by hand.";
pub(super) const UPDATE_ALIASES: &str = "Update aliases";
pub(super) const RESCAN: &str = "↻ Find names again";
pub(super) const REVIEW_FOR_MISSED_IDENTIFIERS: &str = "Check for anything missed before sharing.";

/// The Replacements footer's summary. A running scan has no counts to give
/// yet, so it says so instead of "Nothing to replace yet" (#309). Every
/// count names its unit (#1314): places here, names on the tab and button.
pub(super) fn replacement_summary(
    scanning: bool,
    pending: usize,
    applied: usize,
    kept: usize,
    doubts: usize,
) -> String {
    if scanning {
        return "Scanning…".into();
    }
    let mut parts = Vec::new();
    if pending > 0 {
        let unit = if pending == 1 { "place" } else { "places" };
        parts.push(format!("{pending} {unit} to replace"));
    }
    match doubts {
        0 => {}
        1 => parts.push("1 possible match".into()),
        n => parts.push(format!("{n} possible matches")),
    }
    if applied > 0 {
        let unit = if applied == 1 { "place" } else { "places" };
        parts.push(format!("{applied} {unit} replaced"));
    }
    if kept > 0 {
        parts.push(format!("{kept} kept"));
    }
    if parts.is_empty() {
        "Nothing to replace yet".to_string()
    } else {
        parts.join(" · ")
    }
}

/// "2 names in 3 places", or "2 names" when each appears once (#1314).
pub(super) fn names_in_places(names: usize, places: usize) -> String {
    let unit = if names == 1 { "name" } else { "names" };
    if places == names {
        format!("{names} {unit}")
    } else {
        format!("{names} {unit} in {places} places")
    }
}

// ---- The panel's rows -------------------------------------------------------------------

/// A category's heading, as a screen reader reads it.
pub(super) fn category_heading(category: impl Display, entities: usize, mentions: usize) -> String {
    format!(
        "{}, {entities} {}, {mentions} {}",
        category,
        if entities == 1 { "name" } else { "names" },
        if mentions == 1 { "mention" } else { "mentions" },
    )
}

/// An identity's row, as a screen reader reads it.
pub(super) fn identity_row(
    original: impl Display,
    alias: impl Display,
    mentions: usize,
    applied: usize,
    kept: usize,
    expanded: bool,
) -> String {
    format!(
        "{} to {}, {} mentions, {} applied, {} kept, {}",
        original,
        alias,
        mentions,
        applied,
        kept,
        if expanded { "expanded" } else { "collapsed" }
    )
}

pub(super) fn link_to(alias: impl Display) -> String {
    format!("Link to {}", alias)
}
/// The tag of an identity whose every mention is kept.
pub(super) const KEPT_TAG: &str = "kept";
pub(super) const HIDE_MENTIONS: &str = "Hide mentions";
pub(super) const SHOW_MENTIONS: &str = "Show mentions";
pub(super) fn replace_with(original: impl Display, alias: impl Display) -> String {
    format!("Replace {} with {}", original, alias)
}
pub(super) fn original_kept(word: impl Display) -> String {
    format!("{word}: original kept")
}
pub(super) fn replace_word(word: impl Display) -> String {
    format!("Replace {word}")
}
/// A mention row's suffix when it is applied.
pub(super) const COMMA_APPLIED: &str = ", applied";
pub(super) const NOT_A_NAME: &str = "Not a name";

// ---- Merge hints and the checklist -------------------------------------------------------

pub(super) fn looks_like(wording: impl Display) -> String {
    format!("Looks like {wording}")
}
pub(super) const MERGE: &str = "Merge";
pub(super) fn merge_with(wording: impl Display) -> String {
    format!("Merge with {wording}")
}
pub(super) const COULD_NOT_PROPOSE_AGAIN: &str =
    "Couldn't propose it again; select the text to add it.";

// ---- The replacement popup ------------------------------------------------------------------

pub(super) const CANCEL_ADDITION: &str = "Cancel addition";
/// What Keep and Review again do, for a screen reader: how many places.
pub(super) fn keep_in(places: usize) -> String {
    match places {
        1 => "Keep as written here".into(),
        n => format!("Keep as written in {n} places"),
    }
}
pub(super) fn review_again_in(places: usize) -> String {
    match places {
        1 => "Review again here".into(),
        n => format!("Review again in {n} places"),
    }
}
/// Keep's tooltip, in Unfiled alone (#1429): what keeping lets leave.
pub(super) const KEEP_SHARES_AS_WRITTEN: &str =
    "This text will be included as written when sharing with AI.";
pub(super) const CORRECT_CATEGORY: &str = "Correct category for selected scope";
pub(super) const PREVIOUS_MENTION: &str = "Previous mention";
pub(super) fn previous_mention_of(alias: impl Display) -> String {
    format!("Previous mention of {alias} (←)")
}
/// The position's noun, as in "Mention 4 of 6".
pub(super) const MENTION: &str = "Mention";
pub(super) const NEXT_MENTION: &str = "Next mention";
pub(super) fn next_mention_of(alias: impl Display) -> String {
    format!("Next mention of {alias} (→)")
}
pub(super) const CLOSE_REPLACEMENT_POPUP: &str = "Close replacement popup";
pub(super) const HIDDEN_SOURCE_VALUE: &str =
    "Hidden source value · containing passage shown in document";
pub(super) const BELONGS_TO_MENU: &str = "Belongs to…";
/// The owner row's value when the identity belongs to nobody.
pub(super) const NOBODY_OWNER: &str = "nobody";
pub(super) const BELONGS_TO: &str = "Belongs to";
pub(super) const RENAME_ALIAS: &str = "Rename alias";
pub(super) fn rename_to(draft: impl Display) -> String {
    format!("Rename to \"{draft}\"")
}
pub(super) fn mentions(selected_count: usize) -> String {
    format!("{selected_count} mentions")
}
pub(super) const SAME_AS: &str = "Same as…";
/// The alias menu's row for names of other categories.
pub(super) const OTHER_CATEGORIES: &str = "Other categories";
pub(super) fn use_alias(
    alias: impl Display,
    original: impl Display,
    category: impl Display,
) -> String {
    format!("Use {alias}, {original}, {}", category)
}
pub(super) const NOBODY: &str = "Nobody";
pub(super) const ONLY_THIS_MENTION: &str = "Only this mention";
pub(super) fn all_mentions_of(mentions: usize, alias: impl Display) -> String {
    format!("All {mentions} mentions of {alias}, in every spelling")
}

// ---- The popup's and the panel's refusals -----------------------------------------------------

pub(super) const CHOOSE_EXISTING_ENTITY: &str =
    "Choose the existing entity below to use its alias.";
pub(super) const REVIEW_THE_REPLACEMENT_AGAIN: &str =
    "Document changed. Review the replacement again.";
pub(super) const REVIEW_THE_MAPPING_AGAIN: &str = "Document changed. Review the mapping again.";
pub(super) const ENTITY_NO_LONGER_AVAILABLE: &str = "Entity is no longer available.";
pub(super) const CANDIDATE_CHANGED: &str = "Candidate changed. Review it again.";
pub(super) const IDENTITY_NO_LONGER_AVAILABLE: &str = "Identity is no longer available.";
pub(super) const REPLACEMENT_NO_LONGER_AVAILABLE: &str = "Replacement is no longer available.";
pub(super) const REPLACEMENT_CHANGED: &str = "Replacement changed. Review it again.";
pub(super) const CANDIDATES_OVERLAP: &str = "Candidates overlap. Review them again.";
/// Decision 27: another name holds the alias, or held it before. No "Use
/// it anyway": the user chooses another alias.
pub(super) fn alias_held(alias: impl Display) -> String {
    phrase(
        "{alias} is another name's alias, given to it or used before. Choose another alias.",
        &[("alias", &alias)],
    )
}
/// The core's refusal of an alias another identity has, in Decision 27's
/// words; any other refusal as it is.
pub(super) fn held_or(error: String, alias: &str) -> String {
    match error.starts_with("That alias belongs to another identity") {
        true => alias_held(alias),
        false => error,
    }
}

/// Why a mapping change was refused.
pub(super) fn mapping_refused(error: mdoc_session::review::MappingError) -> String {
    use mdoc_session::review::MappingError as E;
    match error {
        E::EntityGone => ENTITY_NO_LONGER_AVAILABLE.into(),
        E::OnlyAsked => mdoc_session::review::ONLY_ASKED.into(),
        E::IdentityGone => IDENTITY_NO_LONGER_AVAILABLE.into(),
        E::CandidateChanged => CANDIDATE_CHANGED.into(),
        E::ReplacementChanged => REPLACEMENT_CHANGED.into(),
        E::ReplacementGone => REPLACEMENT_NO_LONGER_AVAILABLE.into(),
        E::AliasHeld(alias) => alias_held(alias),
        E::Alias { alias, why } => held_or(why, &alias),
        E::Refused(why) => why,
    }
}

// ---- The Inspector's tabs and Share ------------------------------------------------------------

/// The Review tab's label: how many names still wait for a decision, none
/// once every one is decided.
pub(super) fn review_tab_label(pending: usize) -> String {
    match pending {
        0 => "Names".to_string(),
        n => format!("Names · {n}"),
    }
}

pub(super) const SHARE: &str = "Share";
pub(super) const NOTES: &str = "Notes";
pub(super) const INSPECTOR: &str = "Inspector";
pub(super) const SEND_TO_AN_AI: &str = "Send to an AI";
pub(super) const ADDS_A_SHORT_NOTE: &str =
    "Adds a short note asking the AI to keep every alias exactly as written.";
pub(super) const PROJECT: &str = "Project";
pub(super) fn open_project(name: impl Display) -> String {
    format!("Open Project {}", name)
}
pub(super) const KEPT_WITH_THE_DOCUMENT: &str =
    "Kept with the document, encrypted on this computer.";
pub(super) const UNFILED_NAMES_KEPT: &str = "Unfiled. Its names are kept with it, encrypted on this computer; in a Project, its documents share them.";
pub(super) const MOVE_TO_PROJECT: &str = crate::commands::table::MOVE_TO_PROJECT.label;
pub(super) const MOVE_TO_NEW_PROJECT: &str = crate::commands::table::MOVE_TO_NEW_PROJECT.label;
/// Share's copy button when names are left: it counts names.
pub(super) fn replace_names_and_copy(names: usize) -> String {
    let unit = if names == 1 { "name" } else { "names" };
    format!("Replace {names} {unit} and copy")
}
pub(super) const COPY_FOR_AI: &str = crate::commands::table::COPY_FOR_AI.label;

/// The Share status while only possible matches are left to decide.
pub(super) fn decide_first(names: usize) -> String {
    let it = if names == 1 { "it" } else { "them" };
    format!(
        "{} — review {it} first.",
        crate::document::text::still_to_decide(names)
    )
}

/// The Share status for `pending` proposals, `applied` replacements, `kept`
/// mentions and `left` known names still in the text as written. It counts
/// `names`, the Review tab's unit: those still to replace while any is,
/// then those replaced (#1314). Unless `scanned`, names may be left
/// unfound (#1821).
pub(super) fn share_status(
    names: usize,
    pending: usize,
    applied: usize,
    kept: usize,
    left: usize,
    scanned: bool,
) -> String {
    let unit = if names == 1 { "name" } else { "names" };
    if pending > 0 {
        let them = if names == 1 { "it" } else { "them" };
        return format!(
            "{} still to replace — replace {them} first.",
            names_in_places(names, pending)
        );
    }
    if applied == 0 {
        return "Nothing is replaced yet.".to_string();
    }
    let applied = format!("{names} {unit}");
    let kept = if kept > 0 {
        format!(" · {kept} kept")
    } else {
        String::new()
    };
    let unchecked = if scanned {
        ""
    } else {
        " This document hasn't been checked for other names."
    };
    match left {
        0 if scanned => format!(
            "{applied} replaced{kept}. Copy for AI uses the aliases; Text shows the real names so you can read."
        ),
        0 => format!("{applied} replaced{kept}.{unchecked}"),
        1 => format!("{applied} replaced{kept}. 1 name not replaced.{unchecked}"),
        n => format!("{applied} replaced{kept}. {n} names not replaced.{unchecked}"),
    }
}

/// The replacement tip: an applied identity's suffix, and how to edit it.
/// A name's state, as its tip and its card say it.
pub(super) const NEEDS_REVIEW: &str = "Needs review";
pub(super) const KEPT_AS_WRITTEN: &str = "Kept as written";
pub(super) const REPLACED: &str = "Replaced";
/// The card's alias row: what the alias is while a proposal, and once it
/// is what AI sees; a kept name's is its own wording.
pub(super) const SUGGESTED: &str = "Suggested";
pub(super) const FOR_AI: &str = "For AI";
pub(super) const VISIBLE_IN_AI_COPY: &str = "Visible in the AI copy";
/// A Keep that reaches several places asks first, on the card and in the
/// list.
pub(super) fn keep_everywhere(places: usize) -> String {
    match places {
        2 => "The AI copy will show this name in both places.".into(),
        _ => format!("The AI copy will show this name in all {places} places."),
    }
}
/// The question's Keep, saying how far it reaches.
pub(super) fn keep_all(places: usize) -> String {
    match places {
        2 => "Keep both".into(),
        _ => format!("Keep all {places}"),
    }
}
pub(super) fn same_as_name(name: impl Display) -> String {
    format!("Same as {name}")
}
/// "2 of 9": where the card's mention is among its name's.
pub(super) fn place_of(at: usize, of: usize) -> String {
    format!("{at} of {of}")
}
pub(super) fn replaced_with(alias: impl Display) -> String {
    format!("Replaced with {alias}")
}

// ---- The AI reply ------------------------------------------------------------------------------

pub(super) const AI_REPLY_HEADING: &str = "PASTE AI REPLY";
pub(super) const AI_REPLY: &str = "AI reply";
pub(super) const NOTHING_CAN_BE_RESTORED: &str =
    "No aliases are applied, so nothing can be restored.";
pub(super) const PASTE_THE_AIS_ANSWER: &str =
    "Paste the AI's answer: the real names come back here at once.";
pub(super) const COPY_REPLY: &str = "Copy reply";
pub(super) const OPEN_REPLY: &str = "Open reply";
pub(super) const NEXT_UNRECOGNIZED: &str = "Next unrecognized";
pub(super) const SAVED_REPLIES_HEADING: &str = "SAVED REPLIES";
pub(super) const PASTE_THE_AIS_REPLY: &str = "Paste the AI's reply here";

/// "N values restored · M unrecognized".
pub(super) fn reply_summary(restored: usize, unresolved: usize) -> String {
    format!(
        "{restored} {} restored · {unresolved} unrecognized",
        if restored == 1 { "value" } else { "values" }
    )
}

// ---- The Project's names ------------------------------------------------------------------------

pub(super) const DOCUMENT_CHANGED_TRY_AGAIN: &str = "The document changed. Try again.";
pub(super) fn could_not_follow(error: impl Display) -> String {
    phrase(
        "Could not follow a change to the Project: {error}",
        &[("error", &error)],
    )
}
/// The names section's toggle when the Project has no name to list.
pub(super) fn add_a_name_to(chevron: &str, project: impl Display) -> String {
    format!("{} Add a name to “{}”", chevron, project)
}
/// The names section's toggle: the Project's names this document lacks.
pub(super) fn in_project_not_here(chevron: &str, project: impl Display, absent: usize) -> String {
    format!(
        "{} In “{}”, not in this document ({})",
        chevron, project, absent
    )
}
pub(super) const ADD_A_NAME_TO_THE_PROJECT: &str = "Add a name to the Project…";
/// A Project's name no document of it refers to (Decision 34).
pub(super) const UNUSED: &str = "Unused";

// ---- Refusals ---------------------------------------------------------------------------------

impl Step {
    /// The button's label, the count shown before the click.
    pub(crate) fn label(self) -> String {
        match self {
            Self::ReplaceAndCopy(n) => {
                crate::i18n::localized("Replace {n} names and copy", &[("n", &n)], || {
                    format!("Replace {n} and copy")
                })
            }
            Self::Review => crate::i18n::t("Review").into(),
            Self::FindNames => crate::i18n::t("Find names").into(),
        }
    }
}

/// `in_project`: the document is in a Project, whose other documents may
/// have added the names it still writes out.
pub(crate) fn reason(
    readiness: Readiness,
    scanned: bool,
    failed: bool,
    in_project: bool,
) -> String {
    // Translated counts use a single label with a number, including for one.
    let english = crate::i18n::Language::active() == Default::default();
    match readiness {
        Readiness::LeftToReview(1) if english => "1 proposal is left to review.".into(),
        Readiness::LeftToReview(n) => phrase("{n} proposals are left to review.", &[("n", &n)]),
        Readiness::NamesNotReplaced(1) if english && in_project => {
            "1 known name is still written out in the text. \
             It may be a name another document added to the Project."
                .into()
        }
        Readiness::NamesNotReplaced(1) if english => {
            "1 known name is still written out in the text.".into()
        }
        Readiness::NamesNotReplaced(n) if in_project => phrase(
            "{n} known names are still written out in the text. They may be names another \
             document added to the Project.",
            &[("n", &n)],
        ),
        Readiness::NamesNotReplaced(n) => phrase(
            "{n} known names are still written out in the text.",
            &[("n", &n)],
        ),
        Readiness::ChangedSinceReview => t("The text changed since its review.").into(),
        Readiness::NotReviewed if scanned => t("It hasn't been reviewed.").into(),
        Readiness::NotReviewed => t("Its names haven't been found yet.").into(),
        Readiness::Checking if failed => {
            t("Its last change could not be saved, so its names can't be checked.").into()
        }
        Readiness::Checking => t("mdoc is still checking its names. Try again in a moment.").into(),
        Readiness::Ready => t("Try again in a moment.").into(),
    }
}

pub(super) const EXCLUDED_FROM_AI: &str = "This document is excluded from AI.";
/// Copy for AI withheld because its exit could not be recorded (#1776).
pub(super) const HANDOFF_UNRECORDED: &str =
    "mdoc could not save a record of this copy, so nothing was copied. Try again.";
pub(super) const NO_NAMES_REPLACED: &str = "No names in this document are replaced.";
/// Copy for AI refused for a known name written out that the review shows
/// nothing of: opened again, it proposes the name (#1961).
pub(super) const REOPEN_TO_REVIEW: &str = "A name its Project knows is still written out. \
     Close and reopen the document to review it.";

/// Copy for AI refused for `wording`, a known name, left with only `alias`
/// replaced inside it (#1961): Review again takes the replacement back,
/// and a mark over the whole wording hides all of it.
pub(super) fn partly_hidden(wording: &str, alias: &str) -> String {
    phrase(
        "“{wording}” is only partly hidden. Choose Review again on {alias}, then select all \
         of it and replace it.",
        &[("wording", &wording), ("alias", &alias)],
    )
}

/// Copy for AI refused for an alias that spells a known name, which the text
/// would send written out (#2016).
pub(super) fn alias_is_a_name(alias: &str) -> String {
    phrase(
        "The alias “{alias}” is also a name mdoc knows. Choose another alias for it.",
        &[("alias", &alias)],
    )
}

/// Copy for AI refused for `wording`, a known name where no alias can stand,
/// and what to change in the text (#2024).
pub(super) fn change_in_text(wording: &str, cause: InTextCause) -> String {
    let key = match cause {
        InTextCause::Formatting => {
            "“{wording}” can't be replaced, because bold or other formatting starts or ends \
             inside it. Remove that formatting, or change the words."
        }
        InTextCause::Link => {
            "“{wording}” can't be replaced, because a link starts or ends inside it. Remove \
             the link, or change the words."
        }
        InTextCause::FootnoteLabel => {
            "“{wording}” is in a footnote label, where mdoc can't replace it. Rename the footnote."
        }
        InTextCause::RunsOn => {
            "“{wording}” can't be replaced, because a letter or digit comes right after it. Put a \
             space after it."
        }
        InTextCause::Other => {
            "“{wording}” is a name mdoc knows. Mark it by hand, or change it in the text."
        }
    };
    phrase(key, &[("wording", &wording)])
}

/// A selection's copy that replaces its proposals first.
pub(super) fn replace_and_copy_selection(proposals: usize) -> String {
    crate::i18n::phrase("Replace {n} and Copy", &[("n", &proposals)])
}

// ---- The clipboard ------------------------------------------------------------------------------

pub(super) const NO_NAMES_TO_REPLACE: &str =
    "This tab has no names to replace yet. Find names in a document or open a Project first.";
pub(super) const NO_NAMES_TO_RESTORE: &str =
    "This tab has no names to restore yet. Find names in a document or open a Project first.";
pub(super) const CLIPBOARD_HAS_NO_TEXT: &str = "The clipboard has no text.";
/// Where the names come from when the tab has no Project.
pub(super) const THIS_DOCUMENT: &str = "this document";

/// Pseudonymize Clipboard's notice: `count` names replaced from `source`.
pub(super) fn pseudonymized_clipboard(count: usize, source: &str) -> String {
    if crate::i18n::Language::active() != Default::default() {
        return if count == 0 {
            crate::i18n::phrase(
                "No names from {source} were found in the clipboard. It is unchanged.",
                &[("source", &source)],
            )
        } else {
            crate::i18n::phrase(
                "Clipboard · {source} · Names replaced: {n}. Unknown names were left unchanged. Check before pasting.",
                &[("source", &source), ("n", &count)],
            )
        };
    }
    match count {
        0 => format!("No names from {source} were found in the clipboard. It is unchanged."),
        n => format!(
            "Replaced {n} {} from {source} in the clipboard. Names mdoc doesn't know yet \
             were not replaced; check before pasting.",
            if n == 1 { "name" } else { "names" }
        ),
    }
}

/// Pseudonymize Clipboard refused (#1955 Q3): `left` names mdoc knows from
/// `source` would stay written out where no replacement covers them, as a
/// lone part of a name.
pub(super) fn clipboard_left_names(left: usize, source: &str) -> String {
    localized(
        "Names from {source} would remain visible in the clipboard as parts of names: {left}. Nothing was replaced.",
        &[("source", &source), ("left", &left)],
        || {
            format!(
                "{left} {} from {source} would stay written out in the clipboard, as part of a \
                 name. Nothing was replaced; the clipboard is unchanged.",
                if left == 1 { "name" } else { "names" }
            )
        },
    )
}
/// Pseudonymize Clipboard could not record what it would send.
pub(super) const CLIPBOARD_NOT_RECORDED: &str =
    "mdoc couldn't record the names this would send, so the clipboard is unchanged. Try again.";

/// Restore Clipboard's notice: names restored and aliases left unrecognized.
pub(super) fn restored_clipboard(restored: usize, unrecognised: usize, source: &str) -> String {
    if crate::i18n::Language::active() != Default::default() {
        let key = match (restored, unrecognised) {
            (0, 0) => "No aliases from {source} were found in the clipboard. It is unchanged.",
            (_, 0) => "Clipboard · {source} · Names restored: {n}",
            _ => {
                "Clipboard · {source} · Names restored: {n}. Unrecognized aliases left unchanged: {m}."
            }
        };
        return crate::i18n::phrase(
            key,
            &[("source", &source), ("n", &restored), ("m", &unrecognised)],
        );
    }
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    match (restored, unrecognised) {
        (0, 0) => {
            format!("No aliases from {source} were found in the clipboard. It is unchanged.")
        }
        (n, 0) => format!(
            "Restored {} from {source} in the clipboard.",
            plural(n, "name", "names")
        ),
        (n, m) => format!(
            "Restored {} from {source} in the clipboard; {} unrecognized, left as is.",
            plural(n, "name", "names"),
            plural(m, "alias", "aliases")
        ),
    }
}

/// Paste AI Response's name, for the refusal below.
pub(super) const RESTORING_AN_AI_REPLY: &str = "Restoring an AI reply";
pub(super) const CLIPBOARD_HAS_NO_REPLY: &str =
    "The clipboard has no text. Copy the AI's reply first.";
/// Why `action` can't restore: the tab has no aliases.
pub(super) fn needs_aliases(action: &str) -> String {
    let action = crate::i18n::translation(action).unwrap_or(action);
    crate::i18n::phrase(
        "{action} needs a document whose names were replaced with aliases. Replace the names, copy the text for the AI, then paste its reply here.",
        &[("action", &action)],
    )
}

/// A new document's review whose names couldn't join its table in the
/// Vault: its review isn't written until they do.
pub(crate) fn names_not_in_vault(error: impl Display) -> String {
    crate::i18n::phrase(
        "Its names could not be saved: {error}",
        &[("error", &crate::i18n::message(error.to_string()))],
    )
}
pub(crate) const ALIASES_CHANGED: &str = "its aliases changed on joining the Vault";
pub(crate) const NAMES_IN_MEMORY: &str = "they are not in the Vault yet";
pub(crate) const REVIEW_DID_NOT_OPEN: &str =
    "its saved review did not open, and only it records what its aliases stand for";

// ---- The name card ------------------------------------------------------------------------------

/// A kept name's consequence, said where the choice is made.
pub(super) fn kept_as_written(original: &str) -> String {
    format!(
        "“{}” will appear unchanged in the AI copy.",
        short_name(original)
    )
}
/// Keep: the card's buttons never carry the name, which the card's title
/// already shows.
pub(super) const KEEP_AS_WRITTEN: &str = "Keep as written";
/// Back to Needs review, from Replaced or Kept.
pub(super) const REVIEW_AGAIN: &str = "Review again";
/// The restored reply's label over its text.
pub(super) const RESTORED_AI_REPLY: &str = "Restored AI reply";

/// A name short enough for a button: its first 20 characters and "…".
fn short_name(original: &str) -> String {
    let mut chars = original.chars();
    let head: String = chars.by_ref().take(20).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}
pub(super) const ONLY_HERE: &str = "Only here";
pub(super) const WHERE_TO_REPLACE: &str = "Where to replace";
/// The card's primary: how many places it replaces, never a bare count.
pub(super) fn replace_in(places: usize) -> String {
    match places {
        1 => "Replace here".into(),
        n => format!("Replace in {n} places"),
    }
}
pub(super) fn undo_replacement_in(places: usize) -> String {
    match places {
        1 => "Undo replacement here".into(),
        n => format!("Undo replacement in {n} places"),
    }
}
pub(super) fn all_places(places: usize) -> String {
    format!("All {places} places")
}

/// A group heading in the Inspector: what the rows under it are, in plain
/// words.
pub(super) fn category_group(category: Category) -> &'static str {
    match category {
        Category::Person => "People",
        Category::Organization => "Organizations",
        Category::Email => "Email addresses",
        Category::Url => "Web addresses",
        Category::Phone => "Phone numbers",
        Category::Address => "Addresses",
        Category::Identity => "Identity numbers",
        Category::Tax => "Tax identifiers",
        Category::Bank => "Bank details",
        Category::CaseNumber => "Case numbers",
        Category::Date => "Dates",
        Category::Other => "Other",
    }
}

// ---- An uncertain mention's card (#1880) ----------------------------------

/// The question an uncertain mention's card asks.
pub(super) fn same_person_as(name: &str, known: &str) -> String {
    format!("Is {name} the same person as {known}?")
}
pub(super) const SAME_PERSON: &str = "Same person";
pub(super) const NO_LONGER_IN_DOUBT: &str = "This place changed. Open it again to decide.";
pub(super) const DIFFERENT_PERSON: &str = "Different person";
/// What Same person does: the whole name joins the known person.
pub(super) fn becomes_alias(name: &str, alias: &str) -> String {
    format!("“{name}” becomes {alias} too")
}
/// What Different person does.
pub(super) fn gets_own_alias(name: &str) -> String {
    format!("“{name}” gets an alias of its own")
}
/// A name's card, when some of its places may be someone else.
/// A doubt's row in the panel, and what a screen reader says for it.
pub(super) const POSSIBLE_MATCH_ROW: &str = "Possible match · Review →";
pub(super) fn possible_match_of(word: &str) -> String {
    format!("{word}: possible match, review on its card")
}

pub(super) fn possible_matches(n: usize) -> String {
    match n {
        1 => "1 possible match · Review →".into(),
        n => format!("{n} possible matches · Review →"),
    }
}
