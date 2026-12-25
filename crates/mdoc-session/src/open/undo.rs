//! Undo and Redo of a document's places. The editor's history leads: it has
//! the text of each state, this what stood in it.
use super::{OpenDocument, edits};
use crate::open::Edit;
use mdoc_history::{EditorTransaction, HistoryChange};
use mdoc_pii::rules::{Names, Number, Refused, State};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct Past {
    /// The state of the history that the document is in.
    at: u64,
    states: HashMap<u64, Then>,
}

struct Then {
    /// Without its text: the editor has that.
    state: State,
    /// How many scans there were then.
    scans: u64,
}

impl Past {
    /// The history goes on from the current state, which was `state`.
    pub fn leave(&mut self, state: State, scans: u64) {
        let state = State {
            text: String::new(),
            ..state
        };
        self.states.insert(self.at, Then { state, scans });
    }

    pub fn states(&self) -> impl Iterator<Item = &State> {
        self.states.values().map(|then| &then.state)
    }

    /// Whether it had somebody whom `names` don't have, and so is gone.
    pub fn forget(&mut self, names: &Names) -> bool {
        let gone = (self.states()).any(|state| there(state).any(|n| names.get(n).is_none()));
        if gone {
            self.states.clear();
        }
        gone
    }
}

/// Whom `state` has, by number.
fn there(state: &State) -> impl Iterator<Item = Number> {
    let places = state.places.iter().filter(|place| place.words.is_some());
    let once = state.once.iter().map(|once| once.number);
    places.map(|place| place.number).chain(once)
}

impl OpenDocument {
    /// Whether somebody in it was forgotten elsewhere, such as before a Redo
    /// brought them back: their words go here too. One that the document as
    /// `stored` has as well is missing from `names` by some damage.
    pub(super) fn forget_gone(&mut self, stored: &State, names: &Names) -> bool {
        let state = &mut self.document.state;
        let mut gone: BTreeSet<Number> = there(state).collect();
        gone.retain(|number| names.get(*number).is_none());
        if !gone.is_empty() {
            for number in there(stored) {
                gone.remove(&number);
            }
        }
        if gone.is_empty() {
            return false;
        }
        for place in &mut state.places {
            if gone.contains(&place.number) {
                place.words = None;
                let there = place.range.clone();
                (state.finds).retain(|find| {
                    find.range.end.offset <= there.start || there.end <= find.range.start.offset
                });
            }
        }
        state.once.retain(|once| !gone.contains(&once.number));
        (self.document.belongs)
            .retain(|contact, person| !gone.contains(contact) && !gone.contains(person));
        self.changed();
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
        let there = (self.past.states.get(&last.after)).filter(|then| travels && then.fits(text));
        let there = there.map(|then| (then.state.clone(), then.scans));
        let edits = if let Some((state, scans)) = there {
            self.document.state = State {
                text: text.to_owned(),
                ..state
            };
            let reached = self.document.state.clone();
            self.find_again(scans);
            self.known.project().refresh(&mut self.document);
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
        self.past.leave(was, self.scans.count());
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
        (self.known.project()).edit_all(&mut self.document, &edits, &copied)
    }

    /// Whatever was typed, the text is `text` now.
    fn edited_to(&mut self, text: &str) -> Result<(), Refused> {
        let edits = edits::by_text(&self.document.state.text, text);
        let edits: Vec<_> = (edits.iter())
            .map(|edit| (edit.range.clone(), edit.new.as_str()))
            .collect();
        (self.known.project()).edit_all(&mut self.document, &edits, &[])
    }
}

impl Then {
    /// Whether `text` can be its text.
    fn fits(&self, text: &str) -> bool {
        let (places, left) = (self.state.places.iter(), self.state.left.iter());
        let ranges = places.map(|p| &p.range).chain(left.map(|l| &l.range));
        ranges
            .into_iter()
            .all(|range| text.get(range.clone()).is_some())
    }
}
