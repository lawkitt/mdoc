//! What the user decides in one document.
use super::{
    Document, Names, Number, Project, Proposal, Refused, Summary, Whose,
    firm::has_form,
    intake::lines_of_no_name,
    open::{Mark, Open, Span, What, kept, overlap, real},
    records::{At, Find, Held, Left, LeftAsIs, Once, Place, PlaceId, Source, State, Used, Wide},
    whose::{Asked, Documents, Seen},
    words::{self, Breaks, ByPlace, Decisions, Text, Words},
};
use crate::Category;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
use unicode_normalization::char::is_combining_mark;

/// Words that the user says are not what a document has them for.
enum Rejected {
    /// Not this name's.
    Of(Number, String),
    /// Nobody's.
    NoName(Words),
}

impl Open {
    /// Each name in it with its words: of its places, and those that were
    /// there once.
    pub fn held(&self) -> impl Iterator<Item = Once> {
        let placed = self.marks.iter().filter_map(|mark| {
            Some(Once {
                number: mark.name()?,
                words: self.text[mark.range.clone()].to_owned(),
                by_hand: mark.by_hand(),
            })
        });
        placed.chain(self.once.iter().cloned())
    }

    /// What stood at the places of `was` and does so no more stays known, but
    /// for the words that the user `rejected`.
    fn keep(&mut self, was: &Self, rejected: &[Rejected], names: &Names) {
        let no = |number: Number, words: &str| {
            rejected.iter().any(|one| match one {
                Rejected::Of(n, w) => w == words && names.root(*n) == names.root(number),
                Rejected::NoName(w) => w.same(&Words::of(words)),
            })
        };
        self.once.retain(|once| !no(once.number, &once.words));
        let now: HashMap<PlaceId, &str> = (self.marks.iter())
            .filter_map(|mark| Some((mark.id()?, &self.text[mark.range.clone()])))
            .collect();
        let mut gone: Vec<Once> = Vec::new();
        for mark in &was.marks {
            let (Some(number), Some(id)) = (mark.name(), mark.id()) else {
                continue;
            };
            let words = &was.text[mark.range.clone()];
            if now.get(&id) != Some(&words) && !no(number, words) {
                gone.push(Once {
                    number,
                    words: words.to_owned(),
                    by_hand: mark.by_hand(),
                });
            }
        }
        for one in gone {
            let same = |o: &&mut Once| o.number == one.number && o.words == one.words;
            match self.once.iter_mut().find(same) {
                Some(once) => once.by_hand &= one.by_hand,
                None => self.once.push(one),
            }
        }
    }
}

impl Open {
    /// Where an alias can take the place of each of `ranges`, which may be one
    /// already, or why none can.
    fn take_alias(&self, ranges: Vec<Range<usize>>) -> Vec<Result<Range<usize>, Refused>> {
        let text = Text::of(&self.text, &self.cuts());
        let taken = ranges.into_iter().map(|range| {
            let there = |mark: &Mark| mark.name().is_some() && mark.range == range;
            match self.marks.iter().any(there) {
                true => Ok(range),
                false => text.takes_alias(&range).map_err(Refused::InText),
            }
        });
        taken.collect()
    }
}

