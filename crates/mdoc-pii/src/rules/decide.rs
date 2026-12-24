//! What the user decides in one document.
use super::{
    Document, Names, Number, Project, Proposal, Refused, Summary, Whose,
    open::{Mark, Open, Span, What, kept, overlap, real},
    records::{At, Find, Held, Left, Name, Place, PlaceId, State, Used},
    whose::{Asked, Seen},
    words::{self, Text, Words},
};
use crate::Category;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Range,
};

/// The words each name of a document has in it, and whether the user chose
/// the person at all their places.
pub(super) type Standing = BTreeMap<Number, Vec<Held>>;

pub(super) fn standing(open: &Open) -> Standing {
    let mut all = Standing::new();
    for mark in &open.marks {
        let Some(number) = mark.name() else { continue };
        let words = &open.text[mark.range.clone()];
        let held = all.entry(number).or_default();
        match held.iter_mut().find(|held| held.words == words) {
            Some(held) => held.by_hand &= mark.by_hand(),
            None => held.push(Held {
                words: words.to_owned(),
                by_hand: mark.by_hand(),
                added: false,
            }),
        }
    }
    all
}

/// `held` without what is found where the others are known.
pub(super) fn fullest(held: Vec<Held>) -> Vec<Held> {
    let mut kept: Vec<(Held, Words)> = Vec::new();
    for held in held {
        let words = Words::of(&held.words);
        if !kept.iter().any(|(_, known)| known.stands_for(&words)) {
            kept.retain(|(_, known)| !words.stands_for(known));
            kept.push((held, words));
        }
    }
    kept.into_iter().map(|(held, _)| held).collect()
}

/// Whose words the user rejects again by doing this step again: those of a
/// place that is corrected or Not a name in `to`.
fn rejected(from: &Open, to: &Open) -> BTreeSet<Number> {
    if from.text != to.text {
        return BTreeSet::new();
    }
    let no = |mark: &&Mark| mark.corrected() || mark.what == What::Left(Left::NotAName);
    let new = |mark: &&Mark| !from.marks.contains(mark);
    let was = |mark: &Mark| {
        let same = |was: &&Mark| match mark.id() {
            Some(id) => was.id() == Some(id),
            None => was.over(&mark.range),
        };
        from.marks
            .iter()
            .filter(same)
            .filter_map(Mark::name)
            .collect::<Vec<_>>()
    };
    to.marks
        .iter()
        .filter(no)
        .filter(new)
        .flat_map(was)
        .collect()
}

impl Name {
    /// It holds `words` too. Those taken back stay so.
    pub(super) fn know(&mut self, words: Vec<Held>) {
        if std::mem::take(&mut self.taken_back) {
            self.words.clear();
        }
        self.words.extend(words);
        self.words = fullest(std::mem::take(&mut self.words));
    }
}

/// What becomes of words that a commit leaves standing nowhere.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lost {
    /// The name keeps them.
    Kept,
    /// Undo took them back.
    Undone,
    /// The user said that they are no name's, or not its words.
    Rejected,
}

