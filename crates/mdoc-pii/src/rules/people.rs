//! What the user does with a name, and a document that moves.
use super::{
    Document, Names, Number, Project, Refused,
    decide::{Lost, fullest, standing},
    open::{Open, Span, What},
    records::{Held, Left, Name, Reply, Summary},
    whose::{Seen, Wordings},
    words::{Text, Words},
};
use crate::Category;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

/// What a label is made of: Latin letters, its words joined by `_`.
fn clean(typed: &str) -> Result<String, Refused> {
    let words: Vec<String> = (typed.split(|c: char| !c.is_ascii_alphabetic()))
        .filter(|word| !word.is_empty())
        .map(str::to_uppercase)
        .collect();
    match words.is_empty() {
        true => Err(Refused::NoLabel),
        false => Ok(words.join("_")),
    }
}

impl Project<'_> {
    /// A new name with a number of its own: New alias, or a place's.
    pub fn new_name(&mut self, category: Category, label: Option<&str>) -> Result<Number, Refused> {
        let label = match label {
            Some(label) => self.label(label)?,
            None => category.token().to_owned(),
        };
        let number = self.numbers.give()?;
        let name = Name {
            label,
            category,
            into: None,
            words: Vec::new(),
            taken_back: false,
        };
        self.names.0.insert(number, name);
        Ok(number)
    }

    /// Add name: a name that stands in no document yet. The one that has these
    /// words in the Project already is that one.
    pub fn add_name(&mut self, category: Category, words: &str) -> Result<Number, Refused> {
        let read = Words::of(words);
        if read.is_empty() {
            return Err(Refused::Missing);
        }
        let nothing = Open::default();
        let known = {
            let seen = self.seen("", &nothing);
            {
                let read = Rc::new(read.clone());
                let all = Wordings::of(&[&seen], std::slice::from_ref(&read));
                self.names.one_of(&seen.holders(&read, &all))
            }
        };
        if let Some(known) = known.filter(|n| self.names.category(*n) == Some(category)) {
            let all = self.seen("", &nothing).known_words();
            // "Lee, Ann" is she, and no text with it is found by "Lee Ann".
            if !all.iter().any(|(words, _)| words.finds(&read)) {
                self.hold(known, words);
            }
            return Ok(known);
        }
        let number = self.new_name(category, None)?;
        self.hold(number, words);
        Ok(number)
    }

    pub(super) fn hold(&mut self, number: Number, words: &str) {
        if let Some(name) = self.names.0.get_mut(&number) {
            name.know(vec![Held {
                words: words.to_owned(),
                by_hand: false,
                added: true,
            }]);
        }
    }

    /// What the user typed as a label, if it may be one.
    fn label(&self, typed: &str) -> Result<String, Refused> {
        let label = clean(typed)?;
        let nothing = Open::default();
        let known = self.seen("", &nothing).known_words();
        match label
            .split('_')
            .any(|part| known.iter().any(|(words, _)| words.say(part)))
        {
            true => Err(Refused::KnownWord),
            false => Ok(label),
        }
    }

    /// The number stays the person's.
    pub fn rename(&mut self, number: Number, label: &str) -> Result<(), Refused> {
        let label = self.label(label)?;
        let root = self.names.root(number);
        self.names.0.get_mut(&root).ok_or(Refused::Missing)?.label = label;
        Ok(())
    }

    /// A label the user didn't choose changes with it.
    pub fn set_category(&mut self, number: Number, category: Category) -> Result<(), Refused> {
        let root = self.names.root(number);
        let name = self.names.0.get_mut(&root).ok_or(Refused::Missing)?;
        if name.label == name.category.token() {
            name.label = category.token().to_owned();
        }
        name.category = category;
        Ok(())
    }

    /// `number` and all that are one with it show as `into` from now on. No
    /// place changes its number.
    pub fn combine(&mut self, number: Number, into: Number) -> Result<(), Refused> {
        let (one, into) = (self.names.root(number), self.names.root(into));
        let (Some(a), Some(b)) = (self.names.category(one), self.names.category(into)) else {
            return Err(Refused::Missing);
        };
        if one == into || a != b {
            return Err(Refused::NotTwoAlike);
        }
        self.names.0.get_mut(&one).ok_or(Refused::Missing)?.into = Some(into);
        Ok(())
    }

    /// `number`, which was combined into another, is itself again.
    pub fn separate(&mut self, number: Number) -> Result<(), Refused> {
        self.names.0.get_mut(&number).ok_or(Refused::Missing)?.into = None;
        Ok(())
    }

    /// For good, with all that `number` is one with: each place says the bare
    /// alias, saved replies read nobody there, and the Undo of each document
    /// that had one of them goes. `documents` and `replies` are all of the
    /// Project's.
    pub fn forget(&mut self, number: Number, documents: &mut [Document], replies: &mut [Reply]) {
        let group = self.names.group(number);
        for d in documents.iter_mut() {
            let mut open = Open::of(&d.state);
            // What it only proposed stays a proposal, also beside her words.
            self.note_asked(&d.id, &mut open);
            let marks: Vec<_> = open.marks.iter().map(|mark| mark.range.clone()).collect();
            let rest: Vec<Span> = {
                let text = Text::of(&open.text, &open.cuts());
                let rest = |find: &Span| {
                    let category = find.category;
                    let runs = text.runs(&find.range, &marks).into_iter();
                    runs.map(move |range| Span { range, category })
                };
                open.finds.iter().flat_map(rest).collect()
            };
            for Span { range, category } in rest {
                open.add_find(range, category);
            }
            let hers = |n: Number| group.contains(&n);
            if d.states().any(|state| {
                state
                    .places
                    .iter()
                    .any(|p| p.words.is_some() && hers(p.number))
            }) {
                d.undo.clear();
                d.redo.clear();
            }
            for at in 0..open.marks.len() {
                let What::Name { number, id, .. } = open.marks[at].what else {
                    continue;
                };
                if let Some(alias) = self.names.own_alias(number).filter(|_| hers(number)) {
                    let range = open.marks[at].range.clone();
                    open.finds
                        .retain(|f| f.range.end <= range.start || range.end <= f.range.start);
                    open.rewrite(at, &alias, What::Gone { number, id });
                }
            }
            d.state = open.state(self.names);
        }
        for reply in replies {
            let hers = |(_, n): &(_, Number)| group.contains(n);
            if reply.states().any(|state| state.names.iter().any(hers)) {
                reply.undo.clear();
                reply.redo.clear();
            }
            reply.state.names.retain(|name| !hers(name));
        }
        self.names.0.retain(|number, _| !group.contains(number));
    }
}

