//! What an app shows of a document: each mention, a row for each name, and
//! which names look like one.
use super::OpenDocument;
use crate::{
    may_be::{self, Apart, One, Question, fullness},
    names,
};
use mdoc_pii::{
    Category,
    rules::{Document, Documents, Name, Number, PlaceId, Project, Proposal, State, Whose, goes_by},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
};

/// Of which two names a choice in this document makes no one: all of the one
/// is the other here alone. What the actions do, and the menu says.
pub struct OnlyHere {
    /// Who goes by a full name: two of them are two people.
    full: HashSet<Who>,
    /// Those whose lone word fits two people: whose it is counts only for the
    /// documents that it stands in.
    lone: HashSet<Who>,
    /// Those the user said are two.
    apart: Apart,
}

impl OnlyHere {
    /// `numbers`: who is asked for, in `d` as it is now, `asked` with it, or in
    /// another document of `p`. Nobody of an Unfiled one stands elsewhere.
    pub(super) fn of(
        p: &mut Project<'_>,
        d: &Document,
        asked: &[(Who, Category, String)],
        dismissed: &[(Number, Number)],
        numbers: Vec<Number>,
    ) -> Self {
        let filed = p.id.is_some();
        let mut only = Self {
            full: HashSet::new(),
            lone: HashSet::new(),
            apart: Apart::of(p.names, if filed { dismissed } else { &[] }),
        };
        if !filed {
            return only;
        }
        let mut documents = p.documents.to_vec();
        documents.retain(|one| one.document != d.id);
        documents.push(p.summary(d));
        let with = Project {
            names: &mut *p.names,
            numbers: &mut *p.numbers,
            documents: Documents::of(&documents),
            ..*p
        };
        let is_full = |words: &str, category| fullness(words, category).0 > 1;
        let mut people: Vec<(Who, Vec<String>)> = Vec::new();
        for number in numbers {
            let (mut words, called) = with.listed(&with.names.group(number));
            words.truncate(called);
            let here = asked.iter().filter(
                |(who, ..)| matches!(who, Who::Known(one) if with.names.root(*one) == number),
            );
            words.extend(here.map(|(.., words)| words.clone()));
            let category = with.names.seen(number).map(|(.., category)| category);
            let category = category.unwrap_or(Category::Other);
            if words.iter().any(|words| is_full(words, category)) {
                only.full.insert(Who::Known(number));
            }
            if category == Category::Person {
                people.push((Who::Known(number), words));
            }
        }
        let mut new: HashMap<&Who, Vec<String>> = HashMap::new();
        for (who, category, words) in asked {
            if let Who::New(_) = who {
                only.full
                    .extend(is_full(words, *category).then(|| who.clone()));
                new.entry(who).or_default().push(words.clone());
            }
        }
        people.extend(new.into_iter().map(|(who, words)| (who.clone(), words)));
        // Each once: a long text says a name often.
        let words: BTreeSet<_> = people.iter().flat_map(|(_, words)| words).collect();
        let words: Vec<_> = words.into_iter().map(String::as_str).collect();
        let again = words.iter().zip(p.asked_again(d, &words));
        let again: HashSet<_> = again
            .filter_map(|(words, is)| is.then_some(*words))
            .collect();
        // "Mr Okafor" is a lone surname, too. Daniel Okafor, also called
        // Okafor, is himself.
        let lone = people.iter().filter(|(_, words)| {
            let again = |words: &String| again.contains(words.as_str());
            words.iter().any(again)
                && words
                    .iter()
                    .all(|words| again(words) || !is_full(words, Category::Person))
        });
        only.lone = lone.map(|(who, _)| who.clone()).collect();
        only
    }

    /// Whether it may have `name`, one of `category`, with somebody.
    pub fn any(&self, name: Number, category: Category) -> bool {
        self.full.contains(&Who::Known(name))
            || self.apart.any(name)
            || category == Category::Person && !self.lone.is_empty()
    }

    /// Whether "Same as…" gives `whom` only the places here of `name`.
    pub fn has(&self, name: Number, whom: &Who) -> bool {
        let two = |whom: Number| name != whom && self.apart.has(name, whom);
        self.is_open(name, whom)
            || self.full.contains(&Who::Known(name)) && self.full.contains(whom)
            || matches!(whom, Who::Known(whom) if two(*whom))
    }

