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

#[cfg(test)]
mod tests {
    use super::*;

    /// Back or Forward from the current stop, as the workspace does.
    fn travel(
        history: &mut History,
        backwards: bool,
        live: impl Fn(&Stop) -> bool,
    ) -> Option<Stop> {
        let here = history.current()?.clone();
        let index = history.target_index(backwards, &here, live)?;
        Some(history.go(index))
    }

    fn target(history: &History, backwards: bool) -> Option<&Stop> {
        history.target(backwards, history.current()?, |_| true)
    }

    fn visited(stops: impl IntoIterator<Item = Stop>) -> History {
        let mut history = History::default();
        for stop in stops {
            history.arrive(stop, Arrival::Visit);
        }
        history
    }

    #[test]
    fn stops_replay_without_recording_and_new_destinations_clear_forward() {
        let mut history = visited([
            Stop::Home,
            Stop::Tab(1),
            Stop::Project("raman".into()),
            Stop::Tab(2),
        ]);
        assert_eq!(
            travel(&mut history, true, |_| true),
            Some(Stop::Project("raman".into()))
        );
        assert_eq!(travel(&mut history, true, |_| true), Some(Stop::Tab(1)));
        assert_eq!(
            travel(&mut history, false, |_| true),
            Some(Stop::Project("raman".into()))
        );
        history.arrive(Stop::Home, Arrival::Visit);
        assert_eq!(target(&history, false), None);
        // Re-selecting the current place doesn't add a stop or destroy Forward.
        travel(&mut history, true, |_| true);
        history.arrive(Stop::Project("raman".into()), Arrival::Visit);
        assert_eq!(travel(&mut history, false, |_| true), Some(Stop::Home));
    }

    #[test]
    fn skips_closed_tabs_in_both_directions_and_keeps_the_cursor_at_the_end() {
        let mut history = visited([Stop::Home, Stop::Tab(1), Stop::Tab(2), Stop::Tab(3)]);
        let live = |stop: &Stop| !matches!(stop, Stop::Tab(1 | 2));
        assert_eq!(history.target(true, &Stop::Tab(3), live), Some(&Stop::Home));
        assert_eq!(travel(&mut history, true, live), Some(Stop::Home));
        assert_eq!(travel(&mut history, true, live), None);
        assert_eq!(travel(&mut history, false, live), Some(Stop::Tab(3)));
        assert_eq!(travel(&mut history, false, live), None);
    }

    #[test]
    fn a_renamed_stop_keeps_its_place_and_forward() {
        let id = mdoc_store::document_id::VaultId::parse(&"a".repeat(32)).unwrap();
        let mut history = visited([Stop::Home, Stop::Tab(1), Stop::Tab(2)]);
        history.go(1);
        history.rename(&Stop::Tab(1), Stop::Document(id.clone()));
        assert_eq!(history.current(), Some(&Stop::Document(id)));
        assert_eq!(target(&history, false), Some(&Stop::Tab(2)));
        assert_eq!(target(&history, true), Some(&Stop::Home));
    }

    #[test]
    fn caps_history_at_fifty_stops_and_a_new_window_starts_empty() {
        let mut history = visited((0..75).map(Stop::Tab));
        let mut visited = Vec::new();
        while let Some(stop) = travel(&mut history, true, |_| true) {
            visited.push(stop);
        }
        assert_eq!(visited.len(), 49);
        assert_eq!(visited.last(), Some(&Stop::Tab(25)));
        assert_eq!(History::default().target(true, &Stop::Home, |_| true), None);
    }

    #[test]
    fn closing_the_current_tab_replaces_its_stop_and_merges_neighbours() {
        // Home → A → B, close B: A takes its page.
        let mut history = visited([Stop::Home, Stop::Tab(1), Stop::Tab(2)]);
        history.arrive(Stop::Tab(1), Arrival::Replace);
        history.forget(&Stop::Tab(2));
        assert_eq!(history.current(), Some(&Stop::Tab(1)));
        assert_eq!(target(&history, true), Some(&Stop::Home));
        assert_eq!(target(&history, false), None);
        // Home → A, close A (the last tab): Home shows, nothing either way.
        let mut history = visited([Stop::Home, Stop::Tab(1)]);
        history.arrive(Stop::Home, Arrival::Replace);
        history.forget(&Stop::Tab(1));
        assert_eq!(history.current(), Some(&Stop::Home));
        assert_eq!(
            (target(&history, true), target(&history, false)),
            (None, None)
        );
    }

