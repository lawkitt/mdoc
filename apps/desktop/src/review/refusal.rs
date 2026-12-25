//! Whether a document may leave for an AI, why not, and the one step that
//! resolves it. GPUI-free, so the editor's notice and the shelf's rows
//! say the same.
//!
//! A step never hands text out by itself: "Replace N and copy" replaces the
//! pending names as Apply does and then asks Copy for AI, which decides what
//! leaves.

use super::text;
use mdoc_session::open::NotReady;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Readiness {
    Ready,
    /// What it asks about is still being read.
    #[default]
    Checking,
    Not(NotReady),
}

impl Readiness {
    pub(crate) fn is_ready(&self) -> bool {
        *self == Self::Ready
    }
    pub(crate) fn step(&self) -> Option<Step> {
        match self {
            Self::Not(why) => Step::of(why),
            _ => None,
        }
    }
}

/// The one step that resolves a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Replace the names still proposed, as Apply does, then copy if the
    /// result is Ready.
    ReplaceAndCopy(usize),
    /// Open the review: something in it is the user's alone to decide.
    Review,
    /// Scan for names: the document was never scanned.
    FindNames,
}

impl Step {
    /// `None` when no step here resolves it: the user changes the text, or
    /// another document.
    pub(crate) fn of(why: &NotReady) -> Option<Self> {
        match why {
            NotReady::NotScanned => Some(Self::FindNames),
            NotReady::Undecided { proposals: 0, .. } | NotReady::Kept { .. } => Some(Self::Review),
            NotReady::Undecided { proposals, .. } => {
                Some(Self::ReplaceAndCopy(*proposals as usize))
            }
            NotReady::ChangeInText { .. }
            | NotReady::AliasIsAName { .. }
            | NotReady::NameLost
            | NotReady::ExcludedFromAi
            | NotReady::Unreadable { .. } => None,
        }
    }
}

/// A refused Copy for AI: why, and what resolves it.
// Keeps the inputs while the notice is visible. Changing language must
// redraw its explanation along with its title and action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Checking,
    /// `title`: of the document that doesn't open, where it is another.
    NotReady {
        why: NotReady,
        title: Option<String>,
    },
    Message(&'static str),
    /// What an error of the Vault or the disk says.
    Failed(String),
}

impl Refusal {
    pub(crate) fn step(&self) -> Option<Step> {
        match self {
            Self::NotReady { why, .. } => Step::of(why),
            _ => None,
        }
    }

    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Checking => crate::i18n::t(text::STILL_CHECKING).into(),
            Self::NotReady { why, title } => text::not_ready(why, title.as_deref()),
            Self::Message(key) => crate::i18n::t(key).into(),
            Self::Failed(error) => crate::i18n::message(error.clone()),
        }
    }

    /// A document kept from AI: no step on desktop changes that.
    pub(crate) fn excluded() -> Self {
        Self::NotReady {
            why: NotReady::ExcludedFromAi,
            title: None,
        }
    }
}