impl Project<'_> {
    pub(super) fn seen<'s>(&'s self, id: &str, open: &'s Open) -> Seen<'s> {
        let mut seen = Seen::of(self.names, &self.documents, id, open);
        seen.project = self.id;
        seen.apart = self.apart;
        seen
    }

    /// One commit in a document. `change` returns what the user rejects.
    fn commit(
        &mut self,
        d: &mut Document,
        change: impl FnOnce(&mut Self, &mut Document, &mut Open) -> Result<Vec<Rejected>, Refused>,
    ) -> Result<(), Refused> {
        let was = Open::of(&d.state);
        let mut open = was.clone();
        let rejected = change(self, d, &mut open)?;
        open.keep(&was, &rejected, self.names);
        self.answers_keep(was.held(), &open);
        d.state = open.state(self.names, Some(&d.state));
        Ok(())
    }

    /// Words that the user took back between `was` and `now` stay with their
    /// name for the answers, if a copy with it is out.
    pub(super) fn answers_keep(&mut self, was: impl IntoIterator<Item = Once>, now: &Open) {
        let now: Vec<Once> = now.held().collect();
        let here =
            |one: &Once| (now.iter()).any(|n| n.number == one.number && n.words == one.words);
        for one in was.into_iter().filter(|one| !here(one)) {
            let mut sent = self.copies.iter().flat_map(|copy| &copy.aliases);
            if sent.any(|sent| sent.stood.iter().any(|(n, _)| *n == one.number))
                && let Some(name) = self.names.0.get_mut(&one.number)
            {
                name.hold(Held {
                    words: one.words,
                    by_hand: one.by_hand,
                    from: Source::Copies,
                });
            }
        }
    }

    /// `d` was stored as `was` and is stored again: words that went from it
    /// meanwhile, by an Undo, stay with their name for the answers.
    pub fn saved(&mut self, was: &Document, d: &Document) {
        self.answers_keep(Open::of(&was.state).held(), &Open::of(&d.state));
    }

    /// What `d` asks about: all that stands in the way of
    /// [`Self::let_out`], too.
    pub fn proposals(&self, d: &Document) -> Vec<Proposal> {
        let open = Open::of(&d.state);
        let mut asked = self.seen(&d.id, &open).proposals();
        for proposal in &mut asked {
            proposal.at = kept(&d.state, &proposal.range);
            proposal.range = d.state.shown(&proposal.at);
        }
        asked
    }

    /// Names were found in `d`, perhaps in a part of it. Every place they reach in
    /// it is asked about from now on, whatever happens to the others.
    pub fn found(&self, d: &mut Document, finds: &[Find]) {
        let mut open = Open::of(&d.state);
        // Undo brings back a text in which nobody found these.
        if !finds.is_empty() {
            for other in d.undo.iter_mut().chain(&mut d.redo) {
                other.needs_scan = true;
            }
        }
        let there: Vec<Range<usize>> = (finds.iter())
            .map(|find| real(&d.state, find.range.start)..real(&d.state, find.range.end))
            .collect();
        give_way(&mut open, finds, &there);
        let breaks = Breaks::new();
        for (at, Find { category, .. }) in there.iter().zip(finds) {
            find(
                &mut open,
                at.clone(),
                *category,
                words::widened,
                true,
                &breaks,
            );
        }
        self.drop_halves(&d.id, &mut open, &there);
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names, Some(&d.state));
    }

    /// All of `d` was looked through, and `finds` are the names in it.
    pub fn scanned(&self, d: &mut Document, finds: &[Find]) {
        self.found(d, finds);
        d.state.needs_scan = false;
    }

    /// `finds` that are halves of a name that was left go with it.
    fn drop_halves(&self, id: &str, open: &mut Open, finds: &[Range<usize>]) {
        let halves = self.seen(id, open).answered_halves(finds);
        open.finds.retain(|find| !halves.contains(&find.range));
    }

    /// What is asked about waits, whatever is decided elsewhere, and says
    /// whether nothing in it was found itself. Returns what did not wait before.
    pub(super) fn note_asked(&self, id: &str, open: &mut Open) -> Vec<Range<usize>> {
        open.leave_aliases();
        let asked: Vec<Span> = {
            let seen = self.seen(id, open);
            let asked = seen.asked().into_iter().map(|(find, _)| find);
            let noted = |find: &Span| !seen.ordinary(find) && !seen.only_s(&find.range);
            asked.filter(noted).collect()
        };
        let mut new = Vec::new();
        let found: Vec<_> = (open.finds.iter().filter(|find| !find.guess))
            .map(|find| find.range.clone())
            .collect();
        let found = ByPlace::of(found.iter());
        for mut find in asked {
            let waited = open.finds.len();
            open.finds.retain(|f| f.range != find.range);
            if open.finds.len() == waited {
                new.push(find.range.clone());
            }
            let raised = found.touched(&find.range).is_empty();
            find.guess = !find.corrected && (find.guess || raised);
            open.finds.push(find);
        }
        decided(open, self.names);
        new
    }

    /// Right before an answer: a name that waits makes its words known, and
    /// what is asked about by them would go with it. No other step needs all: a
    /// replaced name goes on making its words known.
    fn note_all_asked(&self, id: &str, open: &mut Open) {
        let mut noted = HashSet::new();
        loop {
            let new = self.note_asked(id, open).into_iter();
            // Each place is new once, so this ends.
            if new.filter(|at| noted.insert((at.start, at.end))).count() == 0 {
                return;
            }
        }
    }

    /// The user points at words of `d`: they are asked about, also where they
    /// were left as is, or others were the name's, before. Of a find that still
    /// waits, the rest is asked about on its own.
    pub fn point(&self, d: &mut Document, range: Range<At>, category: Category) {
        let mut open = Open::of(&d.state);
        let at = real(&d.state, range.start)..real(&d.state, range.end);
        let breaks = Breaks::new();
        let whole =
            |at: &Range<usize>| words::whole(&open.text, at.clone(), &open.edges(), &breaks);
        // No word is asked about in part: the mark counts for all of it.
        let at = words::uncut(&open.text, &at, &whole(&at));
        // A question's edge in the word is none for the user.
        let names = open.marks.iter().filter(|mark| mark.name().is_some());
        let names = names.flat_map(|mark| [mark.range.start, mark.range.end]);
        let at = Text::of(&open.text, &names.collect::<Vec<_>>()).over_marks(at);
        let whole = whole(&at);
        let len = |at: &Range<usize>| Words::of(&open.text[at.clone()]).len();
        let holds = |find: &Span| {
            let inside = find.range.start <= whole.start && whole.end <= find.range.end;
            inside && (1..len(&find.range)).contains(&len(&whole))
        };
        let waiting = self
            .seen(&d.id, &open)
            .asked()
            .into_iter()
            .map(|(find, _)| find);
        if let Some(waiting) = waiting.into_iter().find(holds) {
            let words = Words::named(&open.text[whole.clone()], Some(category));
            correct_find(&mut open, &waiting, whole, category);
            known_again(&mut open, &words, category);
            self.note_asked(&d.id, &mut open);
            d.state = open.state(self.names, Some(&d.state));
            return;
        }
        let same = open.corrected(&at).then(|| at.clone());
        for mark in open.marks.iter_mut().filter(|mark| mark.over(&at)) {
            if let What::Name { corrected, .. } | What::Left { corrected, .. } = &mut mark.what {
                *corrected = false;
            }
        }
        for find in open.finds.iter_mut().filter(|f| overlap(&f.range, &at)) {
            find.corrected = false;
        }
        // It is what the user says wherever these words are asked about.
        let words = Words::named(&open.text[at.clone()], Some(category));
        let mut there: Vec<Range<usize>> = Vec::new();
        for find in &mut open.finds {
            if words.same(&Words::of(&open.text[find.range.clone()])) {
                find.category = category;
                there.extend((!find.corrected).then(|| find.range.clone()));
            }
        }
        decide_anew(&mut open, &at);
        known_again(&mut open, &words, category);
        there.retain(|range| *range != at);
        for range in there {
            find(&mut open, range, category, words::whole, true, &breaks);
        }
        find(
            &mut open,
            at,
            category,
            words::whole,
            same.is_none(),
            &breaks,
        );
        for find in &mut open.finds {
            find.corrected |= Some(&find.range) == same.as_ref();
        }
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names, Some(&d.state));
    }

    /// The user accepts `proposals`, which [`Self::proposals`] gave for `d`
    /// as it is. One that no alias can replace stays.
    pub fn accept(&mut self, d: &mut Document, proposals: &[Proposal]) -> Result<(), Refused> {
        self.commit(d, |project, d, open| {
            let mut made: HashMap<&str, Number> = HashMap::new();
            let places: Vec<Range<usize>> = (proposals.iter())
                .map(|p| real(&d.state, p.at.start)..real(&d.state, p.at.end))
                .collect();
            for (p, range) in proposals.iter().zip(places) {
                if p.blocked.is_some() {
                    continue;
                }
                let number = match &p.whose {
                    // Somebody may have forgotten them since it was asked.
                    Whose::Known(number) => {
                        project.names.get(*number).ok_or(Refused::Missing)?;
                        *number
                    }
                    Whose::New(key) => match made.get(key.as_str()) {
                        Some(number) => *number,
                        None => {
                            let number = project.new_name(p.category, None)?;
                            made.insert(key, number);
                            number
                        }
                    },
                };
                let by_hand = (open.marks.iter())
                    .any(|m| m.by_hand() && m.name() == Some(number) && m.over(&range));
                put(d, open, project.names, range, number, by_hand);
            }
            decided(open, project.names);
            Ok(Vec::new())
        })
    }

    /// The user says whose the words at `ranges` are, for these places only:
    /// aliases or proposals. A new alias is [`Self::new_name`]'s first. As in
    /// [`Self::accept`], one that no alias can replace stays; where that is
    /// all of them, it is refused.
    pub fn assign(
        &mut self,
        d: &mut Document,
        ranges: &[Range<usize>],
        number: Number,
    ) -> Result<(), Refused> {
        self.names.get(number).ok_or(Refused::Missing)?;
        self.commit(d, |project, d, open| {
            project.note_all_asked(&d.id, open);
            let ranges = (ranges.iter())
                .map(|range| d.state.whole(range.clone()))
                .map(|range| real(&d.state, range.start.into())..real(&d.state, range.end.into()));
            let taken: Vec<_> = open.take_alias(ranges.collect());
            if let Some(Err(why)) = taken.iter().min_by_key(|one| one.is_err()) {
                return Err(*why);
            }
            for range in taken.into_iter().flatten() {
                put(d, open, project.names, range, number, true);
            }
            decided(open, project.names);
            Ok(Vec::new())
        })
    }

    /// Those of `places`, in the real words of `d`, that go with the one at
    /// `first` where the user leaves all of them as they are: the same words,
    /// in any case form, and inside words that were left so only those inside
    /// the same ones.
    pub fn alike(d: &Document, first: &Range<usize>, places: &mut Vec<Range<usize>>) {
        let open = Open::of(&d.state);
        let words = |at: &Range<usize>| Words::of(&open.text[at.clone()]);
        let around = |at: &Range<usize>| open.left_around(at).map(|at| words(&at));
        let (own, its) = (words(first), around(first));
        places.retain(|at| {
            let beside = match (&its, around(at)) {
                (Some(a), Some(b)) => a.same(&b),
                (a, b) => a.is_none() && b.is_none(),
            };
            at == first || beside && own.same(&words(at))
        });
    }

    /// Words left as they are: proposals, or replaced places. A proposal may
    /// end inside an alias, which stays. What the user
    /// says is no name was none, and is known nowhere because of this document.
    pub fn leave(
        &mut self,
        d: &mut Document,
        ranges: &[Range<At>],
        how: Left,
    ) -> Result<(), Refused> {
        let ranges: Vec<Range<usize>> = (ranges.iter())
            .map(|range| real(&d.state, range.start)..real(&d.state, range.end))
            .collect();
        // What the user said of a line before is still said.
        let said: Vec<_> = (Open::of(&d.state).said())
            .filter(|mark| mark.is_left())
            .map(|mark| mark.range.clone())
            .collect();
        self.commit(d, |project, d, open| {
            project.note_all_asked(&d.id, open);
            for at in &ranges {
                let mut left = open.marks.iter().filter(|mark| mark.is_left());
                let inside = left
                    .clone()
                    .any(|mark| mark.leaves(at) && mark.range != *at);
                let beside = left.any(|mark| mark.over(at) && mark.range != *at);
                // A name inside words that are none, or a known one over them.
                if inside
                    || beside
                        && (project.seen(&d.id, open)).is_known(&Words::of(&open.text[at.clone()]))
                {
                    decide_anew(open, at);
                }
            }
            let mut cuts = open.cuts();
            cuts.extend(ranges.iter().flat_map(|at| [at.start, at.end]));
            let text = Text::of(&open.text, &cuts);
            let mut rejected = Vec::new();
            for at in ranges.iter().cloned() {
                let corrected = open.corrected(&at);
                open.marks.retain(|mark| mark.range != at);
                if matches!(how, Left::NotAName(_)) {
                    rejected.push(Rejected::NoName(Words::of(&open.text[at.clone()])));
                }
                let over: Vec<_> = open.marks.iter().map(|mark| mark.range.clone()).collect();
                let mut runs = text.said_runs(&at, &over);
                // An answer that leaves no mark would be asked for again.
                if runs.is_empty() && !over.iter().any(|mark| overlap(mark, &at)) {
                    if at.is_empty() {
                        return Err(Refused::Missing);
                    }
                    runs.push(at.clone());
                }
                // With the dot of "Hart J. M." and the end of "Hart's".
                if let [run] = &mut runs[..]
                    && !over.iter().any(|mark| overlap(mark, &at))
                    && text.is_all_of(run, &at)
                {
                    *run = at.clone();
                }
                let what = What::Left {
                    how,
                    corrected,
                    said_in: (!over.iter().any(|mark| overlap(mark, &at)))
                        .then(|| project.id.unwrap_or_default().to_owned()),
                };
                open.marks.extend(runs.into_iter().map(|range| Mark {
                    range,
                    what: what.clone(),
                }));
                open.marks.sort_by_key(|mark| mark.range.start);
                if over.iter().any(|mark| overlap(mark, &at)) {
                    let said_in = Some(project.id.unwrap_or_default().to_owned());
                    // What was said of them before counts no more.
                    open.wide.retain(|wide| wide.range != at);
                    open.wide.push(Wide {
                        range: at,
                        how,
                        said_in,
                    });
                }
            }
            decided(open, project.names);
            Ok(rejected)
        })?;
        // Another name in the words is a question like any other.
        let mut open = Open::of(&d.state);
        let finds = open.finds.iter().map(|find| find.range.clone());
        let finds: Vec<_> = finds
            .filter(|at| ranges.iter().any(|left| overlap(left, at)))
            .collect();
        self.drop_halves(&d.id, &mut open, &finds);
        // That lines are not one name says nothing of each of them.
        if let Left::NotAName(category) = how {
            let breaks = Breaks::new();
            let whole = ranges.iter().filter(|at| !open.corrected(at));
            let lines: Vec<_> = whole
                .flat_map(|at| {
                    let has =
                        |a: &Range<usize>, b: &Range<usize>| a.start <= b.start && b.end <= a.end;
                    let said: Vec<_> = said
                        .iter()
                        .filter(|one| has(at, one) && *one != at)
                        .collect();
                    let mut lines = lines_of_no_name(&open.text, at, category);
                    lines.retain(|(line, _)| !said.iter().any(|one| has(one, line)));
                    lines
                })
                .collect();
            // As the line has it, with the marks around a firm's name.
            let as_is = |_: &str, line, _: &[usize], _: &Breaks| line;
            for (line, category) in lines {
                find(&mut open, line, category, as_is, false, &breaks);
            }
        }
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names, Some(&d.state));
        Ok(())
    }

    /// The user says which words are the name's at the place `id`, as if a
    /// scan had found those: whose it is, what mdoc put under the same number
    /// in this document, and the same full name there, is decided again.
    pub fn correct(
        &mut self,
        d: &mut Document,
        id: PlaceId,
        range: Range<At>,
    ) -> Result<(), Refused> {
        let is_it = |mark: &Mark| matches!(mark.what, What::Name { id: i, .. } if i == id);
        let open = Open::of(&d.state);
        let range = real(&d.state, range.start)..real(&d.state, range.end);
        let mut others = open.clone();
        others.marks.retain(|mark| !is_it(mark));
        let mut range = words::whole(&open.text, range, &others.edges(), &Breaks::new());
        if Words::of(&open.text[range.clone()]).is_empty() || !open.marks.iter().any(is_it) {
            return Err(Refused::Missing);
        }
        self.commit(d, |project, d, open| {
            project.note_all_asked(&d.id, open);
            let at = open.marks.iter().position(is_it).ok_or(Refused::Missing)?;
            let mark = open.marks.remove(at);
            let What::Name {
                number, by_hand, ..
            } = mark.what
            else {
                return Err(Refused::Missing);
            };
            let was = open.text[mark.range.clone()].to_owned();
            let was = vec![Rejected::Of(number, was)];
            range = (open.take_alias(vec![range]).pop()).ok_or(Refused::Missing)??;
            meet(open, project.names, &mut range);
            if let Some(category) = project.names.category(number) {
                cut_off(open, &mark.range, &range, category, mark.corrected());
            }
            let words = Words::named(&open.text[range.clone()], project.names.category(number));
            let what = What::Name {
                number,
                by_hand,
                corrected: true,
                id,
            };
            let new = Mark { range, what };
            if by_hand {
                open.marks.push(new);
                open.sort();
                decided(open, project.names);
                return Ok(was);
            }
            let text = &open.text;
            let (again, kept): (Vec<_>, Vec<_>) = open.marks.drain(..).partition(|mark| {
                !mark.by_hand()
                    && mark.name().is_some_and(|n| {
                        let alike = project.names.category(n) == project.names.category(number);
                        let same = || Words::of(&text[mark.range.clone()]).same(&words);
                        n == number || words.len() > 1 && alike && same()
                    })
            });
            open.marks = kept;
            project.decide_again(d, open, number, std::iter::once(new).chain(again).collect())?;
            decided(open, project.names);
            Ok(was)
        })
    }

    /// The user says which words of `proposal` are the name's. It stays a
    /// proposal, of those words, and nothing else changes: the same words
    /// elsewhere are asked about as they were.
    pub fn correct_proposal(
        &self,
        d: &mut Document,
        proposal: &Proposal,
        range: Range<At>,
    ) -> Result<(), Refused> {
        let mut open = Open::of(&d.state);
        let was = real(&d.state, proposal.at.start)..real(&d.state, proposal.at.end);
        let range = real(&d.state, range.start)..real(&d.state, range.end);
        let range = words::whole(&open.text, range, &open.edges(), &Breaks::new());
        if Words::of(&open.text[range.clone()]).is_empty() || !overlap(&was, &range) {
            return Err(Refused::Missing);
        }
        self.note_all_asked(&d.id, &mut open);
        correct_find(
            &mut open,
            &Span::new(was, proposal.category),
            range,
            proposal.category,
        );
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names, Some(&d.state));
        Ok(())
    }

    /// Belongs to: `contact` is `person`'s in `d`, or nobody's.
    pub fn set_belongs(
        &self,
        d: &mut Document,
        contact: Number,
        person: Option<Number>,
    ) -> Result<(), Refused> {
        let numbers = person.iter().chain([&contact]);
        if numbers.into_iter().any(|n| self.names.get(*n).is_none()) {
            return Err(Refused::Missing);
        }
        match person {
            Some(person) => d.belongs.insert(contact, person),
            None => d.belongs.remove(&contact),
        };
        Ok(())
    }

    /// Whose each of `places` is now, the corrected one first. It keeps the
    /// number, while that stands in no other document for somebody else.
    fn decide_again(
        &mut self,
        d: &Document,
        open: &mut Open,
        number: Number,
        places: Vec<Mark>,
    ) -> Result<(), Refused> {
        let category = self.names.category(number).ok_or(Refused::Missing)?;
        let (full, asked) = {
            let seen = self.seen(&d.id, open);
            (seen.full.clone(), seen.asked())
        };
        let mut spans: Vec<Span> = (asked.into_iter().map(|(find, _)| find))
            .filter(|find| {
                !places
                    .iter()
                    .any(|place| overlap(&place.range, &find.range))
            })
            .chain(
                places
                    .iter()
                    .map(|place| Span::new(place.range.clone(), category)),
            )
            .collect();
        spans.sort_by_key(|find| find.range.start);
        let cut: Vec<Range<usize>> = (places.iter().filter(|place| place.corrected()))
            .map(|place| place.range.clone())
            .collect();
        let mut made: HashMap<String, Number> = HashMap::new();
        let mut places = places.into_iter();
        let first: Vec<Mark> = places.next().into_iter().collect();
        // The others are read together, beside the corrected one.
        for (corrected, places) in [(true, first), (false, places.collect())] {
            let whose = {
                let mut seen = self.seen(&d.id, open);
                seen.full = full.clone();
                seen.text.corrected.extend(cut.iter().cloned());
                let asked = Asked::of(&seen, spans.clone());
                let whose = |place: &Mark| {
                    let words = Words::of(&open.text[place.range.clone()]);
                    let stays = corrected && seen.fits_everywhere(number, &words);
                    let mut spans = asked.spans.iter();
                    let at = spans.position(|find| find.range == place.range);
                    let whose = asked.whose(at.ok_or(Refused::Missing)?, place.corrected());
                    Ok(whose.map_err(|key| (key, stays)))
                };
                places.iter().map(whose).collect::<Result<Vec<_>, _>>()?
            };
            for (mut place, whose) in places.into_iter().zip(whose) {
                let one = match whose {
                    Ok(one) => one,
                    Err((key, true)) => *made.entry(key).or_insert(number),
                    Err((key, false)) => match made.get(&key) {
                        Some(one) => *one,
                        None => {
                            let one = self.new_name(category, None)?;
                            made.insert(key, one);
                            one
                        }
                    },
                };
                if let What::Name { number, .. } = &mut place.what {
                    *number = one;
                }
                open.marks.push(place);
            }
            open.sort();
        }
        Ok(())
    }

    /// Text typed over `range` of the document's text. An alias it touches
    /// inside goes whole. Words left as is that change are asked about again,
    /// and somebody new may stand in it.
    pub fn edit(
        &mut self,
        d: &mut Document,
        range: Range<usize>,
        new: &str,
    ) -> Result<(), Refused> {
        self.edit_all(d, &[(range, new)], &[])
    }

    /// [`Self::edit`] at several ranges, in order and apart, as one change.
    /// `copied`: text that was in the document before, and where it is again
    /// now, such as a moved paragraph. What stood there stands here too.
    pub fn edit_all(
        &mut self,
        d: &mut Document,
        edits: &[(Range<usize>, &str)],
        copied: &[(Range<usize>, usize)],
    ) -> Result<(), Refused> {
        let was = d.state.clone();
        let mut whole: Vec<(Range<usize>, String)> = Vec::new();
        for (range, new) in edits {
            let range = d.state.touched(range.clone());
            match whole.last_mut().filter(|last| range.start < last.0.end) {
                Some((last, text)) => {
                    last.end = last.end.max(range.end);
                    text.push_str(new);
                }
                None => whole.push((range, (*new).to_owned())),
            }
        }
        // Typed again as it was: what stands there stays.
        whole.retain(|(range, new)| d.state.text.get(range.clone()) != Some(new));
        self.commit(d, |project, d, open| {
            for (Range { start, end }, new) in whole.iter().rev() {
                open.needs_scan = true;
                let start = real(&d.state, (*start).into());
                write(
                    open,
                    start..real(&d.state, (*end).into()),
                    new,
                    project.names,
                );
            }
            Ok(Vec::new())
        })?;
        for (from, to) in copied {
            carry(d, &was, from, *to);
        }
        Ok(())
    }

    /// False when there is nothing to undo.
    pub fn undo(&mut self, d: &mut Document) -> bool {
        self.travel(d, true)
    }

    pub fn redo(&mut self, d: &mut Document) -> bool {
        self.travel(d, false)
    }

    fn travel(&mut self, d: &mut Document, undo: bool) -> bool {
        let (from, to) = match undo {
            true => (&mut d.undo, &mut d.redo),
            false => (&mut d.redo, &mut d.undo),
        };
        let Some(state) = from.pop() else {
            return false;
        };
        to.push(d.state.clone());
        let then = Open::of(&state);
        self.answers_keep(Open::of(&d.state).held(), &then);
        d.state = then.state(self.names, Some(&state));
        true
    }

    /// No new place of `d` gets the id of one that a copy tells of, which may
    /// never have been stored.
    pub fn keep_ids(&self, d: &mut Document) {
        let of_it = |copy: &&super::Copy| copy.document.as_ref() == Some(&d.id);
        let sent = self.copies.iter().filter(of_it).flat_map(|c| &c.aliases);
        let ids = sent.flat_map(|sent| &sent.stood).map(|(_, id)| *id);
        d.given = d.given.max(ids.max().unwrap_or_default());
    }

    /// The aliases in `d` as the names have them now; whether any changed. A
    /// rename, a category, Combine and Separate write only the names.
    pub fn refresh(&self, d: &mut Document) -> bool {
        self.keep_ids(d);
        let state = Open::of(&d.state).state(self.names, Some(&d.state));
        let changed = state != d.state;
        d.state = state;
        changed
    }

    /// What the Project's other documents read of `d`.
    pub fn summary(&self, d: &Document) -> Summary {
        let open = Open::of(&d.state);
        let nobody = Documents::of(&[]);
        let mut places: Vec<Used> = Vec::new();
        let mut titles: HashMap<Number, HashSet<bool>> = HashMap::new();
        {
            let seen = Seen::of(self.names, &nobody, &d.id, &open);
            for (at, mark) in open.marks.iter().enumerate() {
                let (number, words, id) = match mark.what {
                    What::Name { number, id, .. } => {
                        (number, Some(open.text[mark.range.clone()].to_owned()), id)
                    }
                    What::Gone { number, id } => (number, None, id),
                    What::Left { .. } => continue,
                };
                let (by_hand, teaches) = (mark.by_hand(), seen.teaches[at]);
                let may_be_somebody = seen.may_be_somebody[at];
                titles
                    .entry(number)
                    .or_default()
                    .extend(seen.text.woman(&mark.range));
                let used = Used {
                    number,
                    words,
                    by_hand,
                    teaches,
                    may_be_somebody,
                    woman: None,
                    ids: Vec::new(),
                };
                match places.iter_mut().find(|p| {
                    Used {
                        ids: Vec::new(),
                        ..(**p).clone()
                    } == used
                }) {
                    Some(same) => same.ids.push(id),
                    None => places.push(Used {
                        ids: vec![id],
                        ..used
                    }),
                }
            }
        }
        for used in &mut places {
            let said = &titles[&used.number];
            used.woman = said.iter().next().copied().filter(|_| said.len() == 1);
        }
        places.extend(open.once.iter().map(|once| Used {
            number: once.number,
            words: Some(once.words.clone()),
            by_hand: once.by_hand,
            teaches: !once.by_hand,
            may_be_somebody: false,
            woman: None,
            ids: Vec::new(),
        }));
        let mut finds: Vec<(String, Category)> = Vec::new();
        for find in &open.finds {
            let find = (open.text[find.range.clone()].to_owned(), find.category);
            if !finds.contains(&find) {
                finds.push(find);
            }
        }
        Summary {
            document: d.id.clone(),
            places,
            finds,
        }
    }
}

