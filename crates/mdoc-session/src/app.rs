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
}
