//! The recency switcher (`⌃Tab`): the live views, most recently viewed
//! first, opening on the one before the shown one. Tab moves on while the
//! modifier is held, and releasing it opens the pick, so a quick
//! press-and-release goes back and forth between the last two. GPUI-free.

pub(in crate::workspace) struct Switcher {
    views: Vec<u64>,
    index: usize,
}

impl Switcher {
    /// Open over `views`, most recent first. With a document shown (it is
    /// `views[0]`), the pick starts on the next one; on Home, on the first.
    /// Backwards starts from the least recent. None with nothing to switch
    /// to.
    pub(in crate::workspace) fn open(
        views: Vec<u64>,
        shown: bool,
        backwards: bool,
    ) -> Option<Self> {
        let others = views.len().saturating_sub(usize::from(shown));
        if others == 0 {
            return None;
        }
        let index = if backwards {
            views.len() - 1
        } else {
            usize::from(shown)
        };
        Some(Self { views, index })
    }

    pub(in crate::workspace) fn views(&self) -> &[u64] {
        &self.views
    }

    pub(in crate::workspace) fn picked(&self) -> u64 {
        self.views[self.index]
    }

    /// Move the pick `delta` rows, wrapping.
    pub(in crate::workspace) fn step(&mut self, delta: isize) {
        let len = self.views.len() as isize;
        self.index = (self.index as isize + delta).rem_euclid(len) as usize;
    }

    /// Pick view `id` (a click on its row).
    pub(in crate::workspace) fn pick(&mut self, id: u64) {
        if let Some(index) = self.views.iter().position(|view| *view == id) {
            self.index = index;
        }
    }

    /// View `id` was released while the switcher is open; false when none
    /// is left to pick.
    pub(in crate::workspace) fn forget(&mut self, id: u64) -> bool {
        let Some(index) = self.views.iter().position(|view| *view == id) else {
            return true;
        };
        self.views.remove(index);
        if self.views.is_empty() {
            return false;
        }
        if self.index > index || self.index == self.views.len() {
            self.index = self.index.saturating_sub(1);
        }
        true
    }
}
