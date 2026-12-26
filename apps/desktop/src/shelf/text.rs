//! The words the shelf shows: its rows' states, ages and counts, the
//! Clipboard section, the footer, the first-close note and the tray's menu,
//! each a constant or a function, with their counts and plurals worded here.
use super::ShelfDocument;
use crate::{
    i18n::{localized, phrase, t},
    review::refusal::Readiness,
};
use mdoc_pii::{Category, rules::Refused};
use mdoc_session::{open::NotReady, text::RestoredReply};
use std::{fmt::Display, time::SystemTime};

// ---- A row ------------------------------------------------------------------

impl ShelfDocument {
    /// The row's state, as the row and VoiceOver read it.
    pub(crate) fn state(&self) -> String {
        let why = match &self.readiness {
            Readiness::Ready => {
                return crate::i18n::translation("Ready").unwrap_or("ready").into();
            }
            Readiness::Checking => return t("Checking names").into(),
            Readiness::Not(why) => why,
        };
        t(match why {
            NotReady::NotScanned => "Names not looked for yet",
            NotReady::Undecided { proposals: 0, .. } => "Not reviewed",
            NotReady::Undecided { proposals, .. } => {
                return localized("{n} places left to review", &[("n", proposals)], || {
                    match proposals {
                        1 => "1 place left to review".into(),
                        n => format!("{n} places left to review"),
                    }
                });
            }
            NotReady::ChangeInText { .. } => "A known name needs a change in the text",
            NotReady::Kept { .. } => "A kept name is written out",
            NotReady::AliasIsAName { .. } => "An alias is also a known name",
            NotReady::NameLost => "A name can't be read",
            NotReady::ExcludedFromAi => "This document is excluded from AI.",
            NotReady::Unreadable { .. } => "A document can't be read",
        })
        .into()
    }
}

/// The same for a document that a connected app was refused.
pub(crate) fn refused(why: Refused) -> &'static str {
    t(match why {
        Refused::NeedsScan => "Names not looked for yet",
        Refused::LabelSaysName(_) => "An alias is also a known name",
        Refused::Kept => "A kept name is written out",
        Refused::NameLost => "A name can't be read",
        Refused::InText(_) => "A known name needs a change in the text",
        Refused::Undecided => "Some names aren't replaced yet",
        _ => "Not reviewed",
    })
}

/// "just now", "5 min ago", "3 h ago", "yesterday", then a date.
pub(crate) fn ago(edited: SystemTime, now: SystemTime) -> String {
    let seconds = now
        .duration_since(edited)
        .map_or(0, |elapsed| elapsed.as_secs());
    if seconds < 60 {
        return t("just now").into();
    }
    if seconds < 3600 {
        return phrase("{n} min ago", &[("n", &(seconds / 60))]);
    }
    let edited = chrono::DateTime::<chrono::Local>::from(edited);
    let now = chrono::DateTime::<chrono::Local>::from(now);
    let (day, today) = (edited.date_naive(), now.date_naive());
    if day == today {
        phrase("{n} h ago", &[("n", &(seconds / 3600))])
    } else if today.pred_opt() == Some(day) {
        t("yesterday").into()
    } else {
        let same_year = chrono::Datelike::year(&day) == chrono::Datelike::year(&today);
        let (short, full) = match crate::i18n::Language::active().tag() {
            "en" => ("%-d %b", "%-d %b %Y"),
            "ja" | "zh-Hans" => ("%-m月%-d日", "%Y年%-m月%-d日"),
            "ko" => ("%-m월 %-d일", "%Y년 %-m월 %-d일"),
            "ru" | "de" => ("%d.%m", "%d.%m.%Y"),
            _ => ("%d/%m", "%d/%m/%Y"),
        };
        edited
            .format(if same_year { short } else { full })
            .to_string()
    }
}

/// "1,240 words".
pub(crate) fn words(count: usize) -> String {
    if crate::i18n::translation("{n} words").is_some() {
        return if count == 1 {
            t("1 word").into()
        } else {
            phrase("{n} words", &[("n", &count)])
        };
    }
    let digits = count.to_string();
    let mut grouped = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} {}", if count == 1 { "word" } else { "words" })
}

fn category_noun(category: Category, count: usize) -> &'static str {
    let one = count == 1;
    match category {
        Category::Person if one => "person",
        Category::Person => "people",
        Category::Organization if one => "organization",
        Category::Organization => "organizations",
        Category::Email if one => "email",
        Category::Email => "emails",
        Category::Url if one => "web address",
        Category::Url => "web addresses",
        Category::Phone if one => "phone number",
        Category::Phone => "phone numbers",
        Category::Address if one => "address",
        Category::Address => "addresses",
        Category::Identity if one => "ID",
        Category::Identity => "IDs",
        Category::Tax if one => "tax ID",
        Category::Tax => "tax IDs",
        Category::Bank if one => "bank account",
        Category::Bank => "bank accounts",
        Category::CaseNumber if one => "case number",
        Category::CaseNumber => "case numbers",
        Category::Date if one => "date",
        Category::Date => "dates",
        Category::Other => "other",
    }
}

/// What hovering "24 replaced" lists: the distinct names those mentions
/// are, "14 names: 6 people · 4 organizations · 4 IDs". Each count keeps
/// its noun on its line ("1 phone number"): a long list wraps at the dots.
pub(crate) fn breakdown(replaced: &[(Category, usize)]) -> String {
    let names: usize = replaced.iter().map(|(_, n)| n).sum();
    if crate::i18n::translation("{n} names").is_some() {
        let mut summary = phrase("{n} names", &[("n", &names)]);
        for (category, n) in replaced {
            summary.push_str(" · ");
            summary.push_str(&format!("{} {n}", t(category.label())));
        }
        return summary;
    }
    let categories = replaced
        .iter()
        .map(|(category, n)| format!("{n} {}", category_noun(*category, *n)).replace(' ', "\u{a0}"))
        .collect::<Vec<_>>()
        .join(" · ");
    match names {
        1 => format!("1\u{a0}name: {categories}"),
        n => format!("{n}\u{a0}names: {categories}"),
    }
}

