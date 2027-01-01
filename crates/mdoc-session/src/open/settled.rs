//! What of a document still needs a scan, and what it asks about again, are
//! worked out from its text and from what was found in its paragraphs, each
//! with its real words, so no decision counts as a change. The document
//! changes only through [`Settled`], which works both out after each change:
//! nobody can say that no scan is needed, or forget to ask.
use super::view::to_real;
use mdoc_pii::{
    Category,
    rules::{At, Document, Find, Left, Names, Number, Project, Refused, State, no_name},
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::{Deref, Range},
    sync::Arc,
};

/// Words that are a name, as a range of real words.
type Found = (Range<usize>, Category);

#[derive(Clone)]
pub(super) struct Settled {
    document: Document,
    /// In memory only.
    seen: Arc<HashMap<u64, Seen>>,
    whole: bool,
    /// How many times somebody looked for names.
    looked: u64,
}

/// What is known of a paragraph, by the hash of its real words. Each name is
/// a range of those.
#[derive(Clone, Default)]
struct Seen {
    /// A scan, or the user, looked for every kind of name in it.
    through: bool,
    /// What scans found in it, and the names that stood in it as aliases
    /// then, which no scan can read, with the last look that did. No answer of
    /// the user changes it.
    found: HashMap<Found, u64>,
    /// What stood in it at a decision, or when it was typed into: words that
    /// the user pointed at or left as they are, too.
    stood: HashSet<Found>,
}

/// What a scan, or the user, looked at.
pub(super) struct Sight<'a> {
    /// These ranges of the text; none: all of it.
    pub pieces: Option<&'a [Range<usize>]>,
    /// For every kind of name.
    pub through: bool,
    pub finds: &'a [Find],
}

impl Deref for Settled {
    type Target = Document;

    fn deref(&self) -> &Document {
        &self.document
    }
}

impl Settled {
    /// A document as it is opened.
    pub fn of(project: &Project<'_>, document: Document) -> Self {
        let whole = !document.state.needs_scan;
        let mut seen: HashMap<u64, Seen> = HashMap::new();
        if whole {
            for one in paragraphs(&document) {
                seen.entry(one.hash).or_default().through = true;
            }
        }
        let mut settled = Self {
            document,
            seen: Arc::new(seen),
            whole,
            looked: 0,
        };
        settled.stands(project.names, &paragraphs(&settled.document));
        settled
    }

    /// All of it was looked through once.
    pub fn is_whole(&self) -> bool {
        self.whole
    }

    pub fn looked(&self) -> u64 {
        self.looked
    }

    /// The paragraphs that nobody looked through, as ranges of the text.
    pub fn owed(&self) -> Vec<Range<usize>> {
        let owed = paragraphs(&self.document).into_iter();
        let owed = owed.filter(|one| !self.is_through(one));
        owed.map(|one| one.range).collect()
    }

    fn is_through(&self, one: &Paragraph) -> bool {
        (self.seen.get(&one.hash)).is_some_and(|seen| seen.through)
    }

