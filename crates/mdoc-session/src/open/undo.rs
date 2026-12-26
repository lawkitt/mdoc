//! Undo and Redo of a document's places. The editor's history leads: it has
//! the text of each state, this what stood in it.
use super::{OpenDocument, edits};
use crate::open::Edit;
use mdoc_history::{EditorTransaction, HistoryChange};
use mdoc_pii::rules::{Names, Number, Place, Refused, State};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct Past {
    /// The state of the history that the document is in.
    at: u64,
    /// Without their texts: the editor has those. Each with how many times
    /// somebody had looked for names when it was left.
    states: HashMap<u64, (State, u64)>,
}

impl Past {
    /// The history goes on from the current state, which was `state`, after
    /// `looked` looks for names.
    pub fn leave(&mut self, state: State, looked: u64) {
        let state = State {
            text: String::new(),
            ..state
        };
        self.states.insert(self.at, (state, looked));
    }

    pub fn states(&self) -> impl Iterator<Item = &State> {
        self.states.values().map(|(state, _)| state)
    }

    /// Whether it had somebody who was forgotten elsewhere, and so is gone.
    pub fn forget(&mut self, stored: &State, names: &Names) -> bool {
        let gone = !forgotten(self.states(), stored, names).is_empty();
        if gone {
            self.states.clear();
        }
        gone
    }
}

/// Those of `states` who were forgotten elsewhere: `names` don't have them,
/// nor does the document as `stored`. Whom that has is missing by some damage.
/// Also those whose place it has without words: another document may have
/// brought them back since.
fn forgotten<'s>(
    states: impl Iterator<Item = &'s State>,
    stored: &State,
    names: &Names,
) -> BTreeSet<Number> {
    let mut gone = BTreeSet::new();
    let mut back = BTreeSet::new();
    let bare = |here: &&Place| {
        let same = |one: &&Place| (one.id, one.number) == (here.id, here.number);
        let there = stored.places.iter().find(same);
        here.words.is_some() && there.is_some_and(|one| one.words.is_none())
    };
    for state in states {
        gone.extend(there(state).filter(|number| names.get(*number).is_none()));
        back.extend(state.places.iter().filter(bare).map(|place| place.number));
    }
    if !gone.is_empty() {
        for number in there(stored) {
            gone.remove(&number);
        }
    }
    gone.extend(back);
    gone
}

/// Whom `state` has, by number.
fn there(state: &State) -> impl Iterator<Item = Number> {
    let places = state.places.iter().filter(|place| place.words.is_some());
    let once = state.once.iter().map(|once| once.number);
    places.map(|place| place.number).chain(once)
}

impl OpenDocument {
    /// Whom others forgot goes here too, also where a Redo brought them back
    /// since. `forgot`: only Forgets were stored since it was last read. Whether
    /// there was any.
    pub(super) fn forget_gone(&mut self, stored: &State, names: &Names, forgot: bool) -> bool {
        let gone = forgotten(std::iter::once(&self.document.state), stored, names);
        if gone.is_empty() && !forgot {
            return false;
        }
        self.outpaces();
        let before = self.document.state.clone();
        (self.document).forget(&self.known.project(), &gone);
        self.changed();
        self.move_asked(&self.edits_since(&before));
        true
    }

    /// The state that the history starts from.
    pub fn starts_at(&mut self, history: u64) {
        self.past.at = history;
        self.past.states.clear();
    }

    /// The editor took the edits of an action: `history` is the state now.
    pub fn landed(&mut self, history: u64, retained: &[u64]) {
        self.past.at = history;
        self.retain(retained);
    }

    fn retain(&mut self, retained: &[u64]) {
        let at = self.past.at;
        (self.past.states).retain(|state, _| *state != at && retained.contains(state));
    }

    /// Follows what the user typed, undid or redid, after which the editor
    /// has `text`; not the edits of an action. The edits left to make there,
    /// outside its history: names as they are now, and an alias that was
    /// typed into goes whole.
    pub fn typed(
        &mut self,
        transaction: &EditorTransaction,
        text: &str,
    ) -> Result<Vec<Edit>, Refused> {
        let Some(last) = transaction.changes.last() else {
            return Ok(Vec::new());
        };
        let mut was = self.document.state.clone();
        if let Some(first) = transaction.changes.first() {
            self.past.at = first.before;
        }
        let travels = transaction.changes.iter().all(|c| c.edits.is_empty());
        let there =
            (self.past.states.get(&last.after)).filter(|(state, _)| travels && fits(state, text));
        let edits = if let Some((state, looked)) = there.cloned() {
            let reached = State {
                text: text.to_owned(),
                ..state
            };
            let project = self.known.project();
            self.document.travel(&project, reached.clone(), looked);
            (self.document).decide(&project, |project, d| project.refresh(d));
            edits::between(&reached, &self.document.state)
        } else {
            match &transaction.changes[..] {
                [one] if !travels => self.edited(one, text)?,
                // The text between two changes is nobody's to know.
                _ => self.edited_to(text)?,
            }
            edits::by_text(text, &self.document.state.text)
        };
        self.changed();
        match travels {
            true => self.asked.proposals.clear(),
            false => self.move_asked(&edits::by_text(&was.text, &self.document.state.text)),
        }
        was.text = String::new();
        self.past.leave(was, self.document.looked());
        self.past.at = last.after;
        self.retain(&transaction.retained);
        Ok(edits)
    }

    fn edited(&mut self, change: &HistoryChange, text: &str) -> Result<(), Refused> {
        let mut moved = 0;
        let mut edits = Vec::new();
        for edit in &change.edits {
            let start = edit.range.start.wrapping_add_signed(moved);
            let Some(new) = text.get(start..start + edit.new_len) else {
                return self.edited_to(text);
            };
            edits.push((edit.range.clone(), new));
            moved += edit.new_len as isize - edit.range.len() as isize;
        }
        let copied: Vec<_> = (change.copies.iter())
            .map(|copy| (copy.from.clone(), copy.to))
            .collect();
        (self.document).edit(&mut self.known.project(), &edits, &copied)
    }

    /// Whatever was typed, the text is `text` now.
    fn edited_to(&mut self, text: &str) -> Result<(), Refused> {
        let edits = edits::by_text(&self.document.state.text, text);
        let edits: Vec<_> = (edits.iter())
            .map(|edit| (edit.range.clone(), edit.new.as_str()))
            .collect();
        (self.document).edit(&mut self.known.project(), &edits, &[])
    }
}

/// Whether `text` can be the text of `state`.
fn fits(state: &State, text: &str) -> bool {
    let (places, left) = (state.places.iter(), state.left.iter());
    let mut ranges = places.map(|p| &p.range).chain(left.map(|l| &l.range));
    ranges.all(|range| text.get(range.clone()).is_some())
}