    #[test]
    fn replacing_after_back_keeps_forward() {
        let mut history = visited([Stop::Home, Stop::Tab(1), Stop::Tab(2), Stop::Tab(3)]);
        travel(&mut history, true, |_| true);
        history.arrive(Stop::Tab(4), Arrival::Replace);
        history.forget(&Stop::Tab(2));
        assert_eq!(target(&history, true), Some(&Stop::Tab(1)));
        assert_eq!(target(&history, false), Some(&Stop::Tab(3)));
    }

    #[test]
    fn forgetting_drops_every_stop_of_a_place_and_keeps_the_cursor_on_its_stop() {
        let project = || Stop::Project("raman".into());
        let mut history = visited([
            Stop::Tab(1),
            project(),
            Stop::Tab(1),
            Stop::Home,
            project(),
            Stop::Tab(2),
        ]);
        travel(&mut history, true, |_| true);
        travel(&mut history, true, |_| true);
        assert_eq!(history.current(), Some(&Stop::Home));
        history.forget(&project());
        assert_eq!(history.stops, [Stop::Tab(1), Stop::Home, Stop::Tab(2)]);
        assert_eq!(history.current(), Some(&Stop::Home));
        // The cursor's own stop went: it rests on the one before.
        history.forget(&Stop::Home);
        assert_eq!(history.stops, [Stop::Tab(1), Stop::Tab(2)]);
        assert_eq!(history.current(), Some(&Stop::Tab(1)));
        history.forget(&Stop::Tab(1));
        history.forget(&Stop::Tab(2));
        assert_eq!(history.current(), None);
        assert_eq!(
            History::default().target(false, &Stop::Home, |_| true),
            None
        );
    }

    #[test]
    fn forgetting_the_first_stop_while_on_it_keeps_forward_ahead() {
        // [A, C] on A, with B in front after a cancelled close prompt.
        let mut history = visited([Stop::Tab(1), Stop::Tab(3)]);
        travel(&mut history, true, |_| true);
        history.forget(&Stop::Tab(1));
        let here = Stop::Tab(2);
        assert_eq!(history.current(), None);
        assert_eq!(history.target(true, &here, |_| true), None);
        assert_eq!(history.target(false, &here, |_| true), Some(&Stop::Tab(3)));
        // The tab taking the page there keeps Forward too.
        let mut replaced = visited([Stop::Tab(1), Stop::Tab(3)]);
        travel(&mut replaced, true, |_| true);
        replaced.forget(&Stop::Tab(1));
        replaced.arrive(Stop::Tab(2), Arrival::Replace);
        assert_eq!(replaced.stops, [Stop::Tab(2), Stop::Tab(3)]);
        assert_eq!(replaced.current(), Some(&Stop::Tab(2)));
        // A new stop there discards Forward.
        history.arrive(Stop::Tab(4), Arrival::Visit);
        assert_eq!(history.stops, [Stop::Tab(4)]);
        assert_eq!(history.target(false, &Stop::Tab(4), |_| true), None);
    }

    #[test]
    fn unrecorded_arrivals_keep_forward_and_never_target_the_page_shown() {
        let mut history = visited([Stop::Home, Stop::Tab(1), Stop::Tab(2), Stop::Tab(3)]);
        travel(&mut history, true, |_| true);
        // A close prompt brings tab 1 to the front, and the user cancels.
        history.arrive(Stop::Tab(1), Arrival::Unrecorded);
        let here = Stop::Tab(1);
        assert_eq!(history.target(false, &here, |_| true), Some(&Stop::Tab(3)));
        // Back returns to the stop the prompt left, never to tab 1 itself.
        assert_eq!(history.target(true, &here, |_| true), Some(&Stop::Tab(2)));
        let index = history.target_index(true, &here, |_| true).unwrap();
        assert_eq!(history.go(index), Stop::Tab(2));
        assert_eq!(
            history.target(true, &Stop::Tab(2), |_| true),
            Some(&Stop::Tab(1))
        );
    }
}
