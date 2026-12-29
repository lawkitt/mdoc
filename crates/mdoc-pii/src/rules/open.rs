//! A document as the rules work on it: its real words, and what was decided
//! about them, in positions of those.
use super::{
    Names,
    records::{At, Find, Left, LeftAsIs, Number, Once, Place, PlaceId, State},
    words::Over,
};
use crate::{Category, wordings::own_aliases};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Open {
    pub text: String,
    /// In order, none over another.
    pub marks: Vec<Mark>,
    pub finds: Vec<Span>,
    pub once: Vec<Once>,
    pub needs_scan: bool,
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    pub range: Range<usize>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum What {
    Name {
        number: Number,
        by_hand: bool,
        corrected: bool,
        id: PlaceId,
    },
    /// The text itself says the alias of someone forgotten.
    Gone { number: Number, id: PlaceId },
    Left {
        how: Left,
        corrected: bool,
        said_in: Option<String>,
    },
}

/// Words and what they may be.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Span {
    pub range: Range<usize>,
    pub category: Category,
    /// The user said that these are the name's words.
    pub corrected: bool,
}

impl Span {
    pub fn new(range: Range<usize>, category: Category) -> Self {
        Self {
            range,
            category,
            corrected: false,
        }
    }
}

pub(super) fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// Whether a find at `range` has to leave out `alias`, which the text says
/// itself. In an address it is a part of that.
pub(super) fn cuts_alias(alias: &Range<usize>, range: &Range<usize>, category: Category) -> bool {
    let inside = range.start <= alias.start && alias.end <= range.end;
    overlap(alias, range) && (named(category) || !inside)
}

/// What may have some of its words in italics or bold.
pub(super) fn named(category: Category) -> bool {
    use Category::{Address, Organization, Person};
    matches!(category, Person | Organization | Address)
}

impl Mark {
    pub fn name(&self) -> Option<Number> {
        match self.what {
            What::Name { number, .. } => Some(number),
            _ => None,
        }
    }
    pub fn id(&self) -> Option<PlaceId> {
        match self.what {
            What::Name { id, .. } | What::Gone { id, .. } => Some(id),
            What::Left { .. } => None,
        }
    }
    pub fn by_hand(&self) -> bool {
        matches!(self.what, What::Name { by_hand: true, .. })
    }
    pub fn corrected(&self) -> bool {
        matches!(
            self.what,
            What::Name {
                corrected: true,
                ..
            } | What::Left {
                corrected: true,
                ..
            }
        )
    }
    pub(crate) fn is_left(&self) -> bool {
        matches!(self.what, What::Left { .. })
    }
    /// Whether all of `range` is in it, left as is.
    pub(crate) fn leaves(&self, range: &Range<usize>) -> bool {
        self.is_left() && self.range.start <= range.start && range.end <= self.range.end
    }
    /// Whether it is what is left of longer words that the user left.
    pub(crate) fn is_rest(&self) -> bool {
        matches!(self.what, What::Left { said_in: None, .. })
    }
    /// What it hides of the names there.
    pub(crate) fn hides(&self) -> Over {
        Over {
            range: self.range.clone(),
            replaced: !self.is_left(),
            rest: self.is_rest(),
        }
    }
    pub(crate) fn is_gone(&self) -> bool {
        matches!(self.what, What::Gone { .. })
    }
    pub fn over(&self, range: &Range<usize>) -> bool {
        overlap(&self.range, range)
    }
}