    /// What the user decided, and the names as they are now. The real words
    /// stay, and nothing is asked about again.
    pub fn decide<T>(
        &mut self,
        project: &Project<'_>,
        decide: impl FnOnce(&Project<'_>, &mut Document) -> T,
    ) -> T {
        let answer = decide(project, &mut self.document);
        let now = paragraphs(&self.document);
        self.settle(project, &now, &[]);
        self.stands(project.names, &now);
        answer
    }

    /// What `stored`, written elsewhere meanwhile, asks about is asked about
    /// here, wherever the words stand.
    pub fn ask_as(&mut self, project: &Project<'_>, stored: &Document) {
        let (place, theirs) = (to_real(&stored.state), stored.real_text());
        let real = |at: At| place(at.offset) + at.inside;
        let here = self.real_text();
        let whole = |at: &Range<usize>| {
            !here[..at.start].ends_with(char::is_alphanumeric)
                && !here[at.end..].starts_with(char::is_alphanumeric)
        };
        let found = stored.state.finds.iter().flat_map(|find| {
            let words = &theirs[real(find.range.start)..real(find.range.end)];
            let there = here.match_indices(words);
            let there = there.map(|(at, _)| at..at + words.len()).filter(whole);
            there.map(|at| (at, find.category))
        });
        let found: Vec<Found> = found.collect();
        let now = paragraphs(&self.document);
        self.settle(project, &now, &found);
        self.stands(project.names, &now);
    }

    /// Undo and Redo, to a `state` left after `looked` looks: what a later one
    /// found is asked about there, too.
    pub fn travel(&mut self, project: &Project<'_>, state: State, looked: u64) {
        let stood = Standing::of(&self.document.state, project.names).names;
        let mut before: HashMap<u64, HashSet<Found>> = HashMap::new();
        for one in paragraphs(&self.document) {
            before.entry(one.hash).or_default().extend(one.own(&stood));
        }
        self.document.state = state;
        let now = paragraphs(&self.document);
        let found = self.found_in(&now, looked);
        self.settle(project, &now, &found);
        // What the user pointed at may be taken back.
        let standing = Standing::of(&self.document.state, project.names);
        let words = self.real_text();
        let seen = Arc::make_mut(&mut self.seen);
        for one in &now {
            if let (Some(seen), Some(before)) = (seen.get_mut(&one.hash), before.get(&one.hash)) {
                seen.stood.retain(|found| {
                    let at = one.real.start + found.0.start..one.real.start + found.0.end;
                    !before.contains(found) || standing.answers(&words, &at)
                });
            }
        }
        self.stands(project.names, &now);
    }

    /// The user typed `edits`; `copied` as in [`Project::edit_all`].
    pub fn edit(
        &mut self,
        project: &mut Project<'_>,
        edits: &[(Range<usize>, &str)],
        copied: &[(Range<usize>, usize)],
    ) -> Result<(), Refused> {
        let was = self.document.clone();
        project.edit_all(&mut self.document, edits, copied)?;
        let (before, now) = (paragraphs(&was), paragraphs(&self.document));
        // One that is typed over is another, also with the same words: what
        // was asked about there went with them.
        let over = |one: &Paragraph| {
            edits.iter().any(|(at, new)| {
                let meets = at.start < one.range.end && one.range.start < at.end;
                meets && was.state.text.get(at.clone()) != Some(*new)
            })
        };
        let same = |(a, b): &(&Paragraph, &Paragraph)| {
            a.hash == b.hash
                && was.state.text[a.range.clone()] == self.document.state.text[b.range.clone()]
                && !over(a)
        };
        let first = before.iter().zip(&now).take_while(same).count();
        let (old, new) = (&before[first..], &now[first..]);
        let last = old.iter().rev().zip(new.iter().rev());
        let last = last.take_while(same).count();
        let (old, new) = (&old[..old.len() - last], &new[..new.len() - last]);
        self.remember(project.names, &was.state, old, edits);
        // Of equal ones nobody can say which is the new one.
        let new: HashSet<u64> = new.iter().map(|one| one.hash).collect();
        let new = || now.iter().filter(|one| new.contains(&one.hash));
        let mut found = self.found_in(new(), 0);
        found.extend(known_in(new(), |hash| {
            self.seen
                .get(&hash)
                .into_iter()
                .flat_map(|seen| &seen.stood)
        }));
        found.extend(retyped(&was.state, project.names, edits));
        self.settle(project, &now, &found);
        Ok(())
    }

    /// Before `edits` in the paragraphs `old` of `was`: what stands there is
    /// asked about where they are put back as they were. While nobody looked
    /// through one, a scan will, so only what the edits touch counts there.
    fn remember(
        &mut self,
        names: &Names,
        was: &State,
        old: &[Paragraph],
        edits: &[(Range<usize>, &str)],
    ) {
        let place = to_real(was);
        let edits: Vec<Range<usize>> = (edits.iter())
            .map(|(range, _)| was.whole(range.clone()))
            .map(|range| place(range.start)..place(range.end))
            .collect();
        let stood = Standing::of(was, names).names;
        for one in old {
            let touched = |(at, _): &Found| {
                let (start, end) = (one.real.start + at.start, one.real.start + at.end);
                let mut edits = edits.iter();
                edits.any(|edit| edit.start <= end && start <= edit.end)
            };
            if self.is_through(one) || one.own(&stood).any(|found| touched(&found)) {
                let seen = Arc::make_mut(&mut self.seen).entry(one.hash).or_default();
                seen.stood.extend(one.own(&stood));
            }
        }
    }

    /// Somebody looked for names.
    pub fn saw(&mut self, project: &Project<'_>, sight: &Sight<'_>) {
        let state = &self.document.state;
        let place = to_real(state);
        let real = |at: At| place(at.offset) + at.inside;
        let mut found = placed(state, project.names);
        let finds = sight.finds.iter();
        found.extend(finds.map(|one| (real(one.range.start)..real(one.range.end), one.category)));
        found.sort_by_key(|(at, _)| at.start);
        let now = paragraphs(&self.document);
        let mut there = paragraphs(&self.document);
        if let Some(pieces) = sight.pieces {
            there.retain(|one| {
                let next = pieces.partition_point(|piece| piece.end <= one.range.start);
                (pieces.get(next)).is_some_and(|piece| piece.start < one.range.end)
            });
        }
        self.looked += 1;
        let seen = Arc::make_mut(&mut self.seen);
        for one in &there {
            let seen = seen.entry(one.hash).or_default();
            seen.through |= sight.through;
            (seen.found).extend(one.own(&found).map(|found| (found, self.looked)));
        }
        self.whole |= sight.pieces.is_none() && sight.through;
        let found = self.found_in(&there, 0);
        project.found(&mut self.document, sight.finds);
        self.settle(project, &now, &found);
        self.stands(project.names, &now);
    }

    /// Finds of `categories` are not asked about.
    pub fn drop_finds(&mut self, project: &Project<'_>, categories: &[Category]) {
        for seen in Arc::make_mut(&mut self.seen).values_mut() {
            (seen.found).retain(|(_, category), _| !categories.contains(category));
        }
        self.decide(project, |_, d| d.drop_finds(categories));
    }

    /// [`Project::forget_in`], which is no change that a scan has to see.
    pub fn forget(&mut self, project: &Project<'_>, gone: &BTreeSet<Number>) {
        let before = paragraphs(&self.document);
        project.forget_in(gone, &mut self.document);
        let now = paragraphs(&self.document);
        for (was, one) in before.iter().zip(&now) {
            if self.is_through(was) {
                let seen = Arc::make_mut(&mut self.seen);
                seen.entry(one.hash).or_default().through = true;
            }
        }
        self.settle(project, &now, &[]);
        self.stands(project.names, &now);
    }

    /// Notes what stands in the paragraphs, which are `now`.
    fn stands(&mut self, names: &Names, now: &[Paragraph]) {
        let stood = Standing::of(&self.document.state, names).names;
        if !stood.is_empty() {
            let seen = Arc::make_mut(&mut self.seen);
            for one in now {
                let mut own = one.own(&stood).peekable();
                if own.peek().is_some() {
                    seen.entry(one.hash).or_default().stood.extend(own);
                }
            }
        }
    }

    /// What was found in `paragraphs` after `looked` looks, in the real words.
    fn found_in<'p>(
        &self,
        paragraphs: impl IntoIterator<Item = &'p Paragraph>,
        looked: u64,
    ) -> Vec<Found> {
        known_in(paragraphs, |hash| {
            let found = self
                .seen
                .get(&hash)
                .into_iter()
                .flat_map(|seen| &seen.found);
            found
                .filter(move |(_, look)| **look > looked)
                .map(|(found, _)| found)
        })
    }