/// A find, widened to whole words. `cut`: two people joined by a word are two.
fn find(
    open: &mut Open,
    range: Range<usize>,
    category: Category,
    whole: fn(&str, Range<usize>, &[usize], &Breaks) -> Range<usize>,
    cut: bool,
    breaks: &Breaks,
) {
    let edges = open.edges();
    let whole = whole(&open.text, range, &edges, breaks);
    let cut = cut && category == Category::Person && !open.corrected(&whole);
    let people = match cut {
        true => words::people(&open.text, whole.clone(), &edges),
        false => vec![whole.clone()],
    };
    if people[..] != [whole.clone()] {
        // Found as one before.
        (open.finds).retain(|find| find.range != whole || find.category != category);
    }
    for one in people {
        if !Words::of(&open.text[one.clone()]).is_empty() {
            open.add_find(one, category);
        }
    }
}

/// The marks at `at` that `which` picks go. They are returned, with what is
/// left of each of them beside it. Nothing is left of longer words that were
/// left, if `at` has all of them but the title: they were said of that name.
fn cut(open: &mut Open, at: &Range<usize>, which: fn(&Mark) -> bool) -> (Vec<Mark>, Vec<Mark>) {
    let (met, kept): (Vec<_>, Vec<_>) =
        (open.marks.drain(..)).partition(|mark| which(mark) && mark.over(at));
    open.marks = kept;
    (open.wide).retain(|wide| wide.range.start < at.start || at.end < wide.range.end);
    let inside = |range: &Range<usize>| at.start <= range.start && range.end <= at.end;
    if met.iter().all(|mark| inside(&mark.range))
        && !open.wide.iter().any(|wide| overlap(&wide.range, at))
    {
        return (met, Vec::new());
    }
    open.wide.extend(met.iter().filter_map(Mark::to_split));
    let mut over: Vec<_> = open.marks.iter().map(|mark| mark.range.clone()).collect();
    over.push(at.clone());
    let mut cuts = open.cuts();
    cuts.extend([at.start, at.end]);
    let text = Text::of(&open.text, &cuts);
    let all_of = |range: &Range<usize>| overlap(range, at) && text.is_all_of(at, range);
    open.wide.retain(|wide| !all_of(&wide.range));
    let rest = |mark: &Mark| {
        let mut what = mark.what.clone();
        if let What::Left { said_in, .. } = &mut what {
            *said_in = None;
        }
        let runs = text.runs(&mark.range, &over).into_iter();
        runs.map(move |range| Mark {
            range,
            what: what.clone(),
        })
    };
    let rest = (met.iter())
        .filter(|mark| !(mark.is_left() && all_of(&mark.range)))
        .flat_map(rest)
        .collect();
    open.drop_lost();
    (met, rest)
}

