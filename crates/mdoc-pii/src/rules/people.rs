//! What the user does with a name, and a document that moves.
use super::{
    Document, Number, Project, Refused,
    open::{Open, Span, What, overlap, shown},
    records::{Held, Left, Name, Once, Place, PlaceId, Read, Reply, Source, Summary, Wide},
    whose::{Asked, Seen, Wordings, two},
    words::{Text, Words, latin, title},
};
use crate::Category;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Range,
    rc::Rc,
};

/// What a label is made of: Latin letters, its words joined by `_`.
fn clean(typed: &str) -> Result<String, Refused> {
    let words: Vec<String> = (latin(typed).split(|c: char| !c.is_ascii_alphabetic()))
        .filter(|word| !word.is_empty())
        .map(str::to_uppercase)
        .collect();
    match words.is_empty() {
        true => Err(Refused::NoLabel),
        false => Ok(words.join("_")),
    }
}

/// Whether `label` says one of `known`, or a word of a person's name.
fn says_name(label: &str, known: &[(Rc<Words>, Category)]) -> bool {
    let person = |category: &Category| *category == Category::Person;
    (known.iter()).any(|(words, category)| words.say(label, person(category)))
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
        };
        self.names.0.insert(number, name);
        Ok(number)
    }

    /// Which of `words` are a lone word that may be two people, with `d` as it
    /// is now: whose one is counts only in the documents that it stands in, and
    /// each new one asks again.
    pub fn asked_again(&self, d: &Document, words: &[&str]) -> Vec<bool> {
        let open = Open::of(&d.state);
        let seen = self.seen(&d.id, &open);
        let wordings = Wordings::of(&[&seen], &[]);
        let two_fit = |words: &&str| seen.two_fit(&Words::of(words), &wordings);
        words.iter().map(two_fit).collect()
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
                let held = seen.holders(&read, category, title(words), &all);
                let held = self.names.one_of(&held);
                let firm = category == Category::Organization;
                held.or_else(|| seen.firm(&read).filter(|_| firm))
            }
        };
        if let Some(known) = known.filter(|n| self.names.category(*n) == Some(category)) {
            self.hold(known, words);
            return Ok(known);
        }
        let number = self.new_name(category, None)?;
        self.hold(number, words);
        Ok(number)
    }

    pub(super) fn hold(&mut self, number: Number, words: &str) {
        if let Some(name) = self.names.0.get_mut(&number) {
            name.hold(Held {
                words: words.to_owned(),
                by_hand: false,
                from: Source::Added,
            });
        }
    }

    /// What the user typed as a label, if it may be one.
    fn label(&self, typed: &str) -> Result<String, Refused> {
        let label = clean(typed)?;
        let nothing = Open::default();
        match says_name(&label, &self.seen("", &nothing).decided()) {
            true => Err(Refused::KnownWord),
            false => Ok(label),
        }
    }

    /// Which name in `part` of `d` shows a label that says a known name, also
    /// one that was forgotten. A category's own, such as `BANK`, says nobody.
    pub fn label_says(&self, d: &Document, part: &Range<usize>) -> Option<Number> {
        let own = |label: &str| Category::ALL.iter().any(|c| c.token() == label);
        let shown: BTreeSet<(Number, &str)> = (d.state.places.iter())
            .filter(|place| place.range.start < part.end && part.start < place.range.end)
            .filter_map(|place| {
                let (label, _) = d.state.text[place.range.clone()].rsplit_once('_')?;
                Some((self.names.root(place.number), label))
            })
            .filter(|(_, label)| !own(label))
            .collect();
        if shown.is_empty() {
            return None;
        }
        let known = self.seen(&d.id, &Open::of(&d.state)).decided();
        (shown
            .into_iter()
            .find(|(_, label)| says_name(label, &known)))
        .map(|(number, _)| number)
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
        let group: BTreeSet<Number> = self.names.group(number).into_iter().collect();
        let person = self.names.is_person(number);
        let mut said: BTreeSet<String> = (group.iter())
            .filter_map(|number| self.names.get(*number))
            .flat_map(|name| name.words.iter().map(|held| held.words.clone()))
            .collect();
        // An Undo is no more than what one window remembers.
        for d in documents.iter() {
            let open = Open::of(&d.state);
            let held = open.held().filter(|one| group.contains(&one.number));
            said.extend(held.map(|one| one.words));
        }
        for d in documents.iter_mut() {
            self.forget_in(&group, d);
        }
        for reply in replies {
            // One that reads somebody else at its places now keeps that one.
            let heard: HashMap<_, _> = (self.heard(reply).into_iter())
                .map(|(at, number)| (at.start, number))
                .collect();
            let hers = |read: &&mut Read| !read.told && group.contains(&read.number);
            for read in reply.state.names.iter_mut().filter(hers) {
                read.number = *heard.get(&read.at.start).unwrap_or(&read.number);
            }
            reply.forget(&group);
        }
        self.names.0.retain(|number, _| !group.contains(number));
        // Nor does an answer say her in somebody else's words.
        let said: Vec<Words> = said.iter().map(|words| Words::of(words)).collect();
        // Her fullest names: a "Lee" of hers is no other Lee.
        let short = |words: &Words| said.iter().any(|full| words.within(full, person));
        let said: Vec<&Words> = said.iter().filter(|words| !short(words)).collect();
        let hers = |held: &Held| {
            let text = Text::of(&held.words, &[]);
            said.iter()
                .any(|words| !text.occurrences(words, person).is_empty())
        };
        for name in self.names.0.values_mut() {
            (name.words).retain(|held| held.from != Source::Copies || !hers(held));
        }
    }

    /// `gone`, all that are one, go from `d`, which may be what a window has
    /// of it: a name that is no more keeps the alias it shows there.
    pub fn forget_in(&self, gone: &BTreeSet<Number>, d: &mut Document) {
        let mut open = Open::of(&d.state);
        // What it only proposed stays a proposal, also beside her words.
        self.note_asked(&d.id, &mut open);
        let marks: Vec<_> = open.said().map(|mark| mark.range.clone()).collect();
        let rest: Vec<Span> = {
            let text = Text::of(&open.text, &open.cuts());
            let rest = |find: &Span| {
                let category = find.category;
                let runs = text.runs(&find.range, &marks).into_iter();
                runs.map(move |range| Span::new(range, category))
            };
            open.finds.iter().flat_map(rest).collect()
        };
        for Span {
            range, category, ..
        } in rest
        {
            open.add_find(range, category);
        }
        let hers = |n: Number| gone.contains(&n);
        if d.states().any(|state| {
            let mut places = state.places.iter().filter(|p| p.words.is_some());
            places.any(|p| hers(p.number)) || state.once.iter().any(|o| hers(o.number))
        }) {
            d.undo.clear();
            d.redo.clear();
        }
        open.once.retain(|once| !hers(once.number));
        (d.belongs).retain(|contact, person| !hers(*contact) && !hers(*person));
        for at in 0..open.marks.len() {
            let What::Name { number, id, .. } = open.marks[at].what else {
                continue;
            };
            if hers(number) {
                let range = open.marks[at].range.clone();
                open.finds.retain(|find| !overlap(&find.range, &range));
                let alias = self.names.own_alias(number);
                let alias = alias.unwrap_or_else(|| shown(&d.state, number, id));
                open.rewrite(at, &alias, What::Gone { number, id });
            }
        }
        open.drop_lost();
        d.state = open.state(self.names, Some(&d.state));
    }
}

