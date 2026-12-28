//! What an app shows of a document: each mention, a row for each name, and
//! which names look like one.
use super::OpenDocument;
use mdoc_pii::{
    Category,
    merge_hints::{HintIdentity, merge_hints},
    rules::{Left, Number, PlaceId, Proposal, State, Whose, goes_by},
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    sync::Arc,
};

/// Whom a mention is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// A name, the one that others are combined into.
    Known(Number),
    /// Somebody new, by what the proposals call them.
    New(String),
    /// Left as is: these words.
    Words(String),
}

/// Where a mention is in the real words, which no decision changes: the same
/// across Replace, Keep, Undo and Redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Spot {
    pub start: usize,
    pub end: usize,
}

/// A place in the text that has a name, or may have one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub at: Spot,
    pub range: Range<usize>,
    /// The real words; none where somebody was forgotten.
    pub words: Option<String>,
    pub category: Category,
    /// The alias it has or gets; of somebody new only the label.
    pub alias: String,
    pub who: Who,
    /// Its own name, where that was combined into `who`.
    pub joined: Option<Number>,
    /// The user put it under `who`, who has other places too: what is done
    /// with it is for it alone, unless the user says otherwise.
    pub alone: bool,
    pub is: Is,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Is {
    Asked(Proposal),
    /// Replaced.
    Placed {
        id: PlaceId,
        by_hand: bool,
    },
    Kept,
}

/// A name in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub who: Who,
    pub alias: String,
    pub category: Category,
    /// As they stand in the document: first those the name goes by, the kept
    /// one of a combined name and then the fullest first. Where none here is
    /// its own, what the Project calls it comes before them.
    pub words: Vec<String>,
    /// What it goes by in this document alone, for "Looks like …".
    pub called: Vec<String>,
    pub asked: usize,
    pub placed: usize,
    pub kept: usize,
    /// Belongs to.
    pub belongs: Option<Number>,
}

/// Two names that look like one; only the user combines them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub from: Number,
    pub into: Number,
    /// Of `into`: "Looks like …".
    pub words: String,
}

impl OpenDocument {
    /// Every mention, in order. Where [`Self::is_asked`] says no, what it
    /// asks about is as of the last look.
    pub fn mentions(&self) -> Vec<Mention> {
        let (state, names) = (&self.document.state, self.known.names());
        let joined = |number: Number| Some(number).filter(|one| names.root(*one) != *one);
        let known = |number: Number| {
            let root = names.root(number);
            let name = names.get(root);
            (
                Who::Known(root),
                name.map_or(Category::Other, |name| name.category),
            )
        };
        let mut all = Vec::new();
        for place in &state.places {
            let (who, category) = known(place.number);
            all.push(Mention {
                at: Spot { start: 0, end: 0 },
                range: place.range.clone(),
                words: place.words.clone(),
                category,
                alias: state.text[place.range.clone()].to_owned(),
                who,
                joined: joined(place.number),
                alone: false,
                is: Is::Placed {
                    id: place.id,
                    by_hand: place.by_hand,
                },
            });
        }
        for left in &state.left {
            if let Left::Keep(category) = left.how {
                let words = state.text[left.range.clone()].to_owned();
                all.push(Mention {
                    at: Spot { start: 0, end: 0 },
                    range: left.range.clone(),
                    category,
                    alias: String::new(),
                    who: Who::Words(words.clone()),
                    joined: None,
                    alone: false,
                    words: Some(words),
                    is: Is::Kept,
                });
            }
        }
        for proposal in self.last_asked() {
            let ((who, category), alias) = match &proposal.whose {
                Whose::Known(number) => (known(*number), names.alias(*number).unwrap_or_default()),
                Whose::New(key) => (
                    (Who::New(key.clone()), proposal.category),
                    proposal.category.token().to_owned(),
                ),
            };
            all.push(Mention {
                at: Spot { start: 0, end: 0 },
                range: proposal.range.clone(),
                words: Some(proposal.words.clone()),
                category,
                alias,
                who,
                joined: match proposal.whose {
                    Whose::Known(number) => joined(number),
                    Whose::New(_) => None,
                },
                alone: false,
                is: Is::Asked(proposal.clone()),
            });
        }
        let mut places: HashMap<Who, usize> = HashMap::new();
        for one in &all {
            *places.entry(one.who.clone()).or_default() += 1;
        }
        for one in &mut all {
            let by_hand = matches!(one.is, Is::Placed { by_hand: true, .. });
            one.alone = by_hand && (places[&one.who] > 1 || self.elsewhere(&one.who) > 0);
        }
        all.sort_by_key(|one| (one.range.start, one.range.end));
        let starts = to_real(state);
        for one in &mut all {
            let inside = match &one.is {
                Is::Asked(proposal) => proposal.at.start.inside,
                _ => 0,
            };
            let start = starts(one.range.start) + inside;
            // Its words, or the bare alias.
            let len = one.words.as_ref().map_or(one.range.len(), String::len);
            one.at = Spot {
                start,
                end: start + len,
            };
        }
        all
    }

