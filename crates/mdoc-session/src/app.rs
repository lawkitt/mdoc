//! Which app the core works for. The two apps' rules differ in some
//! outcomes today (the list on #1963, whose line numbers these are). Each
//! difference is one method here, saying both outcomes; the rule itself is
//! in the core once. Settling a line deletes its method.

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
}
