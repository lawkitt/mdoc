//! Which names each place holds live, and which were forgotten there: the
//! search's own record, worked out from its steps and from which slots show
//! an alias, never from a table or an answer of the app.
//!
//! A name is a number of the record's own, made where a person is first
//! named and the same wherever a move brings it. A name forgotten in a
//! place restores nothing there; moved back to where it is live, it
//! restores again; and a move that would bring it, live, to where it was
//! forgotten asks first.
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Name = u32;

/// How a place holds a name, as far as the steps tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Live,
    /// Live, or not there: something not shown may have brought it.
    Maybe,
    Forgotten,
    /// Forgotten, or not there.
    Dead,
    Unsure,
}

/// What each place, a Project or an Unfiled document's own table, holds.
#[derive(Default)]
pub(super) struct Places {
    made: Name,
    /// The names mdoc may have made by itself: none may be, so none says
    /// whether a question is due.
    perhaps: BTreeSet<Name>,
    /// Those `perhaps` made, each with the place it was made in.
    first: BTreeSet<(String, Name)>,
    held: HashMap<String, BTreeMap<(usize, Name), State>>,
}

/// The names one slot of a text may show.
#[derive(Clone, Debug, Default)]
pub(super) struct Shown {
    names: BTreeSet<Name>,
    /// The alias is of a name live where the text is.
    live: bool,
    /// The slot showed an alias when last seen.
    alias: bool,
    /// The alias may be of a name mdoc made by itself: where it was first
    /// shown, such a one was there before any other of the person.
    perhaps: bool,
}

impl Shown {
    pub(super) fn is_alias(&self) -> bool {
        self.alias
    }

    /// Whether it ever showed an alias.
    pub(super) fn named(&self) -> bool {
        !self.names.is_empty()
    }
}

/// A move's question agreed to: whom it named, and each landing it may be
/// about, a document and the Project it goes to. Two Projects of one name
/// are both, where each could ask.
pub(super) struct Agreed {
    pub(super) people: BTreeSet<usize>,
    pub(super) landings: BTreeSet<(usize, String)>,
}

/// Whom the questions about `document` going to `to` named. They are about
/// that landing only: none is left for a later one of it.
pub(super) fn landed(agreed: &mut Vec<Agreed>, document: usize, to: &str) -> BTreeSet<usize> {
    let mut named = BTreeSet::new();
    for one in agreed.iter_mut() {
        if one.landings.contains(&(document, to.to_string())) {
            named.extend(&one.people);
            one.landings.retain(|(of, _)| *of != document);
        }
    }
    agreed.retain(|one| !one.landings.is_empty());
    named
}

/// What a text's slots must restore to.
pub(super) struct Due {
    /// Slot by slot: its own person, or one merged with them.
    pub(super) someone: [bool; 6],
    /// Slot by slot: no one.
    pub(super) no_one: [bool; 6],
}

impl Places {
    fn state(&self, place: &str, person: usize, name: Name) -> Option<State> {
        (self.held.get(place)?.get(&(person, name))).copied()
    }

    fn states(&self, place: &str, person: usize, shown: &Shown) -> Vec<Option<State>> {
        (shown.names.iter())
            .map(|name| self.state(place, person, *name))
            .collect()
    }

    /// `person`'s slot, seen in `place`: one that shows an alias now and
    /// did not is of a name live there, made there if none was; or, by a
    /// Redo, of the one it showed before.
    pub(super) fn see(&mut self, place: &str, person: usize, shown: &mut Shown, alias: bool) {
        if alias && !shown.alias {
            let before = (self.states(place, person, shown).iter())
                .all(|state| matches!(state, Some(State::Live | State::Maybe)));
            shown.perhaps |= (self.held.get(place).into_iter().flatten())
                .filter(|((of, _), _)| *of == person)
                .any(|((_, name), _)| self.first.contains(&(place.to_string(), *name)));
            shown.names.extend(self.name(place, person));
            shown.live = before;
        }
        shown.alias = alias;
    }

    /// The names `person` may be named by in `place`, one made if none is
    /// surely live.
    fn name(&mut self, place: &str, person: usize) -> BTreeSet<Name> {
        let held = self.held.entry(place.to_string()).or_default();
        let of = |(at, _): &(&(usize, Name), &State)| at.0 == person;
        if !(held.iter().filter(of)).any(|(_, state)| *state == State::Live) {
            self.made += 1;
            held.insert((person, self.made), State::Live);
        }
        (held.iter().filter(of))
            .filter(|(_, state)| matches!(state, State::Live | State::Maybe | State::Unsure))
            .map(|((_, name), _)| *name)
            .collect()
    }