/// Words left as is are no longer, where they are at `at`.
fn decide_anew(open: &mut Open, at: &Range<usize>) {
    let (_, rest) = cut(open, at, Mark::is_left);
    open.marks.extend(rest);
    open.sort();
}

/// `words` are a name after all: the later choice counts, also where they were
/// none with more words, and of a person where a shorter form was none.
fn known_again(open: &mut Open, words: &Words, category: Category) {
    let person = category == Category::Person;
    let none = |mark: &Mark| {
        let how = match mark.what {
            What::Left { how, .. } => Some(how),
            _ => None,
        };
        matches!(how, Some(Left::NotAName(_)))
    };
    let there = Text::of(&open.text, &open.cuts()).occurrences(words, person);
    for at in there {
        if open.marks.iter().any(|mark| none(mark) && mark.over(&at)) {
            decide_anew(open, &at);
        }
    }
    let text = &open.text;
    // "A Hart" is found by its very words: "A" may be an article.
    let says = |at: &Range<usize>| {
        let left = Words::of(&text[at.clone()]);
        left.within(words, true) || left.same(words)
    };
    (open.marks).retain(|mark| !(person && none(mark) && says(&mark.range)));
    let wide = &mut open.wide;
    wide.retain(|wide| !(person && matches!(wide.how, Left::NotAName(_)) && says(&wide.range)));
    // The "Ms" of "Ms Hart".
    open.drop_lost();
}

