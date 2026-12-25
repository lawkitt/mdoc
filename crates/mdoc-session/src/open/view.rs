//! What an app shows of a document: each mention, a row for each name, and
//! which names look like one.
use super::OpenDocument;
use mdoc_pii::{
    Category,
    merge_hints::{HintIdentity, merge_hints},
    rules::{Left, Number, PlaceId, Proposal, State, Whose},
};
use std::{collections::HashMap, ops::Range, sync::Arc};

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
    /// As they stand in the document, the first with the most words first.
    pub words: Vec<String>,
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
                    words: Some(words),
                    is: Is::Kept,
                });
            }
        }
        for proposal in self.last_asked() {
            let (who, alias) = match &proposal.whose {
                Whose::Known(number) => {
                    let alias = names.alias(*number).unwrap_or_default();
                    (known(*number).0, alias)
                }
                Whose::New(key) => (Who::New(key.clone()), proposal.category.token().to_owned()),
            };
            all.push(Mention {
                at: Spot { start: 0, end: 0 },
                range: proposal.range.clone(),
                words: Some(proposal.words.clone()),
                category: proposal.category,
                alias,
                who,
                joined: match proposal.whose {
                    Whose::Known(number) => joined(number),
                    Whose::New(_) => None,
                },
                is: Is::Asked(proposal.clone()),
            });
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

    /// The names in `mentions`, by category and then by first mention.
    pub fn rows(&self, mentions: &[Mention]) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let mut at: HashMap<&Who, usize> = HashMap::new();
        for one in mentions.iter().filter(|one| one.words.is_some()) {
            let row = match at.get(&one.who) {
                Some(at) => &mut rows[*at],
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
                        asked: 0,
                        placed: 0,
                        kept: 0,
                        belongs,
                    });
                    let last = rows.len() - 1;
                    &mut rows[last]
                }
            };
            match one.is {
                Is::Asked(_) => row.asked += 1,
                Is::Placed { .. } => row.placed += 1,
                Is::Kept => row.kept += 1,
            }
            let words = one.words.iter().filter(|words| !row.words.contains(words));
            row.words.extend(words.cloned().collect::<Vec<_>>());
        }
        for row in &mut rows {
            let count = |words: &String| words.split_whitespace().count();
            (row.words).sort_by_key(|words| std::cmp::Reverse(count(words)));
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
                    wordings: row.words.iter().map(|w| Arc::from(w.as_str())).collect(),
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