impl Project<'_> {
    /// The document of `d` goes from this Project, deleted or moved: its words
    /// stay known.
    pub fn remove(&mut self, d: &Summary) {
        for one in &d.places {
            if let (Some(words), Some(name)) = (&one.words, self.names.0.get_mut(&one.number)) {
                name.hold(Held {
                    words: words.clone(),
                    by_hand: one.by_hand,
                    from: Source::Gone(d.document.clone()),
                });
            }
        }
    }

    /// `d` goes from this Project to the one of `to`, either perhaps an
    /// Unfiled document's own. It takes its names along, under their numbers,
    /// and its `replies`. Its old Project stays as it was. One whose full name
    /// exactly one person there has is combined with them, as a scan there
    /// would say. In a Project a Keep asks again.
    pub fn move_document(&mut self, to: &mut Project<'_>, d: &mut Document, replies: &[Reply]) {
        let from = self;
        let mut open = Open::of(&d.state);
        let forgotten = forgotten_in(from, d);
        let mine = coming(from, d, replies, &forgotten);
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
        // It is back, with what the user said of its words meanwhile: those
        // taken back stay for the answers here.
        let gone = Source::Gone(d.id.clone());
        let mut were = Vec::new();
        for (number, name) in &mut to.names.0 {
            let words = name.words.extract_if(.., |held| held.from == gone);
            were.extend(words.map(|held| Once {
                number: *number,
                words: held.words,
                by_hand: held.by_hand,
            }));
        }
        to.answers_keep(were, &open);
        let meets = meeting(from, to, d, &open, &groups);
        let here: BTreeSet<Number> = open.held().map(|one| one.number).collect();
        for number in &all {
            let Some(name) = from.names.get(*number) else {
                continue;
            };
            // An Unfiled document's own names come with all they hold. Of the
            // others only answers read more than what stands in it.
            let mut words = name.words.clone();
            if from.id.is_some() {
                if !here.contains(number) && !kept.contains(number) {
                    words.extend(stood(&from.documents, *number));
                } else {
                    words.retain(|held| held.from == Source::Copies);
                }
                if forgotten.contains(number) {
                    // Somebody else of the document is combined into them.
                    words.clear();
                }
                for held in &mut words {
                    held.from = Source::Copies;
                }
            }
            if let Some(there) = to.names.0.get_mut(number) {
                words.into_iter().for_each(|held| there.hold(held));
                continue;
            }
            let mut new = Name {
                words,
                ..name.clone()
            };
            if new.into.is_none() {
                new.into = meets.get(number).copied();
            }
            to.names.0.insert(*number, new);
        }
        match from.id {
            // Its own names went with it.
            None => from.names.0.clear(),
            Some(_) => from.remove(&from.summary(d)),
        }
        if to.id.is_some() {
            let text = Text::of(&open.text, &open.cuts());
            let mut asks = Vec::new();
            let places = open.marks.iter().filter(|mark| mark.name().is_some());
            let places: Vec<_> = places.map(|mark| mark.range.clone()).collect();
            open.marks.retain(|mark| match mark.what {
                What::Left {
                    how: Left::Keep(category),
                    ..
                } => {
                    let all = |wide: &Wide<usize>| {
                        overlap(&mark.range, &wide.range)
                            && text.is_all_of(&mark.range, &wide.range)
                    };
                    let whole = open
                        .wide
                        .iter()
                        .position(|wide| mark.is_rest() && all(wide));
                    // Only a link's address in them was replaced: the name is
                    // all there, and no longer words answer for it.
                    let person = category == Category::Person;
                    let range = match whole {
                        Some(at) => {
                            let name = text.name_in(&open.wide.remove(at).range, person);
                            // What one answer leaves of it waits by itself.
                            let sides = text.sides(&name, &places, category);
                            asks.extend(sides.into_iter().map(|side| (side, category)));
                            name
                        }
                        None => mark.range.clone(),
                    };
                    asks.push((range, category));
                    false
                }
                _ => true,
            });
            for (range, category) in asks {
                open.add_find(range, category);
            }
        }
        d.state = open.state(to.names, Some(&d.state));
    }
}

