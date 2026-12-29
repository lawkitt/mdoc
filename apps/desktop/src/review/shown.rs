//! What the review shows of its document: every place with a name or a
//! question, a row for each name, and whether the text may leave. Read once
//! after each change; the drawing code reads it as often as it likes.
use super::{APPLIED_ID, KEPT_ID, refusal::Readiness};
use mdoc_editor::on_one_line;
use mdoc_pii::{
    Category,
    rules::{Number, PlaceId, Proposal},
    wordings::InTextCause,
};
use mdoc_session::open::{Is, Mention, OpenDocument, Row, Spot, Who};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::Arc,
};

/// Somebody who has no number yet, or words left as is.
const NO_NUMBER: u64 = 1 << 63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Asked,
    Replaced,
    Kept,
}

#[derive(Clone, Debug)]
pub(crate) struct Place {
    /// Its annotation in the editor.
    pub id: u64,
    /// The [`Name`] it is of.
    pub name: u64,
    /// Where it is in the real words: the same whatever is decided.
    pub at: Spot,
    pub range: Range<usize>,
    /// As the text writes them, marks and line ends too; None where somebody
    /// was forgotten.
    pub words: Option<Arc<str>>,
    pub alias: String,
    pub category: Category,
    pub kind: Kind,
    /// The document's own id for it, once it is replaced.
    pub placed: Option<PlaceId>,
    /// Its own name, where the user combined that into `name`.
    pub joined: Option<Number>,
    /// The user put it under `name`, which has other places too: the card
    /// starts with this one only.
    pub alone: bool,
    /// Why no alias can stand there.
    pub blocked: Option<InTextCause>,
}

impl Place {
    /// "Maya Bennett" on one line without marks, or its alias where that was
    /// forgotten.
    pub fn label(&self) -> Arc<str> {
        match &self.words {
            Some(words) => on_one_line(words).into(),
            None => self.alias.as_str().into(),
        }
    }
}

/// A row of the list.
#[derive(Clone, Debug)]
pub(crate) struct Name {
    pub id: u64,
    pub who: Who,
    pub alias: String,
    pub category: Category,
    /// As they read, each once: the kept one of a combined name, then the one
    /// with the most words.
    pub words: Vec<Arc<str>>,
    pub asked: usize,
    pub replaced: usize,
    pub kept: usize,
    pub belongs: Option<Number>,
}

impl Name {
    pub fn number(&self) -> Option<Number> {
        match self.who {
            Who::Known(number) => Some(number),
            _ => None,
        }
    }
    /// How many places it has here, whatever was decided there.
    pub fn places(&self) -> usize {
        self.asked + self.replaced + self.kept
    }
    pub fn words(&self) -> Arc<str> {
        (self.words.first().cloned()).unwrap_or_else(|| self.alias.as_str().into())
    }
}

#[derive(Default)]
pub(crate) struct Shown {
    /// Raised by each change, for what is derived from this.
    pub revision: u64,
    /// In the order of the text.
    pub places: Vec<Place>,
    /// By category.
    pub names: Vec<Name>,
    /// Whether the text may leave, but for "exclude from AI".
    pub readiness: Readiness,
    pub rows: Vec<Row>,
    by_id: HashMap<u64, usize>,
    by_name: HashMap<u64, Vec<usize>>,
    counts: [usize; 3],
    /// The places Replace all takes, by where they start.
    takes: HashSet<usize>,
}

/// The number of the name with this id, if it has one.
pub(crate) fn number_of(id: u64) -> Option<Number> {
    (id & NO_NUMBER == 0).then_some(id)
}

pub(crate) fn name_id(who: &Who) -> u64 {
    match who {
        Who::Known(number) => *number,
        who => {
            let mut hasher = DefaultHasher::new();
            who.hash(&mut hasher);
            hasher.finish() | NO_NUMBER
        }
    }
}