impl Project<'_> {
    /// `d` goes from this Project to the one of `to`, either perhaps an
    /// Unfiled document's own. It takes its names along, under their numbers,
    /// and its `replies`. Its old Project stays as it was. One whose full name
    /// exactly one person there has is combined with them, as a scan there
    /// would say. In a Project a Keep asks again.
    pub fn move_document(&mut self, to: &mut Project<'_>, d: &mut Document, replies: &[Reply]) {
        let from = self;
        let mut open = Open::of(&d.state);
        let mine = coming(from, d, replies);
        // Whom they are combined into comes as a name only.
        let mut kept = BTreeSet::new();
        for number in &mine {
            let mut at = *number;
            while let Some(into) = from.names.get(at).and_then(|name| name.into) {
                kept.insert(into);
                at = into;
            }
        }
        kept.retain(|number| !mine.contains(number));
        let all: BTreeSet<Number> = mine.union(&kept).copied().collect();
        let mut groups: BTreeMap<Number, Vec<Number>> = BTreeMap::new();
        for number in &all {
            groups
                .entry(from.names.root(*number))
                .or_default()
                .push(*number);
        }
        let (meets, been) = meeting(from, to, d, &open, &groups);

        let before = standing(&open);
        // An Unfiled document's own names keep nothing where they were.
        let own = |name: &Name| from.id.is_none() && !name.taken_back;
        for number in &been {
            if let (Some(name), Some(there)) = (from.names.get(*number), to.names.0.get_mut(number))
                && own(name)
                && !name.words.is_empty()
            {
                there.know(name.words.clone());
            }
        }
        for number in all.iter().filter(|number| !been.contains(number)) {
            let Some(name) = from.names.get(*number) else {
                continue;
            };
            let mut new = Name {
                words: match own(name) {
                    true => name.words.clone(),
                    false => Vec::new(),
                },
                taken_back: false,
                ..name.clone()
            };
            if !before.contains_key(number) && !kept.contains(number) {
                // It comes only with what was sent.
                let stood = stood(from.documents, *number);
                new.words = match stood.is_empty() {
                    true => name.words.clone(),
                    false => fullest(stood),
                };
                new.taken_back = name.words.is_empty() || name.taken_back;
            }
            if new.into.is_none() {
                new.into = meets.get(number).copied();
            }
            to.names.0.insert(*number, new);
        }
        match from.id {
            // Its own names went with it.
            None => from.names.0.clear(),
            Some(_) => from.settle(&d.id, before, None, Lost::Kept),
        }
        if to.id.is_some() {
            let mut asks = Vec::new();
            open.marks.retain(|mark| match mark.what {
                What::Left(Left::Keep(category)) => {
                    asks.push((mark.range.clone(), category));
                    false
                }
                _ => true,
            });
            for (range, category) in asks {
                open.add_find(range, category);
            }
        }
        d.state = open.state(to.names);
    }
}

