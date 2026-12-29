//! Back and Forward's history: the places this window showed, kept in
//! memory only.
use crate::workspace::projects::project_page::ProjectPage;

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

/// A stop, with the Project page as it was left there.
struct Visited {
    stop: Stop,
    page: Option<Box<ProjectPage>>,
}

impl Visited {
    fn new(stop: Stop) -> Self {
        Self { stop, page: None }
    }
}

#[derive(Default)]
pub(in crate::workspace) struct History {
    stops: Vec<Visited>,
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
        self.stops.get(self.cursor).map(|one| &one.stop)
    }

    /// The current stop is `page`'s Project, which is being left: going back
    /// there finds the page as it is.
    pub(in crate::workspace) fn keep_page(&mut self, page: ProjectPage) {
        let here = matches!(self.current(), Some(Stop::Project(id)) if id == page.id());
        if here {
            self.stops[self.cursor].page = Some(Box::new(page));
        }
    }

    /// The page that was left at the current stop.
    pub(in crate::workspace) fn take_page(&mut self) -> Option<ProjectPage> {
        let here = self.stops.get_mut(self.cursor).filter(|_| !self.before);
        here?.page.take().map(|page| *page)
    }

    pub(in crate::workspace) fn arrive(&mut self, stop: Stop, arrival: Arrival) {
        match arrival {
            Arrival::Visit => self.visit(stop),
            Arrival::Replace if self.before => {
                self.stops.insert(self.cursor, Visited::new(stop));
                self.before = false;
                self.normalize(|_| true);
            }
            Arrival::Replace if !self.stops.is_empty() => {
                self.stops[self.cursor] = Visited::new(stop);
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
        self.stops.push(Visited::new(stop));
        if self.stops.len() > 50 {
            self.stops.remove(0);
        }
        self.cursor = self.stops.len() - 1;
        self.before = false;
    }

    /// `from` is known as `to` from now on: a New document got its id.
    pub(in crate::workspace) fn rename(&mut self, from: &Stop, to: Stop) {
        for one in &mut self.stops {
            if one.stop == *from {
                one.stop = to.clone();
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

    /// Keep the stops `keep` accepts, merging neighbours that became equal:
    /// the page left at the one nearer to the position stays.
    fn normalize(&mut self, keep: impl Fn(&Stop) -> bool) {
        let mut kept: Vec<Visited> = Vec::with_capacity(self.stops.len());
        let mut position = None;
        for (index, one) in std::mem::take(&mut self.stops).into_iter().enumerate() {
            let on = index == self.cursor;
            if on && self.before {
                position = Some((kept.len(), true));
            }
            if keep(&one.stop) {
                match kept.last_mut().filter(|last| last.stop == one.stop) {
                    Some(last) if index <= self.cursor => last.page = one.page,
                    Some(_) => {}
                    None => kept.push(one),
                }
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
        let wanted = |&i: &usize| {
            let stop = &self.stops[i].stop;
            stop != here && live(stop)
        };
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
            .map(|i| &self.stops[i].stop)
    }

    /// Move to the stop `target_index` found.
    pub(in crate::workspace) fn go(&mut self, index: usize) -> Stop {
        self.cursor = index;
        self.before = false;
        self.stops[index].stop.clone()
    }
}