    /// `people` may be named in `place`: each has a name mdoc made there
    /// perhaps, but one with a name surely live there, which it finds. One
    /// that only may have come leaves mdoc to make its own (4206000043).
    pub(super) fn perhaps(&mut self, place: &str, people: &[usize; 6]) {
        let held = self.held.entry(place.to_string()).or_default();
        for person in people {
            let found = held.iter().any(|((of, name), state)| {
                let own = self.first.contains(&(place.to_string(), *name));
                of == person && (*state == State::Live || own && *state == State::Maybe)
            });
            if !found {
                self.made += 1;
                self.perhaps.insert(self.made);
                self.first.insert((place.to_string(), self.made));
                held.insert((*person, self.made), State::Maybe);
            }
        }
    }

    /// `person`, forgotten in `place`, is still proposed by a document there:
    /// its next action names them anew, so one named there since may be live.
    pub(super) fn anew(&mut self, place: &str, person: usize) {
        self.made += 1;
        (self.held.entry(place.to_string()).or_default()).insert((person, self.made), State::Maybe);
    }

    /// `person` is marked or found in `place`: named there.
    pub(super) fn mark(&mut self, place: &str, person: usize) {
        self.name(place, person);
    }

    /// `place` forgot `all`, each name of theirs there; of `some`, perhaps
    /// not every one. A name a link alone may have brought may go with
    /// them.
    pub(super) fn forget(&mut self, place: &str, all: &BTreeSet<usize>, some: &BTreeSet<usize>) {
        for ((person, _), state) in self.held.entry(place.to_string()).or_default() {
            *state = match *state {
                State::Forgotten => State::Forgotten,
                State::Dead => State::Dead,
                State::Live if all.contains(person) => State::Forgotten,
                _ if all.contains(person) => State::Dead,
                State::Live if !some.contains(person) => State::Live,
                _ => State::Unsure,
            };
        }
    }

    /// A text of `people`, whose slots are `slots`, went from `from` to
    /// `to`. Who is due a question: each person shown by a name live in
    /// `from` and forgotten in `to`. Those `told` of, a question's, the text
    /// restores no more there.
    pub(super) fn moved(
        &mut self,
        from: &str,
        to: &str,
        people: &[usize; 6],
        slots: &mut [Shown; 6],
        told: impl Fn(usize) -> bool,
    ) -> BTreeSet<usize> {
        let held = self.held.get(from).cloned().unwrap_or_default();
        let mut due = BTreeSet::new();
        let mut surely: BTreeSet<(usize, Name)> = BTreeSet::new();
        for (shown, person) in slots.iter_mut().zip(people) {
            if !shown.alias {
                continue;
            }
            let there = self.states(to, *person, shown);
            if self.live(from, *person, shown) {
                // One mdoc may have made in `to` is forgotten there with the
                // others, or never was; one made elsewhere may not have come.
                let elsewhere = |name: Name| !self.first.contains(&(to.to_string(), name));
                let mut sure = (shown.names.iter().zip(&there))
                    .filter(|(name, _)| {
                        !self.perhaps.contains(*name) || shown.perhaps && elsewhere(**name)
                    })
                    .map(|(_, state)| *state)
                    .peekable();
                if sure.peek().is_some() && sure.all(|state| state == Some(State::Forgotten)) {
                    due.insert(*person);
                }
                if let Some(only) = shown.names.first().filter(|_| shown.names.len() == 1) {
                    surely.insert((*person, *only));
                }
                shown.live = (there.iter())
                    .all(|state| matches!(state, None | Some(State::Live | State::Maybe)));
            } else {
                shown.live = there.iter().all(|state| *state == Some(State::Live));
            }
        }
        let there = self.held.entry(to.to_string()).or_default();
        // The question said it restores them no more there.
        let mut lost = BTreeSet::new();
        for (shown, person) in slots.iter_mut().zip(people) {
            if shown.alias && told(*person) {
                lost.insert(*person);
                shown.live = false;
                for name in &shown.names {
                    there.entry((*person, *name)).or_insert(State::Dead);
                }
            }
        }
        for (name, state) in held {
            if matches!(state, State::Forgotten | State::Dead) {
                continue;
            }
            let sure = state == State::Live && surely.contains(&name);
            let now = match there.get(&name) {
                None if sure => State::Live,
                None => State::Maybe,
                Some(State::Maybe) if sure => State::Live,
                Some(State::Dead) if !lost.contains(&name.0) => State::Unsure,
                Some(state) => *state,
            };
            there.insert(name, now);
        }
        due
    }