    /// The only place that says whether the document, whose paragraphs are
    /// `now`, needs a scan; what of `found` nobody answered is asked about.
    fn settle(&mut self, project: &Project<'_>, now: &[Paragraph], found: &[Found]) {
        if !found.is_empty() {
            let state = &self.document.state;
            let (standing, words) = (Standing::of(state, project.names), self.real_text());
            let open = found.iter().filter(|one| !standing.answers(&words, &one.0));
            let mut finds: Vec<Find> = open
                .map(|(at, category)| Find::new(state.of_real(at), *category))
                .collect();
            finds.sort_by_key(|find| (find.range.start, find.range.end));
            if !finds.is_empty() {
                project.found(&mut self.document, &finds);
            }
        }
        self.document.state.needs_scan = !self.whole || !now.iter().all(|one| self.is_through(one));
    }
}

/// What `of` says of the hash of each of `paragraphs`, in the real words.
fn known_in<'p, 'f, F: Iterator<Item = &'f Found>>(
    paragraphs: impl IntoIterator<Item = &'p Paragraph>,
    of: impl Fn(u64) -> F,
) -> Vec<Found> {
    let known = paragraphs.into_iter().flat_map(|one| {
        of(one.hash).map(|(at, category)| {
            let real = one.real.start + at.start..one.real.start + at.end;
            (real, *category)
        })
    });
    known.collect()
}