/// A ready row's Copy for AI, and its name for a screen reader.
pub(crate) const COPY_FOR_AI: &str = "Copy for AI";
/// A ready row's meta line: how many mentions its text replaced.
pub(crate) fn replaced_label(replaced: usize) -> String {
    phrase("{n} replaced", &[("n", &replaced)])
}
/// A row whose text could not leave, and why.
pub(crate) fn not_copied(state: impl Display) -> String {
    phrase("Not copied · {state}", &[("state", &state)])
}
/// An Unfiled document with a Keep shows under its Vault share name; this
/// when the Vault gave none (#1429).
pub(crate) const DOCUMENT: &str = "Document";
/// Under the rows until a drag has dropped.
pub(crate) const DRAG_HINT: &str = "Drag a preview into any app";
/// The rows' place with no document to list.
pub(crate) const NO_DOCUMENTS: &str = "Your recent documents appear here";

/// The name a document leaves under when the Vault gave none: "Document
/// – 2026-11-25", the day `at` falls on in UTC, as `Vault::share_name`
/// dates a creation.
pub(super) fn neutral_name(at: SystemTime) -> String {
    let day = chrono::DateTime::<chrono::Utc>::from(at).format("%Y-%m-%d");
    format!("Document \u{2013} {day}")
}

// ---- The Clipboard section --------------------------------------------------

pub(crate) const CLIPBOARD: &str = "Clipboard";
pub(crate) const PSEUDONYMIZE: &str = "Replace names";
pub(crate) const RESTORE: &str = "Restore names";
/// The one button while the Vault is locked.
pub(crate) const UNLOCK_IN_MDOC: &str = "Unlock in mdoc…";
/// The source line with no source to use.
pub(crate) const NAMES_APPEAR: &str = "Names appear once a document is pseudonymized";
/// The ▾'s name for a screen reader.
pub(crate) const CHOOSE_WHOSE_NAMES: &str = "Choose whose names to use";
/// The picker's heading.
pub(crate) const CLIPBOARD_NAMES_FROM: &str = "Clipboard names from";
/// The source line: whose names the buttons use.
pub(crate) fn names_from(source: impl Display) -> String {
    phrase("Names from {source}", &[("source", &source)])
}
/// A clipboard action with no text to act on.
pub(crate) const NO_TEXT: &str = "The clipboard has no text";
/// Replace names refused: a known word would stay written out (#1955 Q3).
pub(crate) const NAME_LEFT: &str = "A name would stay visible · clipboard unchanged";
/// Restore could not read the names, or Replace names not record what it would
/// send.
pub(crate) const NOT_RECORDED: &str = "Couldn't read or record the names · clipboard unchanged";
/// What Replace names did: how many names it replaced.
pub(crate) fn names_replaced(count: usize) -> String {
    match count {
        0 => t("No known names found").to_string(),
        1 if crate::i18n::translation("{n} names replaced").is_none() => {
            "1 name replaced".to_string()
        }
        n => phrase("{n} names replaced", &[("n", &n)]),
    }
}
/// "7 names restored · 1 unrecognized".
pub(crate) fn names_restored(reply: &RestoredReply) -> String {
    let (restored, unknown) = (reply.values, reply.unrecognised);
    localized(
        "{restored} names restored · {unknown} unrecognized",
        &[("restored", &restored), ("unknown", &unknown)],
        || {
            let names = if restored == 1 { "name" } else { "names" };
            format!("{restored} {names} restored · {unknown} unrecognized")
        },
    )
}

// ---- The footer, Restart to update and the tray's menu ----------------------

pub(crate) const OPEN_MDOC: &str = "Open mdoc";
pub(crate) const SETTINGS: &str = crate::commands::table::SETTINGS.label;
pub(crate) const QUIT: &str = crate::commands::table::QUIT.label;
/// The row above the Clipboard section once an update is ready.
pub(crate) fn restart_to_update(version: impl Display) -> String {
    phrase("Restart to update to {version}", &[("version", &version)])
}

// ---- The setting and the first-close note -----------------------------------

/// The setting's name, in Settings › General and in what mdoc says about
/// it. The same stored switch (`general.menu_bar`), on by default; the
/// default lives with the store's.
pub(crate) const SETTING: &str = if cfg!(windows) {
    "Keep mdoc in the system tray"
} else {
    "Show mdoc in the menu bar"
};

/// The first-close note's title.
pub(crate) const NOTE_TITLE: &str = if cfg!(windows) {
    "mdoc is still in the system tray."
} else {
    "mdoc is still in the menu bar."
};

pub(crate) const NOTE_TEXT: &str = "Your documents are here.";
pub(crate) const QUIT_WHEN_WINDOWS_CLOSE: &str = "Quit when windows close";
pub(crate) const GOT_IT: &str = "Got it";

/// The notice when the note's Quit when windows close could not save the
/// switch.
pub(crate) fn quit_when_windows_close_not_saved(error: impl Display) -> String {
    phrase(
        "Could not save “Quit when windows close”: {error}. Turn off Settings › General › {setting} to try again.",
        &[("error", &error), ("setting", &t(SETTING))],
    )
}

/// The log line when a General choice made outside Settings could not save.
pub(crate) fn general_not_saved(error: impl Display) -> String {
    format!("mdoc: could not save a General choice: {error}")
}