/// A new mark at `range` meets the old ones, and they make room: of words
/// left as is the rest stays so, and the rest of a name is asked about. Only
/// a bare alias goes whole. Returned are the places that went.
fn meet(open: &mut Open, names: &Names, range: &mut Range<usize>) -> Vec<PlaceId> {
    for mark in open.marks.iter().filter(|mark| mark.is_gone()) {
        if mark.over(range) {
            *range = range.start.min(mark.range.start)..range.end.max(mark.range.end);
        }
    }
    let (met, rest) = cut(open, range, |_| true);
    for mark in rest {
        match mark.name().and_then(|number| names.category(number)) {
            Some(category)
                if mark.corrected() || !Words::of(&open.text[mark.range.clone()]).nobody() =>
            {
                open.add_find(mark.range, category);
            }
            Some(_) => {}
            None => open.marks.push(mark),
        }
    }
    open.sort();
    let id = |mark: &Mark| match mark.what {
        What::Name { id, .. } => Some(id),
        _ => None,
    };
    met.iter().filter_map(id).collect()
}

/// The words at `range` are the name's in the find `was`, of `category`.
fn correct_find(open: &mut Open, was: &Span, range: Range<usize>, category: Category) {
    let corrected = open.corrected(&was.range);
    decide_anew(open, &range);
    // Another name in it that the user lets go of is still asked about.
    let inside = |at: &Range<usize>| was.range.start <= at.start && at.end <= was.range.end;
    // So is the person in a firm, whichever words are the firm's.
    let hers = |f: &Span| {
        was.category == Category::Organization
            && f.category == Category::Person
            && !f.guess
            && f.range != was.range
            && f.range != range
    };
    (open.finds).retain(|f| hers(f) || !(inside(&f.range) && overlap(&f.range, &range)));
    cut_off(open, &was.range, &range, was.category, corrected);
    // Other words that were corrected are cut, too.
    let (cut, kept): (Vec<_>, Vec<_>) =
        (open.finds.drain(..)).partition(|f| f.corrected && overlap(&f.range, &range));
    open.finds = kept;
    for find in cut {
        cut_off(open, &find.range, &range, find.category, true);
    }
    open.finds.push(Span {
        range,
        category,
        corrected: true,
        guess: false,
    });
}