impl Open {
    pub fn of(state: &State) -> Self {
        let mut open = Self {
            once: state.once.clone(),
            needs_scan: state.needs_scan,
            roles: state.roles.clone(),
            ..Self::default()
        };
        let mut last = 0;
        for place in &state.places {
            open.text.push_str(&state.text[last..place.range.start]);
            let start = open.text.len();
            let (number, id) = (place.number, place.id);
            let what = match &place.words {
                Some(words) => {
                    open.text.push_str(words);
                    let (by_hand, corrected) = (place.by_hand, place.corrected);
                    What::Name {
                        number,
                        by_hand,
                        corrected,
                        id,
                    }
                }
                None => {
                    open.text.push_str(&state.text[place.range.clone()]);
                    What::Gone { number, id }
                }
            };
            open.marks.push(Mark {
                range: start..open.text.len(),
                what,
            });
            last = place.range.end;
        }
        open.text.push_str(&state.text[last..]);
        let real = |at| real(state, at);
        open.marks.extend(state.left.iter().map(|left| Mark {
            range: real(left.range.start.into())..real(left.range.end.into()),
            what: What::Left {
                how: left.how,
                corrected: left.corrected,
                said_in: left.said_in.clone(),
            },
        }));
        open.sort();
        open.finds = (state.finds.iter())
            .map(|find| Span {
                range: real(find.range.start)..real(find.range.end),
                category: find.category,
                corrected: find.corrected,
            })
            .collect();
        open
    }

    /// As it is stored, with the aliases `names` have now. A number without a
    /// name keeps the alias it had in `was`: the words behind it never go into
    /// the text instead.
    pub fn state(&self, names: &Names, was: Option<&State>) -> State {
        let mut state = State {
            once: self.once.clone(),
            needs_scan: self.needs_scan,
            roles: self.roles.clone(),
            ..State::default()
        };
        let mut last = 0;
        for mark in &self.marks {
            state.text.push_str(&self.text[last..mark.range.start]);
            let start = state.text.len();
            let words = &self.text[mark.range.clone()];
            let alias = mark.name().map(|number| {
                let nothing = State::default();
                let was = was.unwrap_or(&nothing);
                let kept = || shown(was, number, mark.id().unwrap_or_default());
                names.alias(number).unwrap_or_else(kept)
            });
            state.text.push_str(alias.as_deref().unwrap_or(words));
            let range = start..state.text.len();
            match mark.what.clone() {
                What::Left {
                    how,
                    corrected,
                    said_in,
                } => state.left.push(LeftAsIs {
                    range,
                    how,
                    corrected,
                    said_in,
                }),
                What::Name {
                    number,
                    by_hand,
                    corrected,
                    id,
                } => {
                    let words = Some(words.to_owned());
                    state.places.push(Place {
                        range,
                        number,
                        words,
                        by_hand,
                        corrected,
                        id,
                    });
                }
                What::Gone { number, id } => state.places.push(Place {
                    range,
                    number,
                    words: None,
                    by_hand: false,
                    corrected: false,
                    id,
                }),
            }
            last = mark.range.end;
        }
        state.text.push_str(&self.text[last..]);
        state.finds = (self.finds.iter())
            .map(|find| Find {
                range: kept(&state, &find.range),
                category: find.category,
                corrected: find.corrected,
            })
            .collect();
        state
    }

    /// The longer words around `at` that the user left as they are, also where
    /// something was said of a part of them since.
    pub fn left_around(&self, at: &Range<usize>) -> Option<Range<usize>> {
        if let Some(mark) = self.marks.iter().find(|mark| mark.leaves(at)) {
            return (mark.range != *at).then(|| mark.range.clone());
        }
        let beside = |a: usize, b: usize| {
            let format = |c: char| c.is_whitespace() || "*_-".contains(c);
            (self.text.get(a..b)).is_some_and(|text| text.chars().all(format))
        };
        let mut all = at.clone();
        let rest = || self.marks.iter().filter(|mark| mark.is_rest());
        for mark in rest().filter(|mark| beside(at.end, mark.range.start)) {
            all.end = mark.range.end;
        }
        for mark in rest().filter(|mark| beside(mark.range.end, at.start)) {
            all.start = mark.range.start;
        }
        (all != *at).then_some(all)
    }

    pub fn sort(&mut self) {
        self.marks.sort_by_key(|mark| mark.range.start);
    }

    pub(crate) fn add_find(&mut self, range: Range<usize>, category: Category) {
        let there = |find: &Span| find.range == range && find.category == category;
        if !self.finds.iter().any(there) {
            self.finds.push(Span::new(range, category));
            self.finds
                .sort_by_key(|find| (find.range.start, find.range.end));
        }
    }