/// The names that stand in `state` as aliases, in order.
fn placed(state: &State, names: &Names) -> Vec<Found> {
    let place = to_real(state);
    let placed = state.places.iter().filter_map(|one| {
        let start = place(one.range.start);
        let name = names.get(names.root(one.number));
        // One without a name was lost to damage.
        let category = name.map_or(Category::Other, |name| name.category);
        Some((start..start + one.words.as_ref()?.len(), category))
    });
    placed.collect()
}

/// The names of `was` that `edits` put back as their words with letters more or
/// fewer at an end, where they are now in the real words: they are corrected,
/// not gone, and so asked about.
fn retyped(was: &State, names: &Names, edits: &[(Range<usize>, &str)]) -> Vec<Found> {
    let place = to_real(was);
    let mut moved = 0;
    let mut found = Vec::new();
    for (range, new) in edits {
        let real = place(range.start)..place(range.end);
        let start = real.start.wrapping_add_signed(moved);
        moved += new.len() as isize - real.len() as isize;
        let one = was.places.iter().find(|one| one.range.start == range.start);
        let Some((one, words)) = one.and_then(|one| Some((one, one.words.as_deref()?))) else {
            continue;
        };
        // Beside the name, only what was being composed on to it goes.
        let Some(beside) = was.text.get(one.range.end..range.end) else {
            continue;
        };
        let one_word = |text: &str| !text.contains(char::is_whitespace);
        let len = match new.strip_prefix(words) {
            Some(typed) if one_word(typed) && one_word(beside) => {
                let letters = typed.find(|c: char| !c.is_alphanumeric());
                words.len() + letters.unwrap_or(typed.len())
            }
            None if beside.is_empty() && (words.starts_with(new) || words.ends_with(new)) => {
                new.len()
            }
            _ => 0,
        };
        if let Some(name) = names.get(names.root(one.number)).filter(|_| len > 0) {
            found.push((start..start + len, name.category));
        }
    }
    found
}

/// What stands in a document, in its real words.
struct Standing {
    /// Places, words left as they are and finds, in order.
    names: Vec<Found>,
    /// Everywhere that something is decided or asked about.
    over: Vec<Range<usize>>,
    /// Where the user said which words are the name's.
    corrected: Vec<Range<usize>>,
    roles: Vec<String>,
}