/// A guess gives way to another name that is found in the middle of it: "Bob
/// Hart" in "Elm Bob Hart Row Ltd", and to two in it: "Daniel Reed" and "Nora
/// Hart". All the words beside them are asked about, too.
fn give_way(open: &mut Open, there: &[Find], at: &[Range<usize>]) {
    let middle = |find: &Span| {
        let whole = |at: &Range<usize>| at.start <= find.range.start && find.range.end <= at.end;
        let other = |(one, at): &(&Find, &Range<usize>)| {
            let name = Words::of(&open.text[(*at).clone()]);
            find.range.start < at.start
                && at.end < find.range.end
                && (one.category != find.category || name.len() > 1)
        };
        let found_again = at.iter().any(whole);
        let in_it = |at: &&Range<usize>| find.range.start <= at.start && at.end <= find.range.end;
        let first = at.iter().filter(in_it).map(|at| at.end).min();
        let two = first.is_some_and(|end| at.iter().filter(in_it).any(|at| end <= at.start));
        find.guess && !found_again && (two || there.iter().zip(at).any(|found| other(&found)))
    };
    let (gone, stay): (Vec<_>, Vec<_>) = open.finds.iter().cloned().partition(middle);
    open.finds = stay;
    for find in gone {
        let mut beside = Text::of(&open.text, &open.cuts()).runs(&find.range, at);
        beside.retain(|side| !words::nothing(&open.text[side.clone()], find.category));
        for name in beside {
            open.add_find(name, find.category);
        }
    }
}

/// The name at `was` is at `range` now: what was cut off may be another one.
/// `all`: the user took words into it before, which may be any word.
fn cut_off(
    open: &mut Open,
    was: &Range<usize>,
    range: &Range<usize>,
    category: Category,
    all: bool,
) {
    let mut over: Vec<_> = open.said().map(|mark| mark.range.clone()).collect();
    over.push(range.clone());
    let mut cuts = open.cuts();
    cuts.extend([was.start, was.end, range.start, range.end]);
    let names = {
        let mut text = Text::of(&open.text, &cuts);
        text.roles = &open.roles;
        match all {
            true => text.runs(was, &over),
            false => text.cut_off(was, &over),
        }
    };
    for name in names {
        if !open.finds.iter().any(|find| find.range == name) {
            open.add_find(name, category);
        }
    }
}

/// One decision over a place.
fn put(
    d: &mut Document,
    open: &mut Open,
    names: &Names,
    mut range: Range<usize>,
    number: Number,
    by_hand: bool,
) {
    let corrected = open.corrected(&range);
    // One place stays that place, whoever is there now.
    let id = match meet(open, names, &mut range)[..] {
        [id] => id,
        _ => {
            d.given += 1;
            d.given
        }
    };
    let what = What::Name {
        number,
        by_hand,
        corrected,
        id,
    };
    open.marks.push(Mark { range, what });
    open.sort();
}