/// Who stood at the places of `d` that are bare since a Forget, whatever number
/// is there now: by its copies, and by the place itself where none tells. Not
/// those it still has words for, in its Undo too.
fn forgotten_in(from: &Project, d: &Document) -> BTreeSet<Number> {
    let (said, bare): (Vec<&Place>, Vec<&Place>) =
        (d.states().flat_map(|state| &state.places)).partition(|place| place.words.is_some());
    let once = d.states().flat_map(|state| &state.once);
    let said: BTreeSet<Number> = (said.iter().map(|place| place.number))
        .chain(once.map(|once| once.number))
        .collect();
    let ids: BTreeSet<PlaceId> = bare.iter().map(|place| place.id).collect();
    let told = sent_of(from, d).filter(|(_, id)| ids.contains(id));
    (told.map(|(number, _)| *number))
        .chain(bare.iter().map(|place| place.number))
        .filter(|number| !said.contains(number))
        .collect()
}

/// Who stood where in what was sent of `d`.
fn sent_of<'a>(from: &'a Project, d: &'a Document) -> impl Iterator<Item = &'a (Number, PlaceId)> {
    (from.copies.iter())
        .filter(|copy| copy.document.as_ref() == Some(&d.id))
        .flat_map(|copy| &copy.aliases)
        .flat_map(|sent| &sent.stood)
}