fn place(one: Mention) -> Place {
    let (flag, kind) = match one.is {
        Is::Asked(_) => (0, Kind::Asked),
        Is::Placed { .. } => (APPLIED_ID, Kind::Replaced),
        Is::Kept => (KEPT_ID, Kind::Kept),
    };
    Place {
        id: flag | one.at.start as u64,
        name: name_id(&one.who),
        at: one.at,
        range: one.range,
        words: one.words.map(Into::into),
        alias: one.alias,
        category: one.category,
        kind,
        placed: match one.is {
            Is::Placed { id, .. } => Some(id),
            _ => None,
        },
        joined: one.joined,
        alone: one.alone,
        blocked: match one.is {
            Is::Asked(proposal) => proposal.blocked,
            _ => None,
        },
    }
}

impl Shown {
    pub fn of(open: &mut OpenDocument, revision: u64) -> Self {
        let mentions = open.mentions();
        let rows = open.rows(&mentions);
        let readiness = match open.is_asked() {
            true => (open.kept_back()).map_or(Readiness::Ready, Readiness::Not),
            false => Readiness::Checking,
        };
        let names = (rows.iter())
            .map(|row| {
                let mut words: Vec<Arc<str>> = Vec::new();
                for one in &row.words {
                    let one = on_one_line(one);
                    if !words.iter().any(|seen| **seen == *one) {
                        words.push(one.into());
                    }
                }
                (row, words)
            })
            .map(|(row, words)| Name {
                id: name_id(&row.who),
                who: row.who.clone(),
                alias: row.alias.clone(),
                category: row.category,
                words,
                asked: row.asked,
                replaced: row.placed,
                kept: row.kept,
                belongs: row.belongs,
            })
            .collect();
        let places: Vec<_> = mentions.into_iter().map(place).collect();
        let takes = Proposal::for_all(open.last_asked().to_vec());
        let mut shown = Self {
            revision,
            takes: takes.into_iter().map(|one| one.range.start).collect(),
            names,
            readiness,
            rows,
            ..Self::default()
        };
        for (at, one) in places.iter().enumerate() {
            shown.by_id.insert(one.id, at);
            shown.by_name.entry(one.name).or_default().push(at);
            shown.counts[one.kind as usize] += 1;
        }
        shown.places = places;
        shown
    }

    pub fn place(&self, id: u64) -> Option<&Place> {
        self.by_id.get(&id).map(|at| &self.places[*at])
    }
    /// The place at `spot`, whatever was decided there.
    pub fn at(&self, spot: Spot) -> Option<&Place> {
        let start = spot.start as u64;
        [start, APPLIED_ID | start, KEPT_ID | start]
            .into_iter()
            .find_map(|id| self.place(id))
    }
    pub fn name(&self, id: u64) -> Option<&Name> {
        self.names.iter().find(|name| name.id == id)
    }
    /// The places of name `id`.
    pub fn of_name(&self, id: u64) -> impl Iterator<Item = &Place> {
        let places = self.by_name.get(&id).into_iter().flatten();
        places.map(|at| &self.places[*at])
    }
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = &Place> {
        self.places.iter().filter(move |place| place.kind == kind)
    }
    pub fn count(&self, kind: Kind) -> usize {
        self.counts[kind as usize]
    }
    pub fn asked(&self) -> usize {
        self.count(Kind::Asked)
    }
    /// The places that Replace all takes: the user decides the others alone.
    pub fn for_all(&self) -> impl Iterator<Item = &Place> {
        self.all(Kind::Asked)
            .filter(|place| self.takes.contains(&place.range.start))
    }
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
    /// Where the name that was `id` before a change is now: at the places it
    /// had.
    pub fn renamed(&self, before: &Self, id: u64) -> u64 {
        if self.by_name.contains_key(&id) {
            return id;
        }
        let mut now = before.of_name(id).filter_map(|place| self.at(place.at));
        now.next().map_or(id, |place| place.name)
    }
}
