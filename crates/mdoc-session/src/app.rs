//! Which app the core works for. Where a rule both apps share has two
//! outcomes, one method here says both, and the rule itself is in the core
//! once; settling the difference deletes its method. The line numbers are
//! #1963's list, which also has the differences in what the apps don't
//! share: those have no method.

/// The app a rule answers for. There are these two and no mix of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Desktop,
    Phone,
}

impl App {
    /// Line 2, Undo of Move to New Project. Desktop: the Project the move
    /// made goes with it, once empty. Phone: it stays, empty.
    pub(crate) fn undo_deletes_the_new_project(self) -> bool {
        self == Self::Desktop
    }

    /// Line 6, Keep, Not a name, Category or Rename for all of a name, with
    /// a lone mention that may be another person's. Desktop: that mention is
    /// left out, and waits for its own answer. Phone: it goes with the rest
    /// (#2043).
    pub(crate) fn leaves_a_doubtful_mention_out(self) -> bool {
        self == Self::Desktop
    }

    /// Lines 9 and 10, a mark on a selection. Desktop: refused when it cuts
    /// a word or part of a proposal, or covers a replaced name. Phone: its
    /// ends go to whole words where that leaves a name to hide; otherwise it
    /// is marked as selected.
    pub(crate) fn marks_loosely(self) -> bool {
        self == Self::Phone
    }

    /// Line 11, a mark on a wording taken off as Not a name. Desktop: in the
    /// category mdoc guesses. Phone: in the one the wording had.
    pub(crate) fn marks_again_in_the_old_category(self) -> bool {
        self == Self::Phone
    }

    /// Line 37, a save by a session that never scanned its document, whose
    /// record another session scanned since. Desktop: the record stays
    /// scanned. Phone: it is unscanned again, and leaves only once scanned.
    pub(crate) fn keeps_another_sessions_scan(self) -> bool {
        self == Self::Desktop
    }

    /// Line 38, an action that chooses what is so already, over a name
    /// another device unmerged since the document last followed its names.
    /// Desktop: nothing happens. Phone: the name loses the wording its
    /// mentions here show under the other's alias.
    pub(crate) fn hands_words_over_before_it_looks(self) -> bool {
        self == Self::Phone
    }

    /// Line 39, a change of whose a mention is that is refused, such as a
    /// merge across categories, after a follow that rewrote no text (#2047).
    /// Desktop: the refusal brings the proposals' aliases and categories up
    /// to date. Phone: they stay as they were.
    pub(crate) fn refreshes_after_a_refusal(self) -> bool {
        self == Self::Desktop
    }
}