impl Project<'_> {
    pub(super) fn seen<'s>(&'s self, id: &str, open: &'s Open) -> Seen<'s> {
        Seen::of(self.names, self.documents, id, open)
    }

    /// One commit in a document: at its end each name keeps the words that
    /// stand nowhere any more; those taken back, only where a copy with them
    /// is out, for its answers.
    fn commit(
        &mut self,
        d: &mut Document,
        lost: Lost,
        change: impl FnOnce(&mut Self, &mut Document, &mut Open) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let mut open = Open::of(&d.state);
        let before = standing(&open);
        change(self, d, &mut open)?;
        self.settle(&d.id, before, Some(&open), lost);
        d.state = open.state(self.names);
        Ok(())
    }

    /// `after`: the document `id` now; none when it left this Project.
    pub(super) fn settle(&mut self, id: &str, before: Standing, after: Option<&Open>, lost: Lost) {
        let taken_back = lost != Lost::Kept;
        let now = after.map(standing).unwrap_or_default();
        let there = || {
            (self.documents.iter().filter(|other| other.document != id))
                .flat_map(|other| &other.places)
                .filter_map(|used| Some((used.number, used.words.as_ref()?)))
        };
        let gone: Vec<(Number, Vec<Held>)> = (before.into_iter())
            .filter(|(number, held)| {
                let here = now.get(number);
                !held
                    .iter()
                    .all(|h| here.is_some_and(|now| now.iter().any(|n| n.words == h.words)))
            })
            .collect();
        if gone.is_empty() {
            return;
        }
        let here = (now.iter()).flat_map(|(n, held)| held.iter().map(|held| (*n, &held.words)));
        let stand: Vec<(Number, Words)> = (here.chain(there()))
            .map(|(n, words)| (n, Words::of(words)))
            .collect();
        for (number, mut held) in gone {
            if lost == Lost::Rejected
                && let Some(name) = self.names.0.get_mut(&number)
                && !name.taken_back
            {
                // Also where they were typed over once.
                let here = now.get(&number).into_iter().flatten();
                let here: Vec<&str> = here.map(|held| held.words.as_str()).collect();
                let gone = |w: &str| held.iter().any(|h| h.words == w) && !here.contains(&w);
                name.words.retain(|h| h.added || !gone(&h.words));
            }
            let stands = stand.iter().any(|(n, _)| *n == number);
            held.retain(|held| {
                let words = Words::of(&held.words);
                // Somebody else may go, and their words with them.
                let mut own = stand.iter().filter(|(n, _)| *n == number);
                !stands || !taken_back && !own.any(|(_, w)| w.stands_for(&words))
            });
            let sent = || {
                (self.copies.iter().flat_map(|copy| &copy.aliases))
                    .any(|sent| sent.stood.iter().any(|(n, _)| *n == number))
            };
            let Some(name) = self.names.0.get_mut(&number) else {
                continue;
            };
            if held.is_empty() || taken_back && (!name.words.is_empty() || !sent()) {
                continue;
            }
            name.know(held);
            name.taken_back = taken_back;
        }
    }

    /// What `d` asks about: all that stands in the way of
    /// [`Self::let_out`], too.
    pub fn proposals(&self, d: &Document) -> Vec<Proposal> {
        let open = Open::of(&d.state);
        let mut asked = self.seen(&d.id, &open).proposals();
        for proposal in &mut asked {
            proposal.range = d.state.shown(&kept(&d.state, &proposal.range));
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
        for Find { range, category } in finds {
            find(
                &mut open,
                real(&d.state, range.start)..real(&d.state, range.end),
                *category,
            );
        }
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names);
    }

    /// All of `d` was looked through, and `finds` are the names in it.
    pub fn scanned(&self, d: &mut Document, finds: &[Find]) {
        self.found(d, finds);
        d.state.needs_scan = false;
    }

    pub(super) fn note_asked(&self, id: &str, open: &mut Open) {
        let asked = self.seen(id, open).asked();
        for (Span { range, category }, _) in asked {
            open.add_find(range, category);
        }
        decided(open);
    }

    /// The user points at words of `d`: they are asked about, also where they
    /// were left as is, or corrected, before.
    pub fn point(&self, d: &mut Document, range: Range<At>, category: Category) {
        let mut open = Open::of(&d.state);
        let at = real(&d.state, range.start)..real(&d.state, range.end);
        for mark in open.marks.iter_mut().filter(|mark| mark.over(&at)) {
            if let What::Name { corrected, .. } = &mut mark.what {
                *corrected = false;
            }
        }
        decide_anew(&mut open, &at);
        find(&mut open, at, category);
        self.note_asked(&d.id, &mut open);
        d.state = open.state(self.names);
    }

    /// The user accepts `proposals`, which [`Self::proposals`] gave for `d`
    /// as it is. One that no alias can replace stays.
    pub fn accept(&mut self, d: &mut Document, proposals: &[Proposal]) -> Result<(), Refused> {
        self.commit(d, Lost::Kept, |project, d, open| {
            let mut made: HashMap<&str, Number> = HashMap::new();
            let places: Vec<Range<usize>> = (proposals.iter())
                .map(|p| real(&d.state, p.range.start.into())..real(&d.state, p.range.end.into()))
                .collect();
            for (p, range) in proposals.iter().zip(places) {
                if p.blocked.is_some() {
                    continue;
                }
                let number = match &p.whose {
                    Whose::Known(number) => *number,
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
            decided(open);
            Ok(())
        })
    }

    /// The user says whose the words at `range` are, for this place only: an
    /// alias or a proposal. A new alias is [`Self::new_name`]'s first.
    pub fn assign(
        &mut self,
        d: &mut Document,
        range: Range<usize>,
        number: Number,
    ) -> Result<(), Refused> {
        self.names.get(number).ok_or(Refused::Missing)?;
        self.commit(d, Lost::Kept, |project, d, open| {
            let range = d.state.whole(range);
            let range = real(&d.state, range.start.into())..real(&d.state, range.end.into());
            put(d, open, project.names, range, number, true);
            decided(open);
            Ok(())
        })
    }

    /// Words left as they are: proposals, or replaced places. What the user
    /// says is no name was none, and is known nowhere because of this place.
    pub fn leave(
        &mut self,
        d: &mut Document,
        ranges: &[Range<usize>],
        how: Left,
    ) -> Result<(), Refused> {
        let lost = match how {
            Left::NotAName => Lost::Rejected,
            Left::Keep(_) => Lost::Kept,
        };
        self.commit(d, lost, |_, d, open| {
            let ranges: Vec<Range<usize>> = (ranges
                .iter()
                .map(|range| d.state.whole(range.clone())))
            .map(|range| real(&d.state, range.start.into())..real(&d.state, range.end.into()))
            .collect();
            let mut cuts = open.cuts();
            cuts.extend(ranges.iter().flat_map(|at| [at.start, at.end]));
            let text = Text::of(&open.text, &cuts);
            for at in ranges {
                open.marks.retain(|mark| mark.range != at);
                let over: Vec<_> = open.marks.iter().map(|mark| mark.range.clone()).collect();
                let runs = text.runs(&at, &over);
                open.marks.extend(runs.into_iter().map(|range| Mark {
                    range,
                    what: What::Left(how),
                }));
                open.marks.sort_by_key(|mark| mark.range.start);
            }
            decided(open);
            Ok(())
        })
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
        let mut open = Open::of(&d.state);
        let range = real(&d.state, range.start)..real(&d.state, range.end);
        let mut range = words::whole(&open.text, range, &[]);
        if Words::of(&open.text[range.clone()]).is_empty() || !open.marks.iter().any(is_it) {
            return Err(Refused::Missing);
        }
        let was = d.state.clone();
        // The user says nothing of others beside it: they make room as for
        // typed words.
        self.commit(d, Lost::Kept, |project, _, now| {
            let number = open.marks.iter().find(|m| is_it(m)).and_then(Mark::name);
            let own: Vec<Mark> = open.marks.extract_if(.., |m| m.name() == number).collect();
            meet(&mut open, project.names, &mut range);
            open.marks.extend(own);
            open.sort();
            *now = open;
            Ok(())
        })?;
        let done = self.commit(d, Lost::Rejected, |project, d, open| {
            let at = open.marks.iter().position(is_it).ok_or(Refused::Missing)?;
            let mark = open.marks.remove(at);
            let What::Name {
                number, by_hand, ..
            } = mark.what
            else {
                return Err(Refused::Missing);
            };
            open.finds
                .retain(|f| !(mark.range.start <= f.range.start && f.range.end <= mark.range.end));
            meet(open, project.names, &mut range);
            let words = Words::of(&open.text[range.clone()]);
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
                decided(open);
                return Ok(());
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
            decided(open);
            Ok(())
        });
        if done.is_err() {
            d.state = was;
        }
        done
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
            .chain(places.iter().map(|place| Span {
                range: place.range.clone(),
                category,
            }))
            .collect();
        spans.sort_by_key(|find| find.range.start);
        let cut: Vec<Range<usize>> = (places.iter().filter(|place| place.corrected()))
            .map(|place| place.range.clone())
            .collect();
        let mut made: HashMap<String, Number> = HashMap::new();
        for (nth, mut place) in places.into_iter().enumerate() {
            let whose = {
                let mut seen = self.seen(&d.id, open);
                seen.full = full.clone();
                seen.text.corrected.extend(cut.iter().cloned());
                let words = Words::of(&open.text[place.range.clone()]);
                let stays = nth == 0 && seen.fits_everywhere(number, &words);
                let asked = Asked::of(&seen, spans.clone());
                let at = asked
                    .spans
                    .iter()
                    .position(|find| find.range == place.range);
                let whose = at.map(|at| asked.whose(at, place.corrected()));
                whose.ok_or(Refused::Missing)?.map_err(|key| (key, stays))
            };
            let one = match whose {
                Ok(one) => one,
                Err((key, stays)) => match made.get(&key) {
                    Some(one) if !stays => *one,
                    _ => {
                        let one = match stays {
                            true => number,
                            false => self.new_name(category, None)?,
                        };
                        made.insert(key, one);
                        one
                    }
                },
            };
            if let What::Name { number, .. } = &mut place.what {
                *number = one;
            }
            open.marks.push(place);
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
        self.commit(d, Lost::Kept, |_, d, open| {
            let (mut start, mut end) = (range.start, range.end);
            let cut = |p: &Range<usize>, start: usize, end: usize| match start < end {
                true => p.start < end && start < p.end,
                false => p.start < start && start < p.end,
            };
            for place in &d.state.places {
                if cut(&place.range, start, end) {
                    (start, end) = (start.min(place.range.start), end.max(place.range.end));
                }
            }
            open.needs_scan |= d.state.text.get(start..end) != Some(new);
            write(
                open,
                real(&d.state, start.into())..real(&d.state, end.into()),
                new,
            );
            Ok(())
        })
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
        let (now, then) = (Open::of(&d.state), Open::of(&state));
        let mut before = standing(&now);
        if undo {
            self.settle(&d.id, before, Some(&then), Lost::Undone);
        } else {
            let no = rejected(&now, &then);
            let again = before
                .extract_if(.., |number, _| no.contains(number))
                .collect();
            self.settle(&d.id, before, Some(&then), Lost::Kept);
            self.settle(&d.id, again, Some(&then), Lost::Rejected);
        }
        d.state = then.state(self.names);
        true
    }

    /// The aliases in `d` as the names have them now; whether any changed. A
    /// rename, a category, Combine and Separate write only the names.
    pub fn refresh(&self, d: &mut Document) -> bool {
        let state = Open::of(&d.state).state(self.names);
        let changed = state != d.state;
        d.state = state;
        changed
    }

    /// What the Project's other documents read of `d`.
    pub fn summary(&self, d: &Document) -> Summary {
        let open = Open::of(&d.state);
        let mut places: Vec<Used> = Vec::new();
        {
            let seen = Seen::of(self.names, &[], &d.id, &open);
            for (at, mark) in open.marks.iter().enumerate() {
                let (number, words, id) = match mark.what {
                    What::Name { number, id, .. } => {
                        (number, Some(open.text[mark.range.clone()].to_owned()), id)
                    }
                    What::Gone { number, id } => (number, None, id),
                    What::Left(_) => continue,
                };
                let (by_hand, teaches) = (mark.by_hand(), seen.teaches[at]);
                let used = Used {
                    number,
                    words,
                    by_hand,
                    teaches,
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

/// A find, widened to whole words.
fn find(open: &mut Open, range: Range<usize>, category: Category) {
    let edges = (open.marks.iter()).flat_map(|mark| [mark.range.start, mark.range.end]);
    let whole = words::whole(&open.text, range, &edges.collect::<Vec<_>>());
    if !Words::of(&open.text[whole.clone()]).is_empty() {
        open.add_find(whole, category);
    }
}

/// The marks at `at` that `which` picks go. They are returned, with what is
/// left of each of them beside it.
fn cut(open: &mut Open, at: &Range<usize>, which: fn(&Mark) -> bool) -> (Vec<Mark>, Vec<Mark>) {
    let (met, kept): (Vec<_>, Vec<_>) =
        (open.marks.drain(..)).partition(|mark| which(mark) && mark.over(at));
    open.marks = kept;
    if (met.iter()).all(|mark| at.start <= mark.range.start && mark.range.end <= at.end) {
        return (met, Vec::new());
    }
    let mut over: Vec<_> = open.marks.iter().map(|mark| mark.range.clone()).collect();
    over.push(at.clone());
    let mut cuts = open.cuts();
    cuts.extend([at.start, at.end]);
    let text = Text::of(&open.text, &cuts);
    let rest = |mark: &Mark| {
        let what = mark.what;
        let runs = text.runs(&mark.range, &over).into_iter();
        runs.map(move |range| Mark { range, what })
    };
    let rest = met.iter().flat_map(rest).collect();
    (met, rest)
}

/// Words left as is are no longer, where they are at `at`.
fn decide_anew(open: &mut Open, at: &Range<usize>) {
    let (_, rest) = cut(open, at, |mark| matches!(mark.what, What::Left(_)));
    open.marks.extend(rest);
    open.sort();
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
            Some(category) if !Words::of(&open.text[mark.range.clone()]).is_empty() => {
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

/// One decision over a place.
fn put(
    d: &mut Document,
    open: &mut Open,
    names: &Names,
    mut range: Range<usize>,
    number: Number,
    by_hand: bool,
) {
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
        corrected: false,
        id,
    };
    open.marks.push(Mark { range, what });
    open.sort();
}

/// A find is what is still to decide.
fn decided(open: &mut Open) {
    if open.finds.is_empty() {
        return;
    }
    let over: Vec<_> = (open.marks.iter())
        .map(|mark| words::Over {
            range: mark.range.clone(),
            replaced: !matches!(mark.what, What::Left(_)),
        })
        .collect();
    let left: Vec<Span> = {
        let text = Text::of(&open.text, &open.cuts());
        open.finds
            .iter()
            .filter(|f| !text.covered(&f.range, &over))
            .cloned()
            .collect()
    };
    open.finds = left;
}

/// `new` over `range` of the real words. No place is cut by it.
fn write(open: &mut Open, range: Range<usize>, new: &str) {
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
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    open.marks = (open.marks.iter())
        .filter(|mark| !cuts(&mark.range))
        .filter_map(|mark| Some((mark, moved(&mark.range)?)))
        .filter(|(mark, now)| {
            // "Ann" left as is that grew into "Annette".
            let grew = mark.range.end == start && word(text[now.end..].chars().next())
                || mark.range.start == end && word(text[..now.start].chars().next_back());
            !matches!(mark.what, What::Left(_)) || !grew
        })
        .map(|(mark, range)| Mark {
            range,
            what: mark.what,
        })
        .collect();
    let edges: Vec<usize> = (open.marks.iter())
        .flat_map(|mark| [mark.range.start, mark.range.end])
        .collect();
    for find in std::mem::take(&mut open.finds) {
        let Some(range) = moved(&find.range).filter(|range| !range.is_empty()) else {
            continue;
        };
        let whole = words::whole(&open.text, range, &edges);
        if open.text[whole.clone()].contains(char::is_alphanumeric) {
            open.add_find(whole, find.category);
        }
    }
    decided(open);
}

impl State {
    /// `range` of the text, with each alias it touches whole.
    pub(super) fn whole(&self, mut range: Range<usize>) -> Range<usize> {
        for Place { range: at, .. } in &self.places {
            if overlap(at, &range) {
                range = range.start.min(at.start)..range.end.max(at.end);
            }
        }
        range
    }

    /// `range` in the text, an alias it touches inside whole.
    pub fn shown(&self, range: &Range<At>) -> Range<usize> {
        let alias = |at: At| {
            self.places
                .iter()
                .find(|p| p.range.start == at.offset && at.inside > 0)
        };
        let end = alias(range.end).map_or(range.end.offset, |place| place.range.end);
        range.start.offset..end
    }
}
