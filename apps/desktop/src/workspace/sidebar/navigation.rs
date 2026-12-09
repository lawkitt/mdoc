//! Back and Forward's history: the places this window showed, kept in
//! memory only.

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Stop {
    Home,
    /// A Vault document, live or not: going back to an evicted one opens it
    /// again.
    Document(mdoc_store::document_id::VaultId),
    /// A live view no document names yet (a new document before its first
    /// keystroke).
    Tab(u64),
    Project(String),
    /// A saved AI Reply's page.
    Reply(String),
}

/// How the history records arriving at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Arrival {
    /// The user went there: a new stop, and Forward is discarded.
    Visit,
    /// The current stop closed or was deleted, and this place took its page:
    /// it replaces that stop, and Forward is kept.
    Replace,
    /// A close or quit prompt brought it to the front: not a stop.
    Unrecorded,
}

#[derive(Default)]
pub(in crate::workspace) struct History {
    stops: Vec<Stop>,
    cursor: usize,
    /// The position is just before `stops[cursor]`, on no stop: the current
    /// stop went and no stop preceded it.
    before: bool,
}

impl History {
    pub(in crate::workspace) fn current(&self) -> Option<&Stop> {
        if self.before {
            return None;
        }
        self.stops.get(self.cursor)
    }

    pub(in crate::workspace) fn arrive(&mut self, stop: Stop, arrival: Arrival) {
        match arrival {
            Arrival::Visit => self.visit(stop),
            Arrival::Replace if self.before => {
                self.stops.insert(self.cursor, stop);
                self.before = false;
                self.normalize(|_| true);
            }
            Arrival::Replace if !self.stops.is_empty() => {
                self.stops[self.cursor] = stop;
                self.normalize(|_| true);
            }
            Arrival::Replace => self.visit(stop),
            Arrival::Unrecorded => {}
        }
    }

    fn visit(&mut self, stop: Stop) {
        if self.current() == Some(&stop) {
            return;
        }
        self.stops.truncate(self.edge());
        self.stops.push(stop);
        if self.stops.len() > 50 {
            self.stops.remove(0);
        }
        self.cursor = self.stops.len() - 1;
        self.before = false;
    }

    /// `from` is known as `to` from now on: a New document got its id.
    pub(in crate::workspace) fn rename(&mut self, from: &Stop, to: Stop) {
        for stop in &mut self.stops {
            if stop == from {
                *stop = to.clone();
            }
        }
        self.normalize(|_| true);
    }

    /// A tab closed or a Project was deleted: drop its stops. The position stays
    /// on the stop it was on, or on the one before when that one went, or
    /// before the rest when nothing preceded it.
    pub(in crate::workspace) fn forget(&mut self, gone: &Stop) {
        self.normalize(|stop| stop != gone);
    }

    /// Keep the stops `keep` accepts, merging neighbours that became equal.
    fn normalize(&mut self, keep: impl Fn(&Stop) -> bool) {
        let mut kept: Vec<Stop> = Vec::with_capacity(self.stops.len());
        let mut position = None;
        for (index, stop) in std::mem::take(&mut self.stops).into_iter().enumerate() {
            let on = index == self.cursor;
            if on && self.before {
                position = Some((kept.len(), true));
            }
            if keep(&stop) && kept.last() != Some(&stop) {
                kept.push(stop);
            }
            if on && !self.before {
                // A dropped stop leaves the position on the kept one before
                // it (an equal neighbour, or the predecessor).
                position = Some(match kept.len() {
                    0 => (0, true),
                    len => (len - 1, false),
                });
            }
        }
        (self.cursor, self.before) = position.unwrap_or((kept.len(), self.before));
        if kept.is_empty() {
            (self.cursor, self.before) = (0, false);
        }
        self.stops = kept;
    }

    /// The nearest live stop that isn't `here`. When an unrecorded arrival
    /// left the current stop, Back can return to it.
    pub(in crate::workspace) fn target_index(
        &self,
        backwards: bool,
        here: &Stop,
        live: impl Fn(&Stop) -> bool,
    ) -> Option<usize> {
        let wanted = |&i: &usize| &self.stops[i] != here && live(&self.stops[i]);
        // Back looks at the current stop and those before it; Forward at the rest.
        let edge = self.edge().min(self.stops.len());
        if backwards {
            (0..edge).rev().find(wanted)
        } else {
            (edge..self.stops.len()).find(wanted)
        }
    }

    /// The index after the current stop, or of the first stop after the
    /// position when it is on none.
    fn edge(&self) -> usize {
        if self.before {
            self.cursor
        } else {
            self.cursor + 1
        }
    }

    pub(in crate::workspace) fn target(
        &self,
        backwards: bool,
        here: &Stop,
        live: impl Fn(&Stop) -> bool,
    ) -> Option<&Stop> {
        self.target_index(backwards, here, live)
            .map(|i| &self.stops[i])
    }

    /// Move to the stop `target_index` found.
    pub(in crate::workspace) fn go(&mut self, index: usize) -> Stop {
        self.cursor = index;
        self.before = false;
        self.stops[index].clone()
    }
}