/// The names that go along with `d`: those in it, in its Undo, in its replies
/// and in what was sent of it, and an Unfiled document's own. A reply or a copy
/// alone brings nobody of the `forgotten`.
fn coming(
    from: &Project,
    d: &Document,
    replies: &[Reply],
    forgotten: &BTreeSet<Number>,
) -> BTreeSet<Number> {
    let sent = sent_of(from, d).map(|(number, _)| *number);
    let own = (from.names.iter())
        .filter(|(_, name)| from.id.is_none() && !name.words.is_empty())
        .map(|(number, _)| number);
    let placed = d.states().flat_map(|state| &state.places);
    let once = (d.states().flat_map(|state| &state.once)).map(|once| once.number);
    let replied = replies
        .iter()
        .flat_map(Reply::states)
        .flat_map(|state| &state.names);
    (placed
        .filter(|place| place.words.is_some())
        .map(|place| place.number))
    .chain(once)
    .chain(
        (replied.map(|read| read.number))
            .chain(sent)
            .filter(|number| !forgotten.contains(number)),
    )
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
                from: Source::Copies,
            }),
        }
    }
    held
}

/// Whom each of `groups`, by its root, is combined with in `to`, by the
/// number of each of them that is new there.
fn meeting(
    from: &Project,
    to: &Project,
    d: &Document,
    open: &Open,
    groups: &BTreeMap<Number, Vec<Number>>,
) -> BTreeMap<Number, Number> {
    let here = Seen::of(from.names, &from.documents, &d.id, open);
    let nothing = Open::default();
    let mut there = Seen::of(to.names, &to.documents, &d.id, &nothing);
    there.apart = to.apart;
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
    let waits: Vec<_> = here.waits_here().zip(here.titles_here()).collect();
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
                let firm = || (!person).then(|| there.firm(words)).flatten();
                let mut held = match from.names.category(*root) {
                    Some(category) => there.holders(words, category, here.woman(*root), &wordings),
                    None => Vec::new(),
                };
                // The document's own full name comes first, also while it waits
                // to be replaced; but not where somebody else fits, too.
                let woman = here.woman(*root);
                let own: Vec<_> = (waits.iter())
                    .map(|(full, _)| full)
                    .filter(|full| person && words.len() == 1 && words.shortens(full))
                    .map(|full| (full, there.woman_waiting(full, &waits, &wordings)))
                    .filter(|(_, theirs)| !two(woman, *theirs))
                    .map(|(full, theirs)| {
                        let held = there.holders(full, Category::Person, None, &wordings);
                        let one = to.names.one_of(&held);
                        let asked = Asked::of(&there, Vec::new());
                        let alone = !asked.fits_another(words, full, one, theirs, woman);
                        (held, theirs, alone)
                    })
                    .collect();
                if !own.is_empty() && own.iter().all(|(.., alone)| *alone) {
                    let own: Vec<_> = own.into_iter().map(|(held, ..)| held).collect();
                    held = match own.iter().any(Vec::is_empty) {
                        true => Vec::new(),
                        false => own.concat(),
                    };
                } else if !own.is_empty() {
                    let apart = |n| own.iter().any(|(_, one, _)| two(*one, there.woman(n)));
                    held.retain(|n| there.is_open(*n) && !apart(*n));
                }
                if held.is_empty() {
                    held.extend(firm());
                }
                let held: BTreeSet<Number> = (held.into_iter())
                    .map(|n| to.names.root(n))
                    .filter(|n| to.names.category(*n) == from.names.category(*root))
                    .collect();
                doubt |= there
                    .given(words, &wordings)
                    .iter()
                    .any(|n| !held.contains(&to.names.root(*n)));
                doubt |= (open.marks.iter().zip(&here.words))
                    .filter(|(mark, w)| mark.by_hand() && w.same(words))
                    .filter_map(|(mark, w)| Some((mark.name()?, w)))
                    .filter(|(n, w)| words.len() < 2 || here.is_called(*n, w))
                    .any(|(n, _)| from.names.root(n) != *root);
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
    meets
}
