//! The words the pseudonymization review shows: the toolbar's scan, the
//! Replacements panel and its setup card, the replacement popup, the field
//! chooser, the view switcher and Side by side, the Inspector's tabs and
//! Replies, the AI reply, the Project's names, refusals and the clipboard's
//! notices, each a constant or a function, with their counts and plurals
//! worded here.
use super::mapping::{Leaves, PanelFilter};
use super::refusal::Step;
use crate::i18n::{localized, phrase, t};
use mdoc_editor::on_one_line;
use mdoc_pii::{Category, wordings::InTextCause};
use mdoc_session::open::NotReady;
use mdoc_store::settings;
use mdoc_vault::{ObjectKind, VaultError};
use std::fmt::Display;

// ---- The toolbar's scan -------------------------------------------------------

pub(super) const FINDING_NAMES: &str = "Finding names…";

/// The running scan's stages, as the toolbar shows them in turn.
pub(super) const SCAN_STAGES: [&str; 4] =
    ["Reading…", "Analyzing…", FINDING_NAMES, "Linking mentions…"];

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

// ---- The crash report's description of the tab ----------------------------------

pub(super) const SOURCE_ONLY: &str = "source only";
pub(super) const PDF: &str = "PDF";
pub(super) const CONVERTED: &str = "converted";
pub(super) const MARKDOWN: &str = "Markdown";
pub(super) const SOURCE_SHOWN: &str = "source shown";
pub(super) const REVIEW_TAB: &str = "Review tab";
pub(super) const SHARE_TAB: &str = "Replies tab";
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
/// The toast after a merge, of the words of both; of the aliases where the
/// words are the same.
pub(crate) fn now_is(words: [&str; 2], aliases: [&str; 2]) -> String {
    let [from, into] = if words[0] == words[1] { aliases } else { words };
    let english = || format!("{from} is now {into}");
    crate::i18n::localized(
        "{from} is now {into}",
        &[("from", &from), ("into", &into)],
        english,
    )
}
/// The same where it counts for the documents that `papers` names.
pub(crate) fn now_is_in(name: &str, whom: &str, papers: &str) -> String {
    let values: &[(&str, &dyn Display)] = &[("from", &name), ("into", &whom), ("papers", &papers)];
    crate::i18n::phrase("{from} is now {into} in {papers}", values)
}
/// The toast after "Same as…" for these places alone.
pub(crate) fn is_in_places(name: &str, whom: &str, places: usize) -> String {
    let values: &[(&str, &dyn Display)] = &[("from", &name), ("into", &whom), ("n", &places)];
    crate::i18n::phrase(
        match places {
            1 => "{from} is now {into} in this place",
            _ => "{from} is now {into} in these {n} places",
        },
        values,
    )
}
/// What the answer that a name is nobody else's did.
pub(crate) fn on_its_own(name: &str) -> String {
    crate::i18n::phrase("“{name}” stays on its own", &[("name", &name)])
}
/// The same where it counts for the documents that `papers` names.
pub(crate) fn on_its_own_in(name: &str, papers: &str) -> String {
    let values: &[(&str, &dyn Display)] = &[("name", &name), ("papers", &papers)];
    crate::i18n::phrase("“{name}” stays on its own in {papers}", values)
}
/// "Rent arrears + 2": the first of `documents`, by its title, and how many
/// more.
pub(crate) fn papers(title: &str, documents: usize) -> String {
    // About what a line of the names list has room for.
    const MOST: usize = 24;
    let short: String = title.chars().take(MOST).collect();
    let title = match short.len() < title.len() {
        true => format!("{}…", short.trim_end()),
        false => short,
    };
    match documents {
        0 | 1 => title,
        n => format!("{title} + {}", n - 1),
    }
}
/// How far an answer goes where two people have the name.
pub(crate) fn counts_for(documents: usize) -> String {
    match documents {
        0 | 1 => t("Your answer counts for this document. mdoc may ask again in a new one.").into(),
        n => crate::i18n::phrase(
            "Your answer counts for these {n} documents. mdoc may ask again in a new one.",
            &[("n", &n)],
        ),
    }
}
/// The names that may be somebody else, over the categories.
pub(crate) const MAY_BE_THE_SAME: &str = "May be the same";
pub(crate) fn may_be(name: &str) -> String {
    crate::i18n::phrase("May be {name}", &[("name", &name)])
}
/// How many names of `category` one may be.
pub(crate) fn so_many_fit(count: usize, category: Category) -> String {
    match category {
        Category::Person => crate::i18n::phrase("{n} people fit", &[("n", &count)]),
        _ => crate::i18n::phrase("{n} names fit", &[("n", &count)]),
    }
}
pub(crate) const COMPARE: &str = "Compare";
pub(crate) fn both_will_use(alias: &str) -> String {
    crate::i18n::phrase(
        "If they are the same, both use {alias} throughout this Project.",
        &[("alias", &alias)],
    )
}
pub(crate) const ONE_ALIAS_FOR_BOTH: &str =
    "If it is one of them, both names use one alias throughout this Project.";