    /// The same for an answer to "May be the same": the lone word of the one
    /// fits two people, and other documents still ask whose theirs is.
    pub(super) fn is_open(&self, name: Number, whom: &Who) -> bool {
        self.lone.contains(&Who::Known(name)) || self.lone.contains(whom)
    }
}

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
    /// What it goes by in this document alone, for "May be the same": not the
    /// words of another that the user gave to it.
    pub called: Vec<String>,
    pub asked: usize,
    pub placed: usize,
    pub kept: usize,
    /// Belongs to.
    pub belongs: Option<Number>,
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
        for (range, category) in state.kept(self.last_asked()) {
            let words = state.text[range.clone()].to_owned();
            all.push(Mention {
                at: Spot { start: 0, end: 0 },
                range: range.clone(),
                category,
                alias: String::new(),
                who: Who::Words(words.clone()),
                joined: None,
                alone: false,
                words: Some(words),
                is: Is::Kept,
            });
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

    /// Of whom "Same as…" makes no one, of all names that show. `dismissed`:
    /// the pairs that the user said are two.
    pub fn only_here(&self, dismissed: &[(Number, Number)]) -> OnlyHere {
        let mut known = self.known.clone();
        let shown = known.names().iter().filter(|(_, name)| name.into.is_none());
        let shown = shown.map(|(number, _)| number).collect();
        let (project, asked) = (&mut known.project(), self.asked_of());
        OnlyHere::of(project, &self.document, &asked, dismissed, shown)
    }

    /// The words that are asked about, of which category, and as whose.
    pub(super) fn asked_of(&self) -> Vec<(Who, Category, String)> {
        let asked = self.last_asked().iter();
        let of = asked.map(|proposal| {
            let who = match &proposal.whose {
                Whose::Known(number) => Who::Known(*number),
                Whose::New(key) => Who::New(key.clone()),
            };
            (who, proposal.category, proposal.words.clone())
        });
        of.collect()
    }

    /// What `number` goes by in all but this document.
    fn called_elsewhere(&mut self, number: Number, category: Category) -> Vec<String> {
        let project = self.known.project();
        let known = project.names.get(number).into_iter();
        let held = known.flat_map(Name::known);
        let held = held.map(|held| (held.words.as_str(), held.by_hand));
        let others = (project.documents.iter()).filter(|one| one.document != self.document.id);
        let used = (others.flat_map(|one| &one.places)).filter(|used| used.number == number);
        let used = used.filter_map(|used| Some((used.words.as_deref()?, used.by_hand)));
        let all: Vec<_> = held.chain(used).collect();
        let own = goes_by(&all, Some(category)).into_iter();
        own.map(str::to_owned).collect()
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
            for (number, said) in said {
                // What the others call it says whether a place that the user
                // gave to it here says more of its name, or somebody else's.
                let known = match row.who {
                    Who::Known(root) if !found(said) => {
                        self.called_elsewhere(number.unwrap_or(root), row.category)
                    }
                    _ => Vec::new(),
                };
                let known = known.iter().map(|words| (words.as_str(), false));
                let all: Vec<_> = known.chain(said.iter().copied()).collect();
                let here = |words: &&str| said.iter().any(|(one, _)| one == words);
                let own = goes_by(&all, Some(row.category)).into_iter().filter(here);
                row.called.extend(own.map(str::to_owned));
            }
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

    /// Whom the names of `rows` may be, in all of the Project and here, but for
    /// the pairs that are `apart` and those of `dismissed`.
    pub fn may_be(
        &self,
        rows: &[Row],
        dismissed: &[(Number, Number)],
        apart: &[(Who, Who)],
    ) -> Vec<Question<Who>> {
        let mut known = self.known.clone().without(&self.document.id);
        let list = names::list(&mut known);
        let mut all: Vec<One<Who>> = (may_be::names(&mut known, &list).into_iter())
            .map(|one| One {
                who: Who::Known(one.who),
                category: one.category,
                words: one.words,
                titles: one.titles,
            })
            .collect();
        for row in rows.iter().filter(|row| row.asked + row.placed > 0) {
            match all.iter_mut().find(|one| one.who == row.who) {
                Some(one) => one.words.extend(row.called.iter().cloned()),
                None => all.push(One {
                    who: row.who.clone(),
                    category: row.category,
                    words: row.called.clone(),
                    titles: BTreeSet::new(),
                }),
            }
        }
        // As the Names page has them: of two alike the later one is asked about.
        all.sort_by_key(|one| match one.who {
            Who::Known(number) => number,
            _ => Number::MAX,
        });
        let two = Apart::of(self.known.names(), dismissed);
        let apart = |a: &Who, b: &Who| match (a, b) {
            (Who::Known(a), Who::Known(b)) => two.has(*a, *b),
            _ => (apart.iter()).any(|(c, d)| (a, b) == (c, d) || (a, b) == (d, c)),
        };
        // To read the titles takes long in a long text, and all they can do is
        // take a question away.
        let said: Vec<_> = (all.iter_mut())
            .map(|one| std::mem::take(&mut one.titles))
            .collect();
        let project = known.project();
        let here = |all: &[One<Who>], done: bool| {
            let again = |words: &[&str]| match done {
                true => project.asked_again(&self.document, words),
                false => Vec::new(),
            };
            let mut asked = may_be::questions(all, apart, again);
            asked.retain(|one| rows.iter().any(|row| row.who == one.name));
            asked
        };
        let asked = here(&all, false);
        if asked.is_empty() {
            return asked;
        }
        let mut titles = self.titles();
        for (one, said) in all.iter_mut().zip(said) {
            one.titles = titles.remove(&one.who).unwrap_or_default();
            one.titles.extend(said);
        }
        here(&all, true)
    }
}

impl OpenDocument {
    /// What the titles before each name here say, also of those it only asks
    /// about: as if all of them were replaced.
    fn titles(&self) -> HashMap<Who, BTreeSet<bool>> {
        let asked = self.last_asked();
        let mut document = Document::clone(&self.document);
        let mut known = self.known.clone();
        let mut project = known.project();
        let replaced = project.accept(&mut document, asked).is_ok();
        let numbers: HashMap<_, _> = (document.state.places.iter())
            .map(|place| (place.range.start, place.number))
            .collect();
        let mut new = HashMap::new();
        for one in asked.iter().filter(|_| replaced) {
            if let Whose::New(key) = &one.whose {
                let real = self.state().real(one.at.start)..self.state().real(one.at.end);
                let at = document.state.shown(&document.state.of_real(&real)).start;
                new.extend(numbers.get(&at).map(|number| (*number, key.clone())));
            }
        }
        let mut titles: HashMap<Who, BTreeSet<bool>> = HashMap::new();
        for used in project.summary(&document).places {
            let who = match new.get(&used.number) {
                Some(key) => Who::New(key.clone()),
                None => Who::Known(project.names.root(used.number)),
            };
            titles.entry(who).or_default().extend(used.woman);
        }
        titles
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