    /// How many other documents of the Project have a place of `who`.
    pub fn elsewhere(&self, who: &Who) -> usize {
        let Who::Known(number) = who else {
            return 0;
        };
        let all = self.known.standing(*number);
        all.filter(|document| *document != self.document.id).count()
    }

    /// The names in `mentions`, by category and then by first mention.
    pub fn rows(&mut self, mentions: &[Mention]) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        /// The words of a row, by the name that has them there, and whether
        /// the user put them under it.
        type Said<'m> = BTreeMap<Option<Number>, Vec<(&'m str, bool)>>;
        let mut said: Vec<Said> = Vec::new();
        let mut at: HashMap<&Who, usize> = HashMap::new();
        for one in mentions {
            let Some(words) = &one.words else {
                continue;
            };
            let at = match at.get(&one.who) {
                Some(at) => *at,
                None => {
                    at.insert(&one.who, rows.len());
                    let belongs = match &one.who {
                        Who::Known(number) => self.document.belongs.get(number).copied(),
                        _ => None,
                    };
                    rows.push(Row {
                        who: one.who.clone(),
                        alias: one.alias.clone(),
                        category: one.category,
                        words: Vec::new(),
                        called: Vec::new(),
                        asked: 0,
                        placed: 0,
                        kept: 0,
                        belongs,
                    });
                    said.push(Said::new());
                    rows.len() - 1
                }
            };
            let row = &mut rows[at];
            match one.is {
                Is::Asked(_) => row.asked += 1,
                Is::Placed { .. } => row.placed += 1,
                Is::Kept => row.kept += 1,
            }
            let by_hand = matches!(one.is, Is::Placed { by_hand: true, .. });
            said[at]
                .entry(one.joined)
                .or_default()
                .push((words, by_hand));
        }
        for (row, said) in rows.iter_mut().zip(&said) {
            let own = |said| goes_by(said, Some(row.category));
            let found = |said: &Vec<(&str, bool)>| said.iter().any(|(_, by_hand)| !by_hand);
            // All that stands here the user put under it, or combined into it:
            // it goes by what the Project calls it.
            let known = match row.who {
                Who::Known(root) if !said.get(&None).is_some_and(found) => {
                    self.known.project().speaker(root, None)
                }
                _ => None,
            };
            // A combined name keeps what it goes by.
            let called = said.values().flat_map(|said| own(said));
            let called: Vec<_> = called.map(|words| (words, false)).collect();
            let mut called = own(&called);
            if let (Who::Known(root), true) = (&row.who, said.len() > 1) {
                let first = |number| own(said.get(&number)?).first().copied();
                // Under its own number, or the one it had before a move.
                let kept = first(None).or_else(|| {
                    let project = self.known.project();
                    let (number, _) = project.speaker(*root, Some(&self.document.id))?;
                    first(Some(number))
                });
                called.sort_by_key(|words| Some(*words) != kept);
            }
            row.called = called.iter().map(|words| (*words).to_owned()).collect();
            row.words.extend(known.map(|(_, words)| words));
            for words in called
                .into_iter()
                .chain(said.values().flatten().map(|(words, _)| *words))
            {
                if !row.words.iter().any(|seen| seen == words) {
                    row.words.push(words.to_owned());
                }
            }
        }
        let order = |row: &Row| Category::ALL.iter().position(|c| *c == row.category);
        rows.sort_by_key(order);
        rows
    }

    /// Names of `rows` that look like one, but for the pairs the user
    /// `dismissed`.
    pub fn hints(&self, rows: &[Row], dismissed: impl Fn(Number, Number) -> bool) -> Vec<Hint> {
        let names: Vec<HintIdentity> = (rows.iter())
            .filter_map(|row| match row.who {
                Who::Known(id) if row.placed + row.asked > 0 => Some(HintIdentity {
                    id,
                    category: row.category,
                    wordings: (row.called.iter()).map(|w| Arc::from(w.as_str())).collect(),
                }),
                _ => None,
            })
            .collect();
        let hints = merge_hints(&names).into_iter();
        hints
            .filter(|hint| !dismissed(hint.from, hint.into))
            .map(|hint| Hint {
                from: hint.from,
                into: hint.into,
                words: hint.wording.to_string(),
            })
            .collect()
    }
}

/// Where a position of the text is in the real words; never asked inside a
/// place.
pub(super) fn to_real(state: &State) -> impl Fn(usize) -> usize + use<> {
    let mut longer = 0isize;
    let ends: Vec<(usize, isize)> = (state.places.iter())
        .map(|place| {
            let words = place.words.as_ref().map_or(place.range.len(), String::len);
            longer += words as isize - place.range.len() as isize;
            (place.range.end, longer)
        })
        .collect();
    move |at| {
        let before = ends[..ends.partition_point(|(end, _)| *end <= at)].last();
        at.wrapping_add_signed(before.map_or(0, |(_, longer)| *longer))
    }
}