/// The names that go along with `d`: those in it, in its Undo, in its replies
/// and in what was sent of it, and an Unfiled document's own.
fn coming(from: &Project, d: &Document, replies: &[Reply]) -> BTreeSet<Number> {
    let sent = (from.copies.iter())
        .filter(|copy| copy.document.as_ref() == Some(&d.id))
        .flat_map(|copy| &copy.aliases)
        .flat_map(|sent| sent.stood.iter().map(|(number, _)| *number));
    let own = (from.names.iter())
        .filter(|(_, name)| from.id.is_none() && !name.words.is_empty())
        .map(|(number, _)| number);
    let placed = d.states().flat_map(|state| &state.places);
    let replied = replies
        .iter()
        .flat_map(Reply::states)
        .flat_map(|state| &state.names);
    (placed
        .filter(|place| place.words.is_some())
        .map(|place| place.number))
    .chain(replied.map(|(_, number)| *number))
    .chain(sent)
    .chain(own)
    .filter(|number| from.names.get(*number).is_some())
    .collect()
}

/// The words of `number` in these documents.
fn stood(documents: &[Summary], number: Number) -> Vec<Held> {
    let mut held: Vec<Held> = Vec::new();
    for used in documents
        .iter()
        .flat_map(|d| &d.places)
        .filter(|used| used.number == number)
    {
        let Some(words) = &used.words else { continue };
        match held.iter_mut().find(|held| held.words == *words) {
            Some(held) => held.by_hand &= used.by_hand,
            None => held.push(Held {
                words: words.clone(),
                by_hand: used.by_hand,
                added: false,
            }),
        }
    }
    held
}

/// Whom each of `groups`, by its root, is combined with in `to`, by the
/// number of each of them that is new there; and those that have been there.
fn meeting(
    from: &Project,
    to: &Project,
    d: &Document,
    open: &Open,
    groups: &BTreeMap<Number, Vec<Number>>,
) -> (BTreeMap<Number, Number>, BTreeSet<Number>) {
    let here = Seen::of(from.names, from.documents, &d.id, open);
    let nothing = Open::default();
    let there = Seen::of(to.names, to.documents, &d.id, &nothing);
    let been: BTreeSet<Number> = (groups.values().flatten().copied())
        .filter(|number| to.names.get(*number).is_some())
        .collect();
    // A surname that two people of the document have says nothing.
    let shared = |words: &Words, root: Number| {
        words.len() == 1
            && open.marks.iter().zip(&here.words).any(|(mark, full)| {
                mark.name().is_some_and(|n| from.names.root(n) != root)
                    && words.within(full, from.names.is_person(root))
            })
    };
    let wordings = Wordings::of(&[&here, &there], &[]);
    let mut met: Vec<(&Vec<Number>, Option<Number>)> = Vec::new();
    for (root, group) in groups {
        let mut known: BTreeSet<Number> = group
            .iter()
            .filter(|n| been.contains(n))
            .map(|n| to.names.root(*n))
            .collect();
        let mut doubt = false;
        if known.is_empty() && to.id.is_some() {
            let person = from.names.is_person(*root);
            // They are one person, by the fullest names of them all.
            let one = from.names.group(*root);
            let all: Vec<_> = (one.iter().filter_map(|n| here.full.get(n)))
                .flatten()
                .collect();
            // Beside a full name a lone surname says nothing.
            let lone = all.iter().all(|w| w.len() < 2);
            let full = (all.iter().filter(|w| lone || w.len() > 1))
                .filter(|w| !all.iter().any(|other| w.within(other, person)));
            for words in full.filter(|words| !shared(words, *root)) {
                let held: BTreeSet<Number> = (there.holders(words, &wordings).into_iter())
                    .map(|n| to.names.root(n))
                    .filter(|n| to.names.category(*n) == from.names.category(*root))
                    .collect();
                doubt |= there
                    .given(words, &wordings)
                    .iter()
                    .any(|n| !held.contains(&to.names.root(*n)));
                doubt |= (open.marks.iter().zip(&here.words))
                    .filter(|(mark, w)| mark.by_hand() && w.same(words))
                    .any(|(mark, _)| mark.name().map(|n| from.names.root(n)) != Some(*root));
                known.extend(held);
            }
        }
        let one = known
            .first()
            .copied()
            .filter(|_| known.len() == 1 && !doubt);
        met.push((group, one));
    }
    let mut meets = BTreeMap::new();
    for (group, one) in &met {
        let Some(one) = one else { continue };
        // Two people of the document would become one.
        let twice = met.iter().filter(|(_, other)| other == &Some(*one)).count() > 1;
        if twice && !group.iter().any(|n| been.contains(n)) {
            continue;
        }
        meets.extend(
            group
                .iter()
                .filter(|n| !been.contains(n))
                .map(|n| (*n, *one)),
        );
    }
    (meets, been)
}

impl Names {
    /// Whether `number` holds words that the Project knows because of it.
    pub fn remembers(&self, number: Number) -> bool {
        self.get(number)
            .is_some_and(|name| !name.taken_back && !name.words.is_empty())
    }
}