/// The answer that two names of `category` are one.
pub(crate) fn same_one(category: Category) -> &'static str {
    match category {
        Category::Person => "Same person",
        Category::Organization => "Same organization",
        Category::Address => "Same address",
        _ => "The same",
    }
}
pub(crate) const NOT_THE_SAME: &str = "Not the same";
pub(crate) const NONE_OF_THEM: &str = "None of them";
/// The same for a document in no Project.
pub(super) fn both_will_use_here(alias: &str) -> String {
    crate::i18n::phrase(
        "If they are the same, both use {alias} in this document.",
        &[("alias", &alias)],
    )
}

/// Of Same person, where the name still waits for Replace.
pub(super) fn replaced_too(same: &str) -> String {
    crate::i18n::phrase("“{same}” also replaces the name here.", &[("same", &same)])
}
/// The same where the answer is for this document alone: both thoughts in one.
pub(super) fn replaces_both(same: &str) -> String {
    crate::i18n::phrase(
        "“{same}” replaces both names in this document with one alias.",
        &[("same", &same)],
    )
}
/// The same where the other one is known already.
pub(super) fn replaces_this(same: &str) -> String {
    crate::i18n::phrase(
        "“{same}” replaces this name here with the other name’s alias.",
        &[("same", &same)],
    )
}
pub(super) const ONE_ALIAS_FOR_BOTH_HERE: &str =
    "If it is one of them, both names use one alias in this document.";
pub(super) const COMPARE_ON_NAMES_PAGE: &str = "Compare on the Names page";
pub(super) fn applied(n: usize) -> String {
    format!("Replaced {n}")
}
pub(super) const UNDO: &str = "Undo";

pub(super) const DROP_FOR_A_NEW_ALIAS: &str = "Drop to give it a new alias";
pub(super) const NO_MATCHING_REPLACEMENTS: &str = "No matching replacements.";
pub(super) const NOTHING_FOUND: &str = "Nothing found. Select text to add it by hand.";
pub(super) const RESCAN: &str = "↻ Find names again";
pub(super) const REVIEW_FOR_MISSED_IDENTIFIERS: &str = "Check for anything missed before sharing.";