    /// Only `places` are left.
    pub(super) fn keep(&mut self, places: impl Fn(&str) -> bool) {
        self.held.retain(|place, _| places(place));
    }

    /// Whether the alias `person`'s slot shows in `place` must restore:
    /// it is of a name live there.
    pub(super) fn restores(&self, place: &str, person: usize, shown: &Shown) -> bool {
        let states = self.states(place, person, shown);
        self.live(place, person, shown)
            || !states.is_empty() && states.iter().all(|state| *state == Some(State::Live))
    }

    fn live(&self, place: &str, person: usize, shown: &Shown) -> bool {
        shown.live
            && (self.states(place, person, shown).iter())
                .all(|state| matches!(state, None | Some(State::Live | State::Maybe)))
    }

    /// Whether it must restore no one: every name it may be of is
    /// forgotten in `place`, or never came there live.
    pub(super) fn dead(&self, place: &str, person: usize, shown: &Shown) -> bool {
        !shown.names.is_empty()
            && (self.states(place, person, shown).iter())
                .all(|state| matches!(state, None | Some(State::Forgotten | State::Dead)))
    }

    /// Whether `person` may be forgotten in `place`.
    pub(super) fn forgot(&self, place: &str, person: usize) -> bool {
        (self.held.get(place).into_iter().flatten())
            .any(|((of, _), state)| *of == person && !matches!(state, State::Live | State::Maybe))
    }

    /// Whether a name of `person`'s may be live in `from` and forgotten in
    /// `to`: what a move from one to the other may ask about.
    /// What a question that named `asked` gives up at `place`: each of them
    /// forgotten there. One merged with them keeps their own words, so a
    /// question that names them asks wrongly: the first such person, if any.
    pub(super) fn told(
        &self,
        place: &str,
        asked: &BTreeSet<usize>,
    ) -> (BTreeSet<usize>, Option<usize>) {
        let told: BTreeSet<usize> = (asked.iter().copied())
            .filter(|p| self.forgot(place, *p))
            .collect();
        let wrong = asked.iter().find(|p| !told.contains(*p)).copied();
        (told, wrong)
    }
    pub(super) fn may_ask(&self, from: &str, to: &str, person: usize) -> bool {
        (self.held.get(from).into_iter().flatten())
            .filter(|((of, _), _)| *of == person)
            .filter(|(_, state)| !matches!(state, State::Forgotten | State::Dead))
            .any(|((_, name), _)| {
                matches!(
                    self.state(to, person, *name),
                    Some(State::Forgotten | State::Dead | State::Unsure)
                )
            })
    }
}

/// A move into the Project that forgot a person whose name mdoc may have
/// found there by itself asks still: there it is forgotten with the rest, or
/// never was.
#[cfg(test)]
#[test]
fn a_name_mdoc_may_have_found_hides_no_missing_question() {
    for perhaps in [false, true] {
        let mut places = Places::default();
        let people = [0, 1, 2, 3, 4, 5];
        let mut slots: [Shown; 6] = Default::default();
        places.moved("home", "P", &people, &mut slots, |_| false);
        if perhaps {
            places.perhaps("P", &people);
        }
        places.mark("P", 0);
        places.see("P", 0, &mut slots[0], true);
        places.moved("P", "home", &people, &mut slots, |_| false);
        places.forget("P", &BTreeSet::from([0]), &BTreeSet::new());
        let due = places.moved("home", "P", &people, &mut slots, |_| false);
        assert!(
            due.contains(&0),
            "perhaps {perhaps}: a move that asks nothing passes"
        );
    }
}

/// A question gives up only whom the record forgets where the document
/// goes: one that also names a person merged with them, who keeps other
/// words, asks wrongly.
#[cfg(test)]
#[test]
fn a_question_naming_a_name_not_forgotten_there_asks_wrongly() {
    let mut places = Places::default();
    places.mark("home", 0);
    places.mark("home", 1);
    places.mark("P", 0);
    places.forget("P", &BTreeSet::from([0]), &BTreeSet::new());
    let zero = BTreeSet::from([0]);
    assert_eq!(places.told("P", &zero), (zero.clone(), None));
    assert_eq!(places.told("P", &BTreeSet::from([0, 1])), (zero, Some(1)));
}