/// A find is what is still to decide. The person found in a replaced firm stays
/// found, as the firm's alias says nothing of them: with "Sabine Müller Ltd"
/// replaced, "Müllers" is still somebody.
fn decided(open: &mut Open, names: &Names) {
    open.leave_aliases();
    if open.finds.is_empty() {
        return;
    }
    let over = Decisions::of(open.over().map(|(over, _)| over).collect());
    let left: Vec<Span> = {
        let text = Text::of(&open.text, &open.cuts());
        open.finds
            .iter()
            .filter(|f| !text.covered(&f.range, &over) || in_firm(open, f, names))
            .cloned()
            .collect()
    };
    open.finds = left;
}

/// Whether a search found a person at `find`, and a firm is replaced over their
/// last word that has others beside it: "Ann Lee" with "Lee Ltd" replaced, too.
fn in_firm(open: &Open, find: &Span, names: &Names) -> bool {
    let (marks, at) = (&open.marks, &find.range);
    let firm = marks.get(marks.partition_point(|mark| mark.range.end < at.end));
    let has = |mark: &Mark| {
        overlap(&mark.range, at) && (mark.range.start < at.start || at.end < mark.range.end)
    };
    find.category == Category::Person
        && !find.guess
        && firm.is_some_and(|mark| {
            let category = mark.name().and_then(|number| names.category(number));
            category == Some(Category::Organization)
                && has(mark)
                && has_form(&open.text[mark.range.clone()])
        })
}

/// What `was` had at `from` is at `to` in `d` too, where the same text is.
fn carry(d: &mut Document, was: &State, from: &Range<usize>, to: usize) {
    let state = &mut d.state;
    let there = to..to + from.len();
    if state.text.get(there.clone()) != was.text.get(from.clone())
        || (state.places.iter()).any(|place| overlap(&place.range, &there))
    {
        return;
    }
    let inside = |at: &Range<usize>| from.start <= at.start && at.end <= from.end;
    let moved = |at: usize| at - from.start + to;
    let moved_range = |at: &Range<usize>| moved(at.start)..moved(at.end);
    for place in was.places.iter().filter(|place| inside(&place.range)) {
        let mut id = place.id;
        if state.places.iter().any(|other| other.id == id) {
            d.given += 1;
            id = d.given;
        }
        let same =
            |once: &Once| once.number == place.number && Some(&once.words) == place.words.as_ref();
        if !was.once.iter().any(same) {
            state.once.retain(|once| !same(once));
        }
        state.places.push(Place {
            range: moved_range(&place.range),
            id,
            ..place.clone()
        });
    }
    state.places.sort_by_key(|place| place.range.start);
    // Moved, words stay as they are; doubled, the user has not said so of both.
    // So only as many answers go along as the edit took.
    let text = [was, &*state].map(|state| Open::of(state).text);
    let mut gone = {
        let still = times(answers(state, &text[1]));
        let gone = |(said, times): (_, usize)| {
            let still = still.get(&said).copied().unwrap_or_default();
            (said, times.saturating_sub(still))
        };
        (times(answers(was, &text[0])).into_iter())
            .map(gone)
            .collect::<HashMap<_, _>>()
    };
    let (left, wide) = answers(was, &text[0]);
    let mut goes = |said| {
        let Some(times) = Option::and_then(said, |said| gone.get_mut(&said)) else {
            return false;
        };
        let goes = *times > 0;
        *times -= usize::from(goes);
        goes
    };
    let at = |at: At| At {
        offset: moved(at.offset),
        ..at
    };
    for find in &was.finds {
        if inside(&was.shown(&find.range)) {
            let range = at(find.range.start)..at(find.range.end);
            (state.finds).retain(|other| other.range != range);
            state.finds.push(Find {
                range,
                ..find.clone()
            });
        }
    }
    state
        .finds
        .sort_by_key(|find| (find.range.start, find.range.end));
    // By the real words: one may end inside an alias.
    let real = |range: &Range<At>| was.real(range.start)..was.real(range.end);
    let around = Around::of(was.wide.iter().map(|wide| real(&wide.range)), |nth, _| {
        inside(&was.shown(&was.wide[nth].range)) && goes(wide[nth])
    });
    let carried: Vec<_> = (was.wide.iter().zip(&around.live))
        .filter(|(_, lives)| **lives)
        .map(|(wide, _)| Wide {
            range: at(wide.range.start)..at(wide.range.end),
            ..wide.clone()
        })
        .collect();
    let there: HashSet<_> = carried.iter().map(|wide| wide.range.clone()).collect();
    state.wide.retain(|wide| !there.contains(&wide.range));
    state.wide.extend(carried);
    let carried: Vec<_> = (was.left.iter().zip(&left))
        .filter(|(left, _)| inside(&left.range))
        .filter(|(left, said)| {
            let words = real(&(left.range.start.into()..left.range.end.into()));
            // One that stays behind takes no other's turn.
            around.lets_live(&words)
                && match left.said_in {
                    Some(_) => goes(**said),
                    // A rest goes with the longer words around it.
                    None => !around.over(&words).is_empty(),
                }
        })
        .map(|(left, _)| LeftAsIs {
            range: moved_range(&left.range),
            ..left.clone()
        })
        .collect();
    let there = ByPlace::of(carried.iter().map(|left| &left.range));
    (state.left).retain(|left| there.touched(&left.range).is_empty());
    state.left.extend(carried);
    state.left.sort_by_key(|left| left.range.start);
}

/// Real words that the user left as they are, what was said, and in which
/// Project; whether something was decided in them since, and whether they stand
/// in longer ones that were left.
type Said<'s> = (&'s str, Left, &'s str, bool, bool);

/// What the user said of each of the words that were left in `state`, and of
/// the longer ones around them, by its real `text`: "Rosa PERSON_1" may be two
/// people. None where nothing is said of them any more.
fn answers<'s>(state: &'s State, text: &'s str) -> (Vec<Option<Said<'s>>>, Vec<Option<Said<'s>>>) {
    let real = |range: Range<At>| text.get(state.real(range.start)..state.real(range.end));
    let inside = |at: &Range<At>| {
        let mut longer = state.wide.iter().map(|wide| &wide.range);
        longer.any(|wide| wide != at && wide.start <= at.start && at.end <= wide.end)
    };
    let left = state.left.iter().map(|left| {
        let at = left.range.start.into()..left.range.end.into();
        let said_in = left.said_in.as_deref()?;
        Some((real(at.clone())?, left.how, said_in, false, inside(&at)))
    });
    let wide = state.wide.iter().map(|wide| {
        let (words, said_in) = (real(wide.range.clone())?, wide.said_in.as_deref()?);
        Some((words, wide.how, said_in, true, inside(&wide.range)))
    });
    (left.collect(), wide.collect())
}

/// How often the user left the same words in the same way.
fn times<'s>(
    (left, wide): (Vec<Option<Said<'s>>>, Vec<Option<Said<'s>>>),
) -> HashMap<Said<'s>, usize> {
    let mut all = HashMap::new();
    for said in left.into_iter().chain(wide).flatten() {
        *all.entry(said).or_default() += 1;
    }
    all
}