    /// Whether the user said that the words at `at` are the name's.
    pub fn corrected(&self, at: &Range<usize>) -> bool {
        (self.marks.iter()).any(|mark| mark.corrected() && mark.range == *at)
            || (self.finds.iter()).any(|find| find.corrected && find.range == *at)
    }

    /// A find ends before an alias that the text says itself: one inside it
    /// is none, and says nothing of the same word elsewhere.
    pub fn leave_aliases(&mut self) {
        if self.finds.is_empty() {
            return;
        }
        let own = own_aliases(&self.text);
        let around = |at: usize| own.iter().find(|alias| alias.start < at && at < alias.end);
        let text = &self.text;
        self.finds.retain_mut(|Span { range, .. }| {
            if own.contains(range) {
                return false;
            }
            if let Some(alias) = around(range.end) {
                range.end = alias.start.max(range.start);
                range.end = range.start + text[range.clone()].trim_end().len();
            }
            if let Some(alias) = around(range.start) {
                range.start = alias.end.min(range.end);
                range.start = range.end - text[range.clone()].trim_start().len();
            }
            text[range.clone()].contains(char::is_alphanumeric)
        });
    }

    /// Where a word ends whatever stands there: at a decision, and at an alias
    /// that the text says itself.
    pub fn edges(&self) -> Vec<usize> {
        let own = own_aliases(&self.text);
        (self.marks.iter().map(|mark| &mark.range).chain(&own))
            .flat_map(|range| [range.start, range.end])
            .collect()
    }

    /// [`Self::edges`], and those of the finds.
    pub fn cuts(&self) -> Vec<usize> {
        let mut cuts = self.edges();
        cuts.extend((self.finds.iter()).flat_map(|find| [find.range.start, find.range.end]));
        cuts
    }

    /// The words at `mark` say `new` now; everything after them moves along.
    pub fn rewrite(&mut self, mark: usize, new: &str, what: What) {
        let was = self.marks[mark].range.clone();
        self.text.replace_range(was.clone(), new);
        let moved = |at: usize| {
            if at >= was.end {
                at - was.len() + new.len()
            } else {
                at
            }
        };
        for range in (self.marks.iter_mut().map(|mark| &mut mark.range))
            .chain(self.finds.iter_mut().map(|find| &mut find.range))
        {
            *range = moved(range.start)..moved(range.end);
        }
        self.marks[mark] = Mark {
            range: was.start..was.start + new.len(),
            what,
        };
    }
}

/// The alias of `number`, which has no name, as place `id` of `state` has it.
pub(super) fn shown(state: &State, number: Number, id: PlaceId) -> String {
    let place = state.places.iter().find(|place| place.id == id);
    let there = place.map(|place| state.text[place.range.clone()].to_owned());
    there.unwrap_or_else(|| format!("{}_{number}", Category::Other.token()))
}

/// `places` in a text with aliases, each with how long it really is.
fn lengths(state: &State) -> impl Iterator<Item = (&Range<usize>, usize)> {
    (state.places.iter()).map(|place| {
        (
            &place.range,
            place.words.as_ref().map_or(place.range.len(), String::len),
        )
    })
}

/// Where a position of the stored text is in the real words.
pub(super) fn real(state: &State, at: At) -> usize {
    let (mut out, mut last) = (0, 0);
    for (range, len) in lengths(state).take_while(|(range, _)| range.end <= at.offset) {
        out += range.start - last + len;
        last = range.end;
    }
    out + at.offset - last + at.inside
}

/// And back.
pub(super) fn kept(state: &State, range: &Range<usize>) -> Range<At> {
    kept_at(state, range.start)..kept_at(state, range.end)
}

fn kept_at(state: &State, at: usize) -> At {
    let (mut out, mut last) = (0, 0);
    for (range, len) in lengths(state) {
        let start = out + range.start - last;
        if at <= start {
            break;
        }
        if at < start + len {
            return At {
                offset: range.start,
                inside: at - start,
            };
        }
        out = start + len;
        last = range.end;
    }
    At::from(last + at - out)
}
