//! Why Copy for AI or a shelf row refuses a document, and the one step that
//! resolves it. GPUI-free, so the editor's notice and Share tab and the
//! shelf's rows say the same; a selection's "Replace N and Copy" is to reuse
//! [`Step::ReplaceAndCopy`].
//!
//! A step never hands text out by itself: "Replace N and copy" replaces the
//! pending names as Apply does and then asks Copy for AI, whose readiness
//! check (`Vault::text_for_ai`) decides what leaves.

use super::text;
use crate::shelf::{Readiness, ShelfDocument};
use mdoc_session::leaving::{InTextCause, WrittenOutRemedy};

/// The one step that resolves a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Replace the names still proposed, as Apply does, then copy if the
    /// result is Ready.
    ReplaceAndCopy(usize),
    /// Open the review: a name is written out, or the text changed since
    /// its review.
    Review,
    /// Scan for names: the document was never scanned.
    FindNames,
}

impl Step {
    /// The step for a document in `readiness`; `scanned`: it was scanned for
    /// names, so a document never saved Ready has a review to finish.
    /// `None` when nothing the user does resolves it now: ready, or still
    /// being checked.
    pub(crate) fn of(readiness: Readiness, scanned: bool) -> Option<Self> {
        match readiness {
            Readiness::Ready | Readiness::Checking => None,
            Readiness::LeftToReview(n) => Some(Self::ReplaceAndCopy(n)),
            Readiness::NamesNotReplaced(_) | Readiness::ChangedSinceReview => Some(Self::Review),
            Readiness::NotReviewed if scanned => Some(Self::Review),
            Readiness::NotReviewed => Some(Self::FindNames),
        }
    }
}

/// A refused Copy for AI: why, and what resolves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    reason: Reason,
    pub step: Option<Step>,
}

// Keep the inputs while the notice is visible. Changing language must
// redraw its explanation along with its title and action.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reason {
    Message(&'static str),
    Document {
        readiness: Readiness,
        scanned: bool,
        failed: bool,
        in_project: bool,
    },
    PartlyHidden {
        wording: String,
        alias: String,
    },
    AliasIsName(String),
    ChangeInText {
        wording: String,
        cause: InTextCause,
    },
}

impl Refusal {
    pub(crate) fn reason(&self) -> String {
        match &self.reason {
            Reason::Message(key) => crate::i18n::t(key).into(),
            Reason::Document {
                readiness,
                scanned,
                failed,
                in_project,
            } => text::reason(*readiness, *scanned, *failed, *in_project),
            Reason::PartlyHidden { wording, alias } => text::partly_hidden(wording, alias),
            Reason::AliasIsName(alias) => text::alias_is_a_name(alias),
            Reason::ChangeInText { wording, cause } => text::change_in_text(wording, *cause),
        }
    }

    /// The refusal of a document in `readiness`, as one outside a Project
    /// ([`Self::of_row`] tells). `failed`: its last write failed, so the
    /// check can't see its text.
    pub(crate) fn of(readiness: Readiness, scanned: bool, failed: bool) -> Self {
        Self::of_document(readiness, scanned, failed, false)
    }

    /// The refusal of a shelf row's document: in a Project, a name written
    /// out may be one another document of it added.
    pub(crate) fn of_row(row: &ShelfDocument, failed: bool) -> Self {
        Self::of_document(row.readiness, row.scanned, failed, row.project.is_some())
    }

    fn of_document(readiness: Readiness, scanned: bool, failed: bool, in_project: bool) -> Self {
        Self {
            reason: Reason::Document {
                readiness,
                scanned,
                failed,
                in_project,
            },
            step: Step::of(readiness, scanned),
        }
    }

    /// A ready document whose exit could not be recorded (#1776): a
    /// storage failure, which no review step resolves.
    pub(crate) fn unrecorded() -> Self {
        Self {
            reason: Reason::Message(text::HANDOFF_UNRECORDED),
            step: None,
        }
    }

    /// A document kept from AI: no step on desktop changes that.
    pub(crate) fn excluded() -> Self {
        Self {
            reason: Reason::Message(text::EXCLUDED_FROM_AI),
            step: None,
        }
    }

    /// A refusal for a name written out where the review shows nothing to
    /// act on, naming the step that clears what the Vault counts first
    /// (`mdoc_session::leaving::written_out_remedy`, #1961); else this refusal as it is.
    pub(crate) fn naming(self, remedy: Option<WrittenOutRemedy>) -> Self {
        match remedy {
            Some(WrittenOutRemedy::FixWords { wording, alias }) => Self {
                reason: Reason::PartlyHidden { wording, alias },
                step: None,
            },
            Some(WrittenOutRemedy::OtherAlias { alias }) => Self {
                reason: Reason::AliasIsName(alias),
                step: None,
            },
            Some(WrittenOutRemedy::EditText { wording, cause }) => Self {
                reason: Reason::ChangeInText { wording, cause },
                step: None,
            },
            Some(WrittenOutRemedy::Reopen) => Self {
                reason: Reason::Message(text::REOPEN_TO_REVIEW),
                step: None,
            },
            None => self,
        }
    }

    /// A document with no applied alias: names to replace, none found yet,
    /// or every proposal kept as written.
    pub(crate) fn nothing_applied(pending: usize, scanned: bool) -> Self {
        if pending > 0 {
            return Self::of(Readiness::LeftToReview(pending), true, false);
        }
        if !scanned {
            return Self::of(Readiness::NotReviewed, false, false);
        }
        Self {
            reason: Reason::Message(text::NO_NAMES_REPLACED),
            step: None,
        }
    }
}