/// The longer words that the user left, in an edit. An answer lives as long as
/// the words it was said of, and in longer words as long as those.
struct Around {
    wide: Vec<Range<usize>>,
    by_place: ByPlace,
    live: Vec<bool>,
}

impl Around {
    fn of(
        wide: impl Iterator<Item = Range<usize>>,
        mut lives: impl FnMut(usize, &Range<usize>) -> bool,
    ) -> Self {
        let wide: Vec<_> = wide.collect();
        let mut all = Self {
            by_place: ByPlace::of(wide.iter()),
            live: (wide.iter().enumerate())
                .map(|(nth, at)| lives(nth, at))
                .collect(),
            wide,
        };
        all.live = (all.wide.iter())
            .map(|at| all.over(at).into_iter().all(|nth| all.live[nth]))
            .collect();
        all
    }

    /// Those that have all of `at`.
    fn over(&self, at: &Range<usize>) -> Vec<usize> {
        let mut over = self.by_place.touched(at);
        over.retain(|nth| self.wide[*nth].start <= at.start && at.end <= self.wide[*nth].end);
        over
    }

    /// Whether what was said at `at` does: with others that live, too.
    fn lets_live(&self, at: &Range<usize>) -> bool {
        let over = self.over(at);
        over.is_empty() || over.into_iter().any(|nth| self.live[nth])
    }
}

/// `new` over `range` of the real words. No place is cut by it.
fn write(open: &mut Open, range: Range<usize>, new: &str, names: &Names) {
    let (start, end) = (range.start, range.end);
    let cuts = |x: &Range<usize>| match start < end {
        true => x.start < end && start < x.end,
        false => x.start < start && start < x.end,
    };
    open.text.replace_range(range.clone(), new);
    let later = |at: usize| at + new.len() - (end - start);
    let moved = |x: &Range<usize>| -> Option<Range<usize>> {
        Some(match x {
            x if x.end <= start => x.clone(),
            x if x.start >= end => later(x.start)..later(x.end),
            x if start <= x.start && x.end <= end => return None,
            x if x.start <= start && end <= x.end => x.start..later(x.end),
            x if x.start < start => x.start..start,
            x => start + new.len()..later(x.end),
        })
    };
    let text = &open.text;
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || is_combining_mark(c));
    // "Ann" left as is that grew into "Annette".
    let grew = |was: &Range<usize>, now: &Range<usize>| {
        was.end == start && word(text[now.end..].chars().next())
            || was.start == end && word(text[..now.start].chars().next_back())
    };
    let lost = |at: &Range<usize>| cuts(at) || moved(at).is_none_or(|now| grew(at, &now));
    let around = Around::of(open.wide.iter().map(|wide| wide.range.clone()), |_, at| {
        !lost(at)
    });
    open.marks = (open.marks.iter())
        .filter(|mark| !cuts(&mark.range) && (!mark.is_left() || around.lets_live(&mark.range)))
        .filter_map(|mark| Some((mark, moved(&mark.range)?)))
        .filter(|(mark, now)| !mark.is_left() || !grew(&mark.range, now))
        .map(|(mark, range)| Mark {
            range,
            what: mark.what.clone(),
        })
        .collect();
    open.wide = (std::mem::take(&mut open.wide).into_iter().zip(&around.live))
        .filter_map(|(wide, lives)| {
            if !lives {
                return None;
            }
            let range = moved(&wide.range)?;
            Some(Wide { range, ..wide })
        })
        .collect();
    let edges = open.edges();
    let breaks = Breaks::new();
    let typed = start..start + new.len();
    for find in std::mem::take(&mut open.finds) {
        let Some(range) = moved(&find.range).filter(|range| !range.is_empty()) else {
            continue;
        };
        let whole = words::widened(&open.text, range, &edges, &breaks);
        let inside = find.range.start <= start && end <= find.range.end && cuts(&find.range);
        let left = match inside {
            true => words::typed_into(&open.text, whole, &typed, find.category, &edges),
            false => vec![whole],
        };
        for range in left {
            let range = words::widened(&open.text, range, &edges, &breaks);
            if open.text[range.clone()].contains(char::is_alphanumeric) {
                let corrected = find.corrected && !cuts(&find.range);
                open.finds.push(Span {
                    range,
                    corrected,
                    category: find.category,
                    guess: !corrected && (find.guess || inside),
                });
            }
        }
    }
    decided(open, names);
}

impl State {
    /// `range` of the text, with each alias it touches whole.
    pub fn whole(&self, mut range: Range<usize>) -> Range<usize> {
        for Place { range: at, .. } in &self.places {
            if overlap(at, &range) {
                range = range.start.min(at.start)..range.end.max(at.end);
            }
        }
        range
    }

    /// `range` of the text as an edit of it takes it: what it cuts, or is
    /// inside, whole.
    fn touched(&self, Range { mut start, mut end }: Range<usize>) -> Range<usize> {
        for Place { range: at, .. } in &self.places {
            let cut = match start < end {
                true => at.start < end && start < at.end,
                false => at.start < start && start < at.end,
            };
            if cut {
                (start, end) = (start.min(at.start), end.max(at.end));
            }
        }
        start..end
    }

    /// The words that were kept, and as what. Not those that are `asked` about,
    /// nor a part of longer ones that is: nobody kept that.
    pub fn kept<'s>(
        &'s self,
        asked: &'s [Proposal],
    ) -> impl Iterator<Item = (&'s Range<usize>, Category)> {
        self.left.iter().filter_map(|left| {
            let Left::Keep(category) = left.how else {
                return None;
            };
            let at = &left.range;
            let next = asked.partition_point(|one| one.range.end <= at.start);
            let over = asked.get(next).filter(|one| one.range.start < at.end);
            let is_asked = over.is_some_and(|one| left.said_in.is_none() || one.range == *at);
            (!is_asked).then_some((at, category))
        })
    }

    /// Where `at` is in the document's text with the real words, which no
    /// decision changes.
    pub fn real(&self, at: At) -> usize {
        real(self, at)
    }

    /// Where `range` of the real words is.
    pub fn of_real(&self, range: &Range<usize>) -> Range<At> {
        kept(self, range)
    }

    /// `range` in the text, an alias it touches inside whole.
    pub fn shown(&self, range: &Range<At>) -> Range<usize> {
        let alias = |at: At| {
            let place = || {
                self.places
                    .binary_search_by_key(&at.offset, |p| p.range.start)
            };
            (at.inside > 0).then(place)?.ok().map(|at| &self.places[at])
        };
        let end = alias(range.end).map_or(range.end.offset, |place| place.range.end);
        range.start.offset..end
    }
}