impl Standing {
    fn of(state: &State, names: &Names) -> Self {
        let place = to_real(state);
        let mut standing = placed(state, names);
        let mut corrected = Vec::new();
        for one in state.places.iter().filter(|one| one.corrected) {
            corrected.push(place(one.range.start)..place(one.range.end));
        }
        let mut over: Vec<_> = (state.places.iter().map(|one| &one.range))
            .chain(state.left.iter().map(|one| &one.range))
            .map(|at| place(at.start)..place(at.end))
            .collect();
        for left in &state.left {
            let (Left::Keep(category) | Left::NotAName(category)) = left.how;
            standing.push((place(left.range.start)..place(left.range.end), category));
            if left.corrected {
                corrected.push(place(left.range.start)..place(left.range.end));
            }
        }
        for find in &state.finds {
            let real = |at: At| place(at.offset) + at.inside;
            let real = real(find.range.start)..real(find.range.end);
            if find.corrected {
                corrected.push(real.clone());
            }
            over.push(real.clone());
            standing.push((real, find.category));
        }
        standing.sort_by_key(|(at, _)| at.start);
        Self {
            names: standing,
            over: joined(over),
            corrected: joined(corrected),
            roles: state.roles.clone(),
        }
    }

    /// Whether each word at `range` of `words` is decided or asked about, or
    /// is plain beside one that is, or the user said that only some of them
    /// are a name.
    fn answers(&self, words: &str, range: &Range<usize>) -> bool {
        let mut at = range.start;
        let mut open = String::new();
        let over = met(&self.over, range);
        for over in over {
            open.push_str(words.get(at..over.start).unwrap_or_default());
            open.push(' ');
            at = over.end;
        }
        open.push_str(words.get(at..range.end).unwrap_or_default());
        let mut open = open.split_whitespace();
        !met(&self.corrected, range).is_empty()
            || !over.is_empty() && open.all(|word| no_name(word, &self.roles))
    }
}

/// `ranges` in order, those that overlap as one.
fn joined(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|at| at.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    for at in ranges {
        match joined.last_mut().filter(|last| at.start < last.end) {
            Some(last) => last.end = last.end.max(at.end),
            None => joined.push(at),
        }
    }
    joined
}

/// Those of `joined` that `range` overlaps.
fn met<'j>(joined: &'j [Range<usize>], range: &Range<usize>) -> &'j [Range<usize>] {
    let from = joined.partition_point(|at| at.end <= range.start);
    let to = joined.partition_point(|at| at.start < range.end);
    joined.get(from..to).unwrap_or_default()
}

struct Paragraph {
    /// In the text.
    range: Range<usize>,
    /// In the real words.
    real: Range<usize>,
    hash: u64,
}

impl Paragraph {
    /// Those of `found`, which are in order, that are in it, in its own words.
    fn own<'f>(&self, found: &'f [Found]) -> impl Iterator<Item = Found> + use<'f> {
        let from = found.partition_point(|(at, _)| at.start < self.real.start);
        let to = found.partition_point(|(at, _)| at.start < self.real.end);
        let real = self.real.clone();
        let inside = found[from..to].iter();
        let inside = inside.filter(move |(at, _)| at.end <= real.end);
        let start = self.real.start;
        inside.map(move |(at, category)| (at.start - start..at.end - start, *category))
    }
}

/// The runs of lines that are not blank, each without its last line break: a
/// list or a table is one, its syntax whole.
fn paragraphs(document: &Document) -> Vec<Paragraph> {
    let (state, words) = (&document.state, document.real_text());
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let (mut at, mut open) = (0, false);
    for line in state.text.split_inclusive('\n') {
        let end = at + line.trim_end_matches(['\n', '\r']).len();
        let blank = state.text[at..end].trim().is_empty();
        match ranges.last_mut().filter(|_| open) {
            Some(last) if !blank => last.end = end,
            _ if !blank => ranges.push(at..end),
            _ => {}
        }
        open = !blank;
        at += line.len();
    }
    let place = to_real(state);
    let paragraphs = ranges.into_iter().map(|range| {
        let real = place(range.start)..place(range.end);
        let mut hasher = DefaultHasher::new();
        words[real.clone()].hash(&mut hasher);
        Paragraph {
            range,
            real,
            hash: hasher.finish(),
        }
    });
    paragraphs.collect()
}