/// Each status counts just its own items and places.
pub(super) fn replacement_summary(
    scanning: bool,
    pending: (usize, usize),
    applied: (Option<usize>, usize),
    kept: usize,
) -> String {
    if scanning {
        return t("Scanning…").into();
    }
    let count = |(items, places): (usize, usize), done: bool| {
        let key = if done {
            "Replaced {items} items in {places} places"
        } else {
            "{items} items in {places} places to replace"
        };
        localized(key, &[("items", &items), ("places", &places)], || {
            let item = if items == 1 { "item" } else { "items" };
            let place = if places == 1 { "place" } else { "places" };
            let count = format!("{items} {item} in {places} {place}");
            if done {
                format!("Replaced {count}")
            } else {
                format!("{count} to replace")
            }
        })
    };
    let mut parts = Vec::new();
    if pending.1 > 0 {
        parts.push(count(pending, false));
    }
    if applied.1 > 0 {
        parts.push(match applied {
            (Some(items), places) => count((items, places), true),
            (None, places) => localized("{n} places replaced", &[("n", &places)], || {
                crate::document::text::places_replaced(places)
            }),
        });
    }
    if kept > 0 {
        parts.push(phrase("{n} kept", &[("n", &kept)]));
    }
    if parts.is_empty() {
        t("Nothing to replace yet").into()
    } else {
        parts.join(" · ")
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
pub(crate) fn rename_label(alias: &str) -> String {
    crate::i18n::localized(r#"Rename to "{draft}""#, &[("draft", &alias)], || {
        format!("Rename to \"{alias}\"")
    })
}
pub(super) fn mentions(selected_count: usize) -> String {
    match selected_count {
        1 => "1 mention".into(),
        n => format!("{n} mentions"),
    }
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

// ---- The Inspector's tabs and Replies ------------------------------------------------------------

/// The Review tab's label: how many names still wait for a decision, none
/// once every one is decided.
pub(super) fn review_tab_label(pending: usize) -> String {
    // The tab is a noun. The Review action remains a verb.
    let tab = crate::i18n::translation(REVIEW_TAB).unwrap_or("Review");
    match pending {
        0 => tab.to_string(),
        n => format!("{tab} · {n}"),
    }
}

pub(super) const NOTES: &str = "Notes";
pub(super) const INSPECTOR: &str = "Inspector";
pub(super) fn open_project(name: impl Display) -> String {
    format!("Open Project {}", name)
}
pub(super) fn not_replaced(names: usize) -> String {
    match names {
        1 => "1 name is still written out in the document.".into(),
        n => format!("{n} names are still written out in the document."),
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
fn keep_everywhere(places: usize) -> String {
    match places {
        2 => "The AI copy will show this name in both places.".into(),
        _ => format!("The AI copy will show this name in all {places} places."),
    }
}
/// The question before a Keep of `words` in several places. Other words of the
/// same name stay replaced.
pub(super) fn keep_question(words: &str, leaves: Leaves) -> String {
    let places = leaves.places;
    let words = short_name(words);
    match (leaves.fewer, places) {
        (true, 1) => phrase("AI will see “{words}” in 1 place.", &[("words", &words)]),
        (true, _) => phrase(
            "AI will see “{words}” in {n} places.",
            &[("words", &words), ("n", &places)],
        ),
        (false, _) => localized(
            "The AI copy will show this name in all {n} places.",
            &[("n", &places)],
            || keep_everywhere(places),
        ),
    }
}
/// The card's Keep. Where it changes fewer places than were chosen it says how
/// many, in few words: Replace stands beside it.
pub(super) fn keep_label(leaves: Leaves) -> String {
    match (leaves.fewer, leaves.places) {
        (false, _) => t(KEEP_AS_WRITTEN).to_owned(),
        (true, 1) => t("Keep as written · 1 place").to_owned(),
        (true, n) => phrase("Keep as written · {n} places", &[("n", &n)]),
    }
}
/// The question's Keep, saying how far it reaches.
pub(super) fn keep_answer(leaves: Leaves) -> String {
    let places = leaves.places;
    match (leaves.fewer, places) {
        (true, _) => keep_label(leaves),
        (_, 2) => localized("Keep all {n}", &[("n", &places)], || "Keep both".into()),
        _ => phrase("Keep all {n}", &[("n", &places)]),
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

pub(super) const UNCHECKED_DOCUMENT: &str = "This document hasn't been checked for other names.";
pub(super) const FIND_NAMES_FIRST: &str =
    "Start with Find names. Replace names with aliases to restore them in a reply.";
pub(super) const CHOOSE_NAMES: &str =
    "Choose which names to replace with aliases, so a reply can restore them.";
pub(super) const NO_REPLY_ALIASES: &str =
    "There are no aliases to restore. Mark any missed names in the document.";
pub(super) const PASTE_THE_AIS_ANSWER: &str = "Names are restored as you paste.";
pub(super) const SAVED_REPLIES_HEADING: &str = "Saved replies";

// ---- The Project's names ------------------------------------------------------------------------

pub(super) const DOCUMENT_CHANGED_TRY_AGAIN: &str = "The document changed. Try again.";
pub(super) const CHANGED_ELSEWHERE: &str =
    "The document changed in another window, so nothing was done. Check it and try again.";
pub(super) const NOT_IN_VAULT: &str =
    "This document isn't in mdoc yet, so its names can't get aliases.";
pub(crate) const NO_LABEL: &str = "Write the alias in Latin letters.";
pub(crate) const KNOWN_WORD: &str = "That is a word of a name mdoc knows. Choose another one.";
pub(super) const NOT_TWO_ALIKE: &str = "Only names of the same category can be one.";
pub(super) const NO_NUMBER: &str = "mdoc has no number left for a new alias.";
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
/// A Project's name no document of it refers to.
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

/// Why a document may not leave for an AI. `title`: of the document that doesn't
/// open.
pub(crate) fn not_ready(why: &NotReady, title: Option<&str>) -> String {
    // Translated counts use a single label with a number, including for one.
    let english = crate::i18n::Language::active() == Default::default();
    match why {
        NotReady::NotScanned => t("Its names haven't been found yet.").into(),
        NotReady::Undecided {
            names: 1,
            proposals: 0,
        } if english => "1 name is left to decide.".into(),
        NotReady::Undecided {
            names,
            proposals: 0,
        } => phrase("{n} names are left to decide.", &[("n", names)]),
        NotReady::Undecided { proposals: 1, .. } if english => {
            "1 proposal is left to review.".into()
        }
        NotReady::Undecided { proposals, .. } => {
            phrase("{n} proposals are left to review.", &[("n", proposals)])
        }
        NotReady::ChangeInText { wording, cause } => change_in_text(&on_one_line(wording), *cause),
        NotReady::Kept { wording } => phrase(
            "“{wording}” was kept. A document in a Project leaves only with its names replaced.",
            &[("wording", &on_one_line(wording))],
        ),
        NotReady::AliasIsAName { alias } => alias_is_a_name(alias),
        NotReady::NameLost => {
            t("One of this document's names can't be read, so its text can't be checked.").into()
        }
        NotReady::ExcludedFromAi => t(EXCLUDED_FROM_AI).into(),
        NotReady::Unreadable { .. } => match title {
            Some(title) => phrase(
                "mdoc can't open “{title}”, so nobody knows which names are in it. Nothing leaves \
                 this Project until that document opens again.",
                &[("title", &title)],
            ),
            None => t(
                "mdoc can't open a document and doesn't know which Project it belongs to, so \
                 nobody knows which names are in it. Nothing leaves a Project for an AI until that \
                 document opens again. Your own copies still work.",
            )
            .into(),
        },
    }
}
pub(super) const STILL_CHECKING: &str = "mdoc is still checking its names. Try again in a moment.";

pub(super) const EXCLUDED_FROM_AI: &str = "This document is excluded from AI.";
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

/// Why a clipboard command changed nothing (#1955 Q3): `left` names mdoc knows from
/// `source` would stay written out where no replacement covers them, as a
/// lone part of a name.
pub(super) fn clipboard_refused(
    error: &VaultError,
    source: &str,
    title_of: impl Fn(&str) -> Option<String>,
) -> String {
    match error {
        VaultError::Refused(_) => phrase(
            "A name from {source} would stay visible in the clipboard. Nothing was replaced; the \
             clipboard is unchanged.",
            &[("source", &source)],
        ),
        VaultError::Damaged {
            kind: ObjectKind::Document,
            id,
        } => not_ready(
            &NotReady::Unreadable { id: id.clone() },
            title_of(id).as_deref(),
        ),
        _ => t(CLIPBOARD_NOT_RECORDED).into(),
    }
}
/// Replace Known Names in Clipboard could not record what it would send.
const CLIPBOARD_NOT_RECORDED: &str =
    "mdoc couldn't read or record its names, so the clipboard is unchanged. Try again.";

/// Restore Clipboard's notice: names restored and aliases left unrecognized.
pub(super) fn restored_clipboard(restored: usize, unrecognised: usize, source: &str) -> String {
    if crate::i18n::Language::active() != Default::default() {
        let key = match (restored, unrecognised) {
            (0, 0) => "No aliases from {source} were found in the clipboard. It is unchanged.",
            (_, 0) => "Clipboard · {source} · Names restored: {n}",
            (0, _) => {
                "Clipboard · {source} · No names restored. Unrecognized aliases left unchanged: {m}."
            }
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
        (0, m) => format!(
            "No names from {source} were restored: {} unrecognized. The clipboard is unchanged.",
            plural(m, "alias", "aliases")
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

/// The places of a name that stands in other documents too.
pub(super) fn all_places_here(places: usize) -> String {
    format!("All {places} places in this document")
}
/// How far a choice goes that leaves the other documents alone.
pub(super) fn these_places(places: usize) -> String {
    match places {
        1 => crate::i18n::t("This place").into(),
        n => crate::i18n::phrase("These {n} places", &[("n", &n)]),
    }
}
/// Or how many places of this document alone.
pub(super) fn only_in(places: usize) -> String {
    match places {
        1 => t("1 place").to_owned(),
        n => crate::i18n::phrase("{n} places", &[("n", &n)]),
    }
}
/// Not a name, saying how many places it changes where those are fewer than
/// were chosen.
pub(super) fn not_a_name(leaves: Leaves) -> String {
    match leaves.fewer {
        true => format!("{} · {}", t(NOT_A_NAME), only_in(leaves.places)),
        false => t(NOT_A_NAME).to_owned(),
    }
}
pub(super) fn documents(documents: usize) -> String {
    crate::i18n::phrase("{n} documents", &[("n", &documents)])
}
/// The alias menu's row that takes a join back.
pub(super) fn separate(name: &str, other: &str) -> String {
    let values: &[(&str, &dyn Display)] = &[("name", &name), ("other", &other)];
    crate::i18n::phrase("Separate “{name}” from {other}", values)
}

/// How far a change of a name goes that stands in other documents too.
pub(super) fn in_documents(documents: usize) -> String {
    crate::i18n::phrase("In {n} documents", &[("n", &documents)])
}

/// A group heading in the Inspector: what the rows under it are, in plain
/// words.
pub(crate) fn category_group(category: Category) -> &'static str {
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
