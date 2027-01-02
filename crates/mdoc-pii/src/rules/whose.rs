//! What a Project knows, what a document still asks about, and whose each
//! place is.
use super::{
    Names, Proposal, Whose,
    answers::goes_by,
    firm::{self, Firm},
    open::{Mark, Open, Span, What, cuts_alias, overlap, real},
    records::{Left, Number, Summary},
    words::{self, ByPlace, Decisions, Over, Text, Words, title},
};
use crate::{Category, wordings::own_aliases};
use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, HashMap, HashSet, hash_map::Entry},
    ops::{Deref, Range},
    rc::Rc,
};

/// The name of a place or a proposal, or who a new one would be.
pub(super) type Who = Result<Number, String>;

/// What is known of each document of a Project, or of an Unfiled one alone:
/// what they say is read once for all of them.
pub struct Documents<'a> {
    all: &'a [Summary],
    said: OnceCell<Said>,
}

/// What documents say, each only once however many of them do.
struct Said {
    places: Vec<There>,
    /// By category, in the order of all of them.
    finds: Vec<(Rc<Words>, Category, Only)>,
    /// Whose title is a woman's or a man's, and in which document.
    titles: Vec<(Number, bool, usize)>,
    words: RefCell<HashMap<String, Rc<Words>>>,
}

/// The only document that says it, by its place among them; none: several do.
type Only = Option<usize>;

struct There {
    number: Number,
    words: Rc<Words>,
    by_hand: bool,
    teaches: bool,
    /// [`Used::may_be_somebody`].
    may_be_somebody: bool,
    /// Not only once.
    stands: bool,
    only: Only,
}

impl<'a> Documents<'a> {
    pub fn of(all: &'a [Summary]) -> Self {
        Self {
            all,
            said: OnceCell::new(),
        }
    }

    fn said(&self) -> &Said {
        self.said.get_or_init(|| Said::of(self.all))
    }
}

impl Deref for Documents<'_> {
    type Target = [Summary];

    fn deref(&self) -> &[Summary] {
        self.all
    }
}

impl Said {
    fn of(all: &[Summary]) -> Self {
        let mut said = Self {
            places: Vec::new(),
            finds: Vec::new(),
            titles: Vec::new(),
            words: RefCell::default(),
        };
        let also = |only: &mut Only, at: usize| *only = only.filter(|one| *one == at);
        let mut places: HashMap<_, usize> = HashMap::new();
        let mut finds: HashMap<_, usize> = HashMap::new();
        for (at, document) in all.iter().enumerate() {
            for used in &document.places {
                (said.titles).extend(used.woman.map(|woman| (used.number, woman, at)));
                let Some(words) = &used.words else { continue };
                let (by_hand, teaches) = (used.by_hand, used.teaches);
                let (may_be_somebody, stands) = (used.may_be_somebody, !used.ids.is_empty());
                let says = (by_hand, teaches, may_be_somebody, stands);
                match places.entry((used.number, words, says)) {
                    Entry::Occupied(same) => also(&mut said.places[*same.get()].only, at),
                    Entry::Vacant(new) => {
                        new.insert(said.places.len());
                        said.places.push(There {
                            number: used.number,
                            words: said.words(words),
                            by_hand,
                            teaches,
                            may_be_somebody,
                            stands,
                            only: Some(at),
                        });
                    }
                }
            }
            for (words, category) in &document.finds {
                match finds.entry((words, *category)) {
                    Entry::Occupied(same) => also(&mut said.finds[*same.get()].2, at),
                    Entry::Vacant(new) => {
                        new.insert(said.finds.len());
                        said.finds.push((said.words(words), *category, Some(at)));
                    }
                }
            }
        }
        // The first says the category, whatever order the documents have.
        (said.finds)
            .sort_by_key(|(_, category, _)| Category::ALL.iter().position(|one| one == category));
        said
    }

    fn words(&self, words: &str) -> Rc<Words> {
        let mut read = self.words.borrow_mut();
        if let Some(words) = read.get(words) {
            return words.clone();
        }
        let new = Rc::new(Words::of(words));
        read.insert(words.to_owned(), new.clone());
        new
    }
}

/// A document and all that is known around it, read once.
pub(super) struct Seen<'a> {
    pub names: &'a Names,
    open: &'a Open,
    documents: &'a [Summary],
    said: &'a Said,
    /// This document's place among them.
    own: Option<usize>,
    /// The Project's id; none for an Unfiled document.
    pub project: Option<&'a str>,
    /// Pairs of names that the user said are two.
    pub apart: &'a [(Number, Number)],
    pub text: Text<'a>,
    /// The words at each of the document's marks.
    pub words: Vec<Rc<Words>>,
    /// Whether a mark says anything of other places.
    pub teaches: Vec<bool>,
    /// Which of them are [`Used::may_be_somebody`].
    pub may_be_somebody: Vec<bool>,
    /// The words that stand at no place.
    known: HashMap<&'a str, Rc<Words>>,
    /// Each name's full words here: the fullest, and each form of two words
    /// or more ("Ann Lee" of "Ann Maria Lee").
    pub full: BTreeMap<Number, Vec<Rc<Words>>>,
    /// [`Self::firms`], read once.
    pub firms: OnceCell<Vec<(Number, Firm)>>,
    /// [`known_words`] of [`Self::wordings`], read once.
    known_words: OnceCell<HashSet<String>>,
    /// [`Self::waiting`], read once.
    waiting: OnceCell<Vec<Rc<Words>>>,
    /// [`Self::people_here`], read once.
    people_here: OnceCell<Vec<Range<usize>>>,
}

/// Words that somebody is known by.
struct SaidBy {
    /// None: still to decide, and nobody's yet.
    number: Option<Number>,
    words: Rc<Words>,
    category: Category,
    /// In this document.
    here: bool,
}

/// All that is known, each spelling once, with those of `said` that have it.
struct Known {
    said: Vec<SaidBy>,
    wordings: Vec<(Rc<Words>, Category)>,
    by: Vec<Vec<usize>>,
}

/// A longer name that holds the words asked about.
struct Longer {
    /// None for somebody forgotten here, who may have been the one.
    words: Option<Rc<Words>>,
    who: Option<Number>,
    /// A person's name lends its parts, one the user chose by hand doesn't.
    lends: bool,
}

impl<'a> Seen<'a> {
    pub fn of(names: &'a Names, documents: &'a Documents<'_>, id: &str, open: &'a Open) -> Self {
        let mut text = Text::of(&open.text, &open.cuts());
        let at = |which: fn(&Mark) -> bool| {
            let marks = open.marks.iter().filter(|mark| which(mark));
            marks.map(|mark| mark.range.clone()).collect()
        };
        text.named = at(|mark| mark.name().is_some());
        text.corrected = at(Mark::corrected);
        let fixed = open.finds.iter().filter(|find| find.corrected);
        text.corrected.extend(fixed.map(|find| find.range.clone()));
        let found = open.finds.iter().map(|find| find.range.clone());
        text.found = found
            .filter(|at| !Words::of(&open.text[at.clone()]).initials())
            .collect();
        text.roles = &open.roles;
        let words: Vec<_> = (open.marks.iter())
            .map(|mark| {
                let category = mark.name().and_then(|number| names.category(number));
                Rc::new(Words::named(&open.text[mark.range.clone()], category))
            })
            .collect();
        // No word of a firm or of somebody else's longer name is the other half:
        // "Ms Lee Elm Row Ltd".
        let by_place = ByPlace::of(open.marks.iter().map(|mark| &mark.range));
        let others = |near: &Range<usize>, own: &Range<usize>| {
            by_place.touched(near).into_iter().any(|at| {
                let (name, range) = (open.marks[at].name(), &open.marks[at].range);
                // One that stands between the two, in a comment, is neither.
                let between = near.start < range.start && range.end < near.end;
                *range != *own
                    && !between
                    && name.is_some_and(|n| words[at].len() > 1 || !names.is_person(n))
            })
        };
        let half = |own: &Range<usize>, on_line: bool| {
            let near = match on_line {
                true => text.half_on_line(own),
                false => text.half_of(own),
            };
            near.is_some_and(|near| !others(&near, own))
        };
        let (mut teaches, mut may_be_somebody) = (Vec::new(), Vec::new());
        for (mark, words) in open.marks.iter().zip(&words) {
            let says = mark.name().is_some() && !mark.by_hand();
            let half_of_one = says && words.len() == 1 && half(&mark.range, false);
            teaches.push(says && !half_of_one);
            may_be_somebody.push(half_of_one && !half(&mark.range, true));
        }
        let mut seen = Self {
            names,
            open,
            documents: documents.all,
            said: documents.said(),
            own: (documents.iter()).position(|one| one.document == id),
            project: None,
            apart: &[],
            text,
            words,
            teaches,
            may_be_somebody,
            known: HashMap::new(),
            full: BTreeMap::new(),
            firms: OnceCell::new(),
            known_words: OnceCell::new(),
            waiting: OnceCell::new(),
            people_here: OnceCell::new(),
        };
        seen.read();
        seen.full = seen.full_names();
        seen
    }

    fn read(&mut self) {
        let held = self.names.0.values().flat_map(|name| &name.words);
        let once = self.open.once.iter().map(|once| once.words.as_str());
        for words in once.chain(held.map(|held| held.words.as_str())) {
            (self.known.entry(words)).or_insert_with(|| self.said.words(words));
        }
    }

    /// Whether another document says it, too.
    fn others(&self, only: Only) -> bool {
        only.is_none() || only != self.own
    }

    /// What the other documents say of names.
    fn there(&self) -> impl Iterator<Item = &There> {
        self.said.places.iter().filter(|one| self.others(one.only))
    }

    /// The names in this document, with their words.
    fn named(&self) -> impl Iterator<Item = (usize, Number, &Rc<Words>)> {
        (self.open.marks.iter().zip(&self.words).enumerate())
            .filter_map(|(at, (mark, words))| Some((at, mark.name()?, words)))
    }

    /// The names in the other documents, or there once: number, words, whether
    /// the user chose it by hand, and whether it teaches.
    fn elsewhere(&self) -> impl Iterator<Item = (Number, &Rc<Words>, bool, bool)> {
        self.there()
            .map(|one| (one.number, &one.words, one.by_hand, one.teaches))
    }

    /// The words that stood in this document once.
    fn once(&self) -> impl Iterator<Item = (Number, &Rc<Words>, bool)> {
        (self.open.once.iter()).filter_map(|once| {
            let words = self.known.get(once.words.as_str())?;
            Some((once.number, words, once.by_hand))
        })
    }

    /// The words that stand at no place: those of [`Self::once`], and those
    /// that the names hold.
    fn remembered(&self) -> impl Iterator<Item = (Number, &Rc<Words>, bool)> {
        let held = self.names.iter().flat_map(move |(number, name)| {
            (name.known()).filter_map(move |held| {
                let words = self.known.get(held.words.as_str())?;
                Some((number, words, held.by_hand))
            })
        });
        self.once().chain(held)
    }

    /// Who is known by the lone `word` alone, as all know it or only perhaps.
    fn lone_people(&self, word: &Words, wordings: &Wordings) -> impl Iterator<Item = Number> {
        let known = self.full.iter();
        (known.flat_map(|(number, all)| all.iter().map(|words| (*number, words))))
            .filter(|(_, words)| words.len() == 1 && wordings.one(word, words))
            .map(|(number, _)| number)
            .filter(|number| self.is_open(*number))
            .chain(self.perhaps(word, wordings))
    }

    /// Who may be known by the lone `word` alone ([`Used::may_be_somebody`]).
    fn perhaps(&self, word: &Words, wordings: &Wordings) -> impl Iterator<Item = Number> {
        let here = (self.named()).filter(|(at, ..)| self.may_be_somebody[*at]);
        let there = self.there().filter(|one| one.may_be_somebody);
        (here.map(|(_, number, words)| (number, words)))
            .chain(there.map(|one| (one.number, &one.words)))
            .filter(|(_, words)| words.len() == 1 && wordings.one(word, words))
            .map(|(number, _)| number)
            .filter(|number| self.is_open(*number))
    }

    fn full_names(&self) -> BTreeMap<Number, Vec<Rc<Words>>> {
        let mut all: BTreeMap<Number, Vec<Rc<Words>>> = BTreeMap::new();
        let here = self
            .named()
            .filter(|(at, ..)| self.teaches[*at])
            .map(|(_, n, words)| (n, words));
        let there = self
            .elsewhere()
            .filter(|(.., teaches)| *teaches)
            .map(|(n, words, ..)| (n, words));
        // The short form of a name here that stands no more may have been
        // somebody forgotten.
        let gone = self.open.marks.iter().any(Mark::is_gone);
        let short = |number: Number, words: &Words| {
            let mut all = self.named().filter(|(_, n, _)| *n == number);
            all.any(|(.., full)| words.len() < full.len() && words.within(full, true))
        };
        let held = self
            .remembered()
            .filter(|(n, words, by_hand)| !by_hand && !(gone && short(*n, words)))
            .map(|(n, words, _)| (n, words));
        for (number, words) in here.chain(there).chain(held) {
            let known = all.entry(number).or_default();
            match known.iter_mut().find(|one| *one == words) {
                // How it reads at a line end is settled where it stands plainly.
                Some(one) if one.over_lines() => *one = words.clone(),
                Some(_) => {}
                None => known.push(words.clone()),
            }
        }
        for (number, known) in &mut all {
            let person = self.names.is_person(*number);
            let shorter: Vec<bool> = (known.iter())
                .map(|w| w.len() < 2 && known.iter().any(|full| w.within(full, person)))
                .collect();
            let mut shorter = shorter.into_iter();
            known.retain(|_| !shorter.next().unwrap_or_default());
        }
        all
    }

    /// Whether only its "s" makes the word at `range` a known name, and
    /// nothing found it: "Müllers", where Sabine Müller is known.
    pub fn only_s(&self, range: &Range<usize>) -> bool {
        let known = || (self.known_words).get_or_init(|| known_words(&self.wordings()));
        !self.open.finds.iter().any(|f| overlap(&f.range, range))
            && Words::of(&self.open.text[range.clone()]).only_s(known(), |_| true)
    }

    /// [`Text::half_of`], but such "Müllers" is no half of "Müllers Vertrag".
    fn half_of(&self, range: &Range<usize>) -> Option<Range<usize>> {
        (self.text.half_of(range)).filter(|_| !self.only_s(range))
    }

    /// All that this Project knows but for what this document says itself.
    fn others_say(&self) -> Vec<(Rc<Words>, Category)> {
        let held = self.names.iter().flat_map(|(number, name)| {
            let known = name
                .known()
                .filter_map(|held| self.known.get(&held.words[..]));
            known.map(move |words| (number, words))
        });
        let named = (self.elsewhere().map(|(number, words, ..)| (number, words))).chain(held);
        let named = named.filter_map(|(n, words)| Some((words.clone(), self.names.category(n)?)));
        let found = (self.said.finds.iter())
            .filter(|(.., only)| self.others(*only))
            .map(|(words, category, _)| (words.clone(), *category));
        let mut all: Vec<_> = named.chain(found).collect();
        let short = firm::without_forms(&all);
        all.extend(
            short
                .into_iter()
                .map(|(_, words)| (words, Category::Organization)),
        );
        all
    }

    /// Whether anybody is called `words` but for what waits here.
    pub fn is_known(&self, words: &Words) -> bool {
        let mut known = self.decided().into_iter().chain(self.others_say());
        known.any(|(name, category)| says_all(words, &name, category))
    }

    /// Whether the user left a word of `near` beside `lone` as it is, or all of
    /// `near`: a guess never takes it.
    fn left_beside(&self, near: &Range<usize>, lone: &Range<usize>) -> bool {
        let mut left = self.open.marks.iter().filter(|mark| mark.is_left());
        let inside = |at: &Range<usize>| lone.start <= at.start && at.end <= lone.end;
        left.any(|mark| overlap(&mark.range, near) && (mark.is_rest() || !inside(&mark.range)))
    }

    /// Those of `finds` that mdoc asks about as one person, and that one was
    /// left: "Maya" and "Hart" of "Maya Hart".
    pub fn answered_halves(&self, finds: &[Range<usize>]) -> Vec<Range<usize>> {
        let left = |at: &Range<usize>| {
            let person = |mark: &&Mark| {
                let what = &mark.what;
                matches!(
                    what,
                    What::Left {
                        how: Left::Keep(Category::Person) | Left::NotAName(Category::Person),
                        ..
                    }
                )
            };
            let mut left = self.open.said().filter(person);
            left.any(|mark| {
                mark.over(at)
                    && self.text.is_all_of(&mark.range, at)
                    && self.text.is_all_of(at, &mark.range)
            })
        };
        let people = self.open.finds.iter();
        let people = people.filter(|find| find.category == Category::Person);
        let people: HashSet<_> = people.map(|find| &find.range).collect();
        let finds: Vec<_> = finds.iter().filter(|at| people.contains(at)).collect();
        let by_place = ByPlace::of(finds.iter().copied());
        let near = |half: &Range<usize>| {
            let lone = Words::of(&self.open.text[half.clone()]).len() == 1;
            let near = self.half_of(half).filter(|_| lone)?;
            left(&near).then_some(near)
        };
        let half = |half: &&&Range<usize>| {
            let other = |near: &Range<usize>| {
                let there = by_place.touched(near).into_iter();
                there.map(|at| finds[at]).any(|other| other != **half)
            };
            near(half).as_ref().is_some_and(other)
        };
        finds.iter().filter(half).map(|at| (*at).clone()).collect()
    }

    /// Whether another document has somebody of these very words, also undecided.
    pub(super) fn says(&self, words: &Words) -> bool {
        let person = |one: &SaidBy| !one.here && one.category == Category::Person;
        self.said_by(true)
            .any(|one| person(&one) && one.words.same(words))
    }

    /// All that anybody is called in the Project, or that was found.
    fn wordings(&self) -> Vec<(Rc<Words>, Category)> {
        self.all_known(true).wordings
    }

    /// The same without what is still to decide.
    pub fn decided(&self) -> Vec<(Rc<Words>, Category)> {
        self.all_known(false).wordings
    }

    /// `found`: also what is still to decide.
    fn all_known(&self, found: bool) -> Known {
        // Each once, however often it stands.
        let mut once = HashSet::new();
        let said: Vec<_> = (self.said_by(found))
            .filter(|one| {
                let written = one.words.written.clone();
                once.insert((one.number, written, one.category, one.here))
            })
            .collect();
        let mut wordings: Vec<(Rc<Words>, Category)> = Vec::new();
        let mut by: Vec<Vec<usize>> = Vec::new();
        let mut at: HashMap<(String, Category), usize> = HashMap::new();
        let mut place = |words: &Rc<Words>, category, wordings: &mut Vec<_>| {
            let next = wordings.len();
            let at = *(at.entry((words.written.clone(), category))).or_insert(next);
            if at == next {
                wordings.push((words.clone(), category));
            }
            at
        };
        for (who, one) in said.iter().enumerate() {
            let at = place(&one.words, one.category, &mut wordings);
            by.resize(wordings.len(), Vec::new());
            by[at].push(who);
        }
        for (firm, words) in firm::without_forms(&wordings) {
            let at = place(&words, Category::Organization, &mut wordings);
            by.resize(wordings.len(), Vec::new());
            let who = by[firm].clone();
            by[at].extend(who);
        }
        Known { said, wordings, by }
    }

    fn said_by(&self, found: bool) -> impl Iterator<Item = SaidBy> {
        let finds = (self.open.finds.iter()).map(|find| {
            let words = &self.open.text[find.range.clone()];
            let words = Rc::new(Words::named(words, Some(find.category)));
            (words, find.category, true)
        });
        let others = (self.said.finds.iter())
            .filter(|(.., only)| self.others(*only))
            .map(|(words, category, _)| (words.clone(), *category, false));
        let waits = finds.chain(others).filter(move |_| found);
        let waits = waits.map(|(words, category, here)| (None, words, category, here));
        let mut elsewhere: Vec<_> = self.elsewhere().map(|(n, words, ..)| (n, words)).collect();
        elsewhere.sort_by_key(|(number, _)| *number);
        let held = self.names.iter().flat_map(move |(number, name)| {
            (name.known()).filter_map(move |held| Some((number, self.known.get(&held.words[..])?)))
        });
        let named = (self.named().map(|(_, n, words)| (n, words, true)))
            .chain(elsewhere.into_iter().map(|(n, words)| (n, words, false)))
            .chain(self.once().map(|(n, words, _)| (n, words, true)))
            .chain(held.map(|(n, words)| (n, words, false)));
        let named = named.filter_map(|(n, words, here)| {
            let category = self.names.category(n)?;
            Some((Some(self.names.root(n)), words.clone(), category, here))
        });
        let all = named
            .chain(waits)
            .filter(|(_, words, ..)| !words.is_empty());
        all.map(|(number, words, category, here)| SaidBy {
            number,
            words,
            category,
            here,
        })
    }

    /// Whether that is another Project than this one.
    fn is_away(&self, said_in: Option<&str>) -> bool {
        (self.project).is_some_and(|here| said_in.is_some_and(|there| there != here))
    }

    /// The proposals whose words the user corrected: nothing reaches over
    /// them.
    fn fixed(&self) -> impl Iterator<Item = &Span> {
        self.open.finds.iter().filter(|find| find.corrected)
    }

    /// What the document still asks about, in order, and why no alias can
    /// stand there.
    pub fn asked(&self) -> Vec<(Span, bool)> {
        let mut hints: Vec<(Range<usize>, Span)> = Vec::new();
        let mut beside: Vec<Span> = Vec::new();
        let fixed: Vec<&Span> = self.fixed().collect();
        // What the exact check finds in the text as it leaves, and the case
        // forms.
        let Known { said, wordings, by } = self.all_known(true);
        let sent = self.open.state(self.names, None);
        let aliases: Vec<_> = sent
            .places
            .iter()
            .map(|place| place.range.clone())
            .collect();
        let exact = words::exact(&sent.text, &aliases, &wordings).into_iter();
        // "белого" is an ordinary word where "Белого" is "Белый".
        let all = self.known_words.get_or_init(|| known_words(&wordings));
        let small = |words: &Words, range: &Range<usize>| {
            self.open.text[range.clone()].starts_with(char::is_lowercase) && words.small_case(all)
        };
        let exact = exact.filter_map(|(range, i, lone)| {
            let range = sent.whole(range);
            let range = real(&sent, range.start.into())..real(&sent, range.end.into());
            let (words, category) = &wordings[i];
            (!small(words, &range)).then(|| {
                (
                    self.text.widened(range),
                    *category,
                    lone || words.len() == 1,
                    Rc::new(by[i].clone()),
                )
            })
        });
        let known = with_alone(&wordings);
        let forms = known.iter().flat_map(|(words, category, from)| {
            let person = *category == Category::Person;
            let who: Rc<Vec<_>> = Rc::new(from.iter().flat_map(|i| by[*i].clone()).collect());
            let mut found = self.text.occurrences(words, person);
            found.retain(|range| !small(words, range));
            (found.into_iter()).map(move |range| (range, *category, words.len() == 1, who.clone()))
        });
        let mut known: Vec<_> = exact.chain(forms).collect();
        // "CASE_20314" is no alias where the Project knows that number.
        let mut own = own_aliases(&self.open.text);
        own.retain(|alias| {
            let number = number_label(&self.open.text[alias.clone()]);
            let mut unknown = true;
            for (at, ..) in &mut known {
                if number && alias.start < at.start && at.end == alias.end {
                    *at = alias.clone();
                    unknown = false;
                }
            }
            unknown
        });
        let decided = Decided::of(self, &said, &own, &known);
        let marks = decided.ranges().filter(|at| !self.open.is_wide(at));
        let marks: Vec<Range<usize>> = marks.collect();
        let known: Vec<_> = (known.into_iter())
            .filter(|(range, .., who)| !who.iter().all(|one| decided.hides(range, Some(*one))))
            .collect();
        // Words that were left in another Project, where this one knows more.
        let anew: HashSet<Range<usize>> = (known.iter())
            .flat_map(|(range, .., who)| decided.left_elsewhere(range, who))
            .collect();
        // What takes a part of `range` away: not the words that it was found in,
        // nor those of which nothing is said here.
        let but_around = |marks: &[Range<usize>], range: &Range<usize>| -> Vec<Range<usize>> {
            let around = (self.open.marks.iter()).find(|mark| mark.leaves(range));
            let rest = |at: &Range<usize>| {
                let mut rest = self.open.marks.iter().filter(|mark| mark.is_rest());
                anew.contains(at) || rest.any(|mark| mark.range == *at)
            };
            let takes =
                |at: &&Range<usize>| around.is_none_or(|mark| mark.range != **at) && !rest(at);
            marks.iter().filter(takes).cloned().collect()
        };
        let mut found: Vec<Span> = (self.open.finds.iter())
            .filter(|find| !decided.hides(&find.range, None))
            .filter(|find| !decided.is_left_firm(&find.range, find.category, &decided.over))
            .cloned()
            .collect();
        let names = known.iter().map(|(range, ..)| range);
        let names = names.chain(self.open.finds.iter().map(|find| &find.range));
        let names: Vec<Range<usize>> = names.cloned().collect();
        let people = self.open.finds.iter();
        let people: Vec<_> = (people.filter(|find| find.category == Category::Person))
            .map(|find| &find.range)
            .collect();
        let by_person = ByPlace::of(people.iter().copied());
        // Whether a scan found a person in a part of `range`.
        let person_in = |range: &Range<usize>| {
            let mut near = (by_person.touched(range).into_iter()).map(|at| people[at]);
            near.any(|at| range.start <= at.start && at.end <= range.end && at != range)
        };
        let mut said = HashSet::new();
        for (range, category, lone, who) in known {
            let covered =
                |range: &Range<usize>| who.iter().all(|one| decided.hides(range, Some(*one)));
            let (range, lone) = match category {
                Category::Person => {
                    let own = self.text.without_next(range.clone());
                    let cut = own != range && Words::of(&self.open.text[own.clone()]).len() == 1;
                    (own, lone || cut)
                }
                _ => (range, lone),
            };
            if said.insert((range.start, range.end, category)) {
                if covered(&range) {
                    continue;
                }
                // "Hart" of a "Daniel Hart" that nobody found.
                let near = (category == Category::Person && lone)
                    .then(|| self.half_of(&range))
                    .flatten()
                    .filter(|near| {
                        !self.text.past_format(near, &range)
                            && self.text.takes_alias(near).is_ok()
                            && !covered(near)
                            && !self.left_beside(near, &range)
                            && !self.found_alone(&range, near, &wordings)
                    });
                let firm = self.firm_around(&range, near.as_ref(), category, &names);
                match (firm.filter(|firm| !decided.is_answered(firm)), near) {
                    (Some(firm), _) => found.push(firm),
                    (None, Some(near)) => hints.push((range, Span::new(near, category))),
                    (None, None) => {
                        // "Ann Lee" beside "Ann Lee Ltd" is the person of whom a
                        // scan found "Lee" there, not the firm without its form,
                        // but where that firm is known without it, too.
                        let words = &self.open.text[range.clone()];
                        let bare = category == Category::Organization
                            && !words.contains('&')
                            && !firm::has_form(words)
                            && person_in(&range)
                            && who
                                .iter()
                                .all(|at| firm::has_form(&decided.said[*at].words.written));
                        let category = match bare {
                            true => Category::Person,
                            false => category,
                        };
                        found.push(Span::new(range, category));
                    }
                }
            }
        }
        // A name found whole is no half of another: a word inside it is its
        // own, and one beside it is asked about alone.
        let by_place = ByPlace::of(found.iter().map(|find| &find.range));
        let halves: Vec<_> = hints.iter().map(|(lone, _)| lone.clone()).collect();
        for (lone, near) in hints {
            let there = by_place.touched(&near.range);
            let mut there = there.into_iter().map(|at| &found[at]);
            // A known name before an ending is all there is.
            let known = |find: &Span| {
                find.range.len() > lone.len()
                    && overlap(&find.range, &lone)
                    && self.text.ending(&find.range, &near.range)
            };
            if there.clone().any(known) {
                continue;
            }
            let whole = there.find(|find| {
                let inside =
                    near.range.start <= find.range.start && find.range.end <= near.range.end;
                find.range.len() > lone.len() && overlap(&find.range, &near.range) && !inside
            });
            match whole {
                Some(find) if overlap(&find.range, &lone) => {}
                Some(_) => beside.push(Span::new(lone, near.category)),
                None => {
                    let range = self.text.with_patronymic(&near.range);
                    let other =
                        |at: &Range<usize>| overlap(at, &range) && !overlap(at, &near.range);
                    let whole = range != near.range
                        && near.category == Category::Person
                        && by_place.touched(&range).is_empty()
                        && !halves.iter().any(other)
                        && !self.open.said().any(|mark| other(&mark.range));
                    beside.push(if whole { Span { range, ..near } } else { near });
                }
            }
        }
        found.extend(beside);
        // A replaced place stays as it is, and what is beside it is asked
        // about. Only a name seen whole goes over the places inside it, but
        // not over corrected words or a bare alias. Of a name that reaches out
        // of corrected words that were left, nothing was said.
        let stays = |&Span {
                         ref range,
                         category,
                         ..
                     }: &Span| {
            if fixed.iter().any(|find| overlap(&find.range, range))
                || own.iter().any(|alias| cuts_alias(alias, range, category))
            {
                return true;
            }
            let inside = |at: &Range<usize>| range.start <= at.start && at.end <= range.end;
            self.open.marks.iter().any(|mark| {
                let whole = inside(&mark.range);
                let stops = match mark.is_left() {
                    true => mark.corrected() && !mark.is_rest() && whole,
                    false => mark.corrected() || mark.is_gone() || !whole,
                };
                mark.over(range) && !mark.leaves(range) && stops
            })
        };
        let mut all: Vec<Span> = Vec::new();
        for find in found {
            match stays(&find) {
                false => all.push(find),
                true => {
                    // Words that only reach into it don't stop it, nor take
                    // their part of it away.
                    let range = &find.range;
                    let inside = |at: &Range<usize>| range.start <= at.start && at.end <= range.end;
                    let reaches =
                        |mark: &&Mark| mark.is_left() && mark.over(range) && !inside(&mark.range);
                    let left: Vec<_> = self.open.marks.iter().filter(reaches).collect();
                    let mut over = but_around(&marks, range);
                    over.retain(|at| left.iter().all(|mark| mark.range != *at));
                    // Of just that rest the user may have said something, too.
                    let mut rest = self.rest(&find, &over);
                    rest.retain(|rest| !self.text.covered(&rest.range, &decided.here));
                    all.extend(rest);
                }
            }
        }
        let marks: Vec<Range<usize>> = self.open.said().map(|mark| mark.range.clone()).collect();
        all.extend(self.fixed().cloned());
        let placed = |find: Span, over: &[Range<usize>]| {
            let new = |range: &Range<usize>| {
                (over.iter()).any(|o| overlap(o, range) && !overlap(o, &find.range))
            };
            match self.text.takes_alias(&find.range) {
                Ok(range) if !new(&range) => vec![(Span { range, ..find }, false)],
                // No alias can take the place of a link with one in its address.
                Ok(_) if matches!(find.category, Category::Person | Category::Organization) => {
                    let parts = self.text.sides(&find.range, over, find.category);
                    if parts == [find.range.clone()] {
                        return vec![(find, true)];
                    }
                    let part = |range| (Span::new(range, find.category), false);
                    parts.into_iter().map(part).collect()
                }
                _ => vec![(find, true)],
            }
        };
        let all = all.into_iter().flat_map(|find| placed(find, &marks));
        let mut all: Vec<(Span, bool)> = all.collect();
        // The longest first; of another one over it, what is left. One that
        // no alias can replace hides none that an alias can.
        all.sort_by_key(|(find, blocked)| {
            (
                *blocked,
                std::cmp::Reverse(find.range.len()),
                find.range.start,
            )
        });
        let mut taken: Vec<(Span, bool)> = Vec::new();
        let mut under = Under::default();
        for (find, blocked) in all {
            if !under.overlaps(&find.range) {
                under.add(&find.range);
                taken.push((find, blocked));
                continue;
            }
            let near =
                |at: &&Range<usize>| at.start <= find.range.end && find.range.start <= at.end;
            let mut near: Vec<_> = (but_around(&marks, &find.range).iter())
                .filter(near)
                .cloned()
                .collect();
            near.extend(under.near(&find.range));
            let mut rest = self.rest(&find, &near);
            rest.retain(|rest| !decided.is_answered(rest));
            if rest.is_empty() {
                continue;
            }
            let mut over = marks.clone();
            over.extend(taken.iter().map(|(other, _)| other.range.clone()));
            for (rest, blocked) in rest.into_iter().flat_map(|rest| placed(rest, &over)) {
                under.add(&rest.range);
                taken.push((rest, blocked));
            }
        }
        // The "'s" left beside the alias of "Hart's" is nobody.
        taken.retain(|(find, _)| {
            let all = self.open.text[..find.range.end].strip_suffix(['s', 'S']);
            let owner = all.and_then(|all| all.strip_suffix(['\'', '’']));
            let owner = owner.filter(|owner| owner.ends_with(char::is_alphanumeric));
            owner.is_none_or(|owner| find.range.start < owner.len())
        });
        taken.sort_by_key(|(find, _)| find.range.start);
        self.one_category(&mut taken);
        taken
    }

    /// The firm that the name at `range` is in, with its legal form: "Lee Ltd"
    /// of a known "Lee", "ООО «Кравец»". `near`: the name that it is half of,
    /// the "Bob Lee" of "Bob Lee Ltd".
    fn firm_around(
        &self,
        range: &Range<usize>,
        near: Option<&Range<usize>>,
        category: Category,
        names: &[Range<usize>],
    ) -> Option<Span> {
        let person = match category {
            Category::Person => true,
            Category::Organization => false,
            _ => return None,
        };
        let text = &self.open.text;
        let whole = |word| firm::whole(&self.text, text, names, word);
        let wide = firm::around(text, near.unwrap_or(range), person, whole)?;
        // "Row Limited" beside a replaced "Elm" is all that is left of the name.
        let untouched = !(self.open.marks.iter())
            .any(|mark| mark.name().is_some() && overlap(&mark.range, &wide));
        // Not over what the user corrected, nor into another find.
        let has = |a: &Range<usize>, b: &Range<usize>| a.start <= b.start && b.end <= a.end;
        let stops = |find: &Span| {
            let other = !has(&wide, &find.range) && !has(&find.range, &wide);
            // What was found or marked just there ends where that says, but for
            // the lone word that is only half of a name, and the "Maria" that is
            // found in "Maria van Dyke" as the person's.
            let just = near.is_none() || find.range != *range;
            let part = (person || untouched) && !has(&find.range, range);
            overlap(&find.range, &wide) && other || just && !part && overlap(&find.range, range)
        };
        let fixed = self.text.corrected.iter().any(|at| overlap(at, &wide));
        let taken = self.open.finds.iter().any(stops);
        (wide != *range && !fixed && !taken && self.text.takes_alias(&wide).is_ok())
            .then(|| Span::new(wide, Category::Organization))
    }

    /// The same words have one category in a document: that of a place the
    /// user replaced, or the first find's.
    fn one_category(&self, asked: &mut [(Span, bool)]) {
        let words: Vec<_> = (asked.iter())
            .map(|(find, _)| {
                let words = &self.open.text[find.range.clone()];
                Rc::new(Words::named(words, Some(find.category)))
            })
            .collect();
        let wordings = Wordings::of(&[self], &words);
        let mut first: HashMap<String, Vec<(&Rc<Words>, Category)>> = HashMap::new();
        for (at, number, words) in self.named() {
            if let Some(category) = self.names.category(number)
                && !self.open.marks[at].by_hand()
            {
                let alike = first.entry(words.letters()).or_default();
                alike.push((words, category));
            }
        }
        for ((find, _), words) in asked.iter_mut().zip(&words) {
            let alike = first.entry(words.letters()).or_default();
            match alike.iter().find(|(one, _)| wordings.one(one, words)) {
                Some((_, category)) => find.category = *category,
                None => alike.push((words, find.category)),
            }
        }
    }

    /// Whether a scan found the lone word at `range` as all of a name
    /// ("Hart" of "Defendant Hart"): nobody known has it in theirs, and no
    /// name was found in the rest of `near`.
    fn found_alone(
        &self,
        range: &Range<usize>,
        near: &Range<usize>,
        wordings: &[(Rc<Words>, Category)],
    ) -> bool {
        let words = Words::of(&self.open.text[range.clone()]);
        let known = |(full, category): &(Rc<Words>, Category)| {
            *category == Category::Person && words.within(full, true)
        };
        let beside = |at: &Range<usize>| overlap(at, near) && !overlap(at, range);
        self.open
            .finds
            .iter()
            .any(|find| find.range == *range && !find.guess)
            && !wordings.iter().any(known)
            && !self.decided().iter().any(|(known, _)| known.same(&words))
            && !self.open.finds.iter().any(|find| beside(&find.range))
            && !self.open.marks.iter().any(|mark| beside(&mark.range))
    }

    /// Whether only what is known asks about `asked`, which may be nothing
    /// known, and no scan found it.
    pub fn ordinary(&self, asked: &Span) -> bool {
        let case = || {
            let words = Words::of(&self.open.text[asked.range.clone()]);
            self.text.opens_sentence(&asked.range)
                && words
                    .ordinary_case((self.known_words).get_or_init(|| known_words(&self.wordings())))
        };
        let found = |find: &Span| {
            find.range.start <= asked.range.start && asked.range.end <= find.range.end
        };
        !self.open.finds.iter().any(found) && (self.text.ordinary(&asked.range) || case())
    }

    /// `find` without what is under `over`, titles left alone aside. Beside
    /// corrected words it is as if the user had corrected `find` too.
    fn rest(&self, find: &Span, over: &[Range<usize>]) -> Vec<Span> {
        let marks = self.open.marks.iter().filter(|mark| mark.corrected());
        let mut corrected = (marks.map(|mark| &mark.range)).chain(self.fixed().map(|f| &f.range));
        let runs = match corrected.any(|at| overlap(at, &find.range)) {
            true => self.text.cut_off(&find.range, over),
            false => self.text.runs(&find.range, over),
        };
        // The "Ltd" of a longer name is no firm.
        let form = |run: &Range<usize>| {
            let firm = find.category == Category::Organization && *run != find.range;
            firm && firm::only_form(&self.open.text[run.clone()])
        };
        (runs.into_iter())
            .filter(|run| !Words::of(&self.open.text[run.clone()]).nobody() && !form(run))
            .map(|range| Span::new(range, find.category))
            .collect()
    }

    /// The proposals, in positions of the real words.
    pub fn proposals(&self) -> Vec<Proposal> {
        let (taken, blocked): (Vec<Span>, Vec<bool>) = self.asked().into_iter().unzip();
        let asked = Asked::of(self, taken);
        (asked.spans.iter().zip(blocked))
            .enumerate()
            .map(|(at, (find, blocked))| Proposal {
                range: find.range.clone(),
                at: find.range.start.into()..find.range.end.into(),
                words: self.open.text[find.range.clone()].to_owned(),
                category: find.category,
                whose: match asked.whose(at, find.corrected) {
                    Ok(number) => Whose::Known(number),
                    Err(key) => Whose::New(key),
                },
                ordinary: self.ordinary(find),
                blocked: (blocked.then(|| self.text.takes_alias(&find.range).err())).flatten(),
            })
            .collect()
    }
}

/// Whether the alias `text` has the label of what is written in digits.
fn number_label(text: &str) -> bool {
    use Category::{Bank, CaseNumber, Date, Identity, Phone, Tax};
    let of = |category: &Category| text.starts_with(category.token());
    [Bank, CaseNumber, Date, Identity, Phone, Tax]
        .iter()
        .any(of)
}

/// Ranges, those that overlap as one, by where they start.
#[derive(Default)]
struct Under(BTreeMap<usize, usize>);

impl Under {
    fn overlaps(&self, range: &Range<usize>) -> bool {
        let last = self.0.range(..range.end).next_back();
        last.is_some_and(|(_, end)| range.start < *end)
    }

    /// Those that `range` overlaps or that touch it.
    fn near(&self, range: &Range<usize>) -> impl Iterator<Item = Range<usize>> {
        let before = self.0.range(..=range.end).rev();
        let near = before.take_while(|(_, end)| range.start <= **end);
        near.map(|(start, end)| *start..*end)
    }

    fn add(&mut self, range: &Range<usize>) {
        let (mut start, mut end) = (range.start, range.end);
        while let Some((&from, &to)) = self.0.range(..end).next_back()
            && start < to
        {
            self.0.remove(&from);
            (start, end) = (start.min(from), end.max(to));
        }
        self.0.insert(start, end);
    }
}

/// Words with a category, whether they were corrected, and whether the title
/// before them is a woman's.
type Titled = (String, Category, bool, Option<bool>, bool);

/// A document's proposals beside all that is known, to say whose each is.
pub(super) struct Asked<'a> {
    pub seen: &'a Seen<'a>,
    pub spans: Vec<Span>,
    pub words: Vec<Rc<Words>>,
    wordings: Wordings,
    /// What [`Self::whose`] said before: longer names ask for each other's.
    said: RefCell<HashMap<(usize, bool), Who>>,
    /// What [`Self::whose_words`] said of the same words before.
    of_words: RefCell<HashMap<Titled, Who>>,
    /// [`Self::people`], read once.
    people: OnceCell<Vec<Option<Number>>>,
    /// [`Self::grown`], read once.
    grown: OnceCell<Vec<(Rc<Words>, Number)>>,
    /// [`Self::firms`], read once.
    pub firms: OnceCell<Vec<(usize, Firm)>>,
}

/// Every full name in question, to say which form fits two that are apart:
/// "Александру Петрову" is his or hers, once both are there.
pub(super) struct Wordings {
    /// Those that may be a case of each other, and are two people.
    twins: Vec<(Rc<Words>, Rc<Words>)>,
    /// Those with no hyphen at a line end, which say how one with it reads.
    plain: Vec<Rc<Words>>,
}

impl Wordings {
    /// The names that each of `seen` has, and `new` ones with no number yet.
    pub fn of(seen: &[&Seen], new: &[Rc<Words>]) -> Self {
        let mut all: Vec<(Rc<Words>, Option<Number>)> = Vec::new();
        for seen in seen {
            for (number, full) in &seen.full {
                let root = Some(seen.names.root(*number));
                let full = full.iter().filter(|words| words.declines());
                all.extend(full.map(|words| (words.clone(), root)));
            }
        }
        for words in new.iter().filter(|words| words.declines()) {
            if !all.iter().any(|(known, _)| known == words) {
                all.push((words.clone(), None));
            }
        }
        let mut alike: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, (words, _)) in all.iter().enumerate() {
            alike.entry(words.letters()).or_default().push(at);
        }
        let mut twins = Vec::new();
        for alike in alike.values() {
            for (nth, &a) in alike.iter().enumerate() {
                for &b in &alike[..nth] {
                    let ((a, one), (b, other)) = (&all[a], &all[b]);
                    if (one != other || one.is_none()) && a.two_own(b) {
                        twins.push((a.clone(), b.clone()));
                    }
                }
            }
        }
        let known = (seen.iter()).flat_map(|seen| seen.full.values().flatten());
        let plain = known.chain(new).filter(|words| !words.over_lines());
        let plain = plain.cloned().collect();
        Self { twins, plain }
    }

    /// Whether `a` and `b` are one name: the very same words, or a case form
    /// of them that fits nobody else.
    pub fn one(&self, a: &Words, b: &Words) -> bool {
        // Beside "Александра Петрова", "Александр Петров" is no case of hers.
        let fits = |a, b: &Words| !self.has_twin(b) || Words::case_of(a, b);
        // "Black-\nwood" is no "Black-Wood" beside a "Blackwood".
        let (a, b) = (self.read(a), self.read(b));
        let (a, b) = (&*a, &*b);
        a == b || a.same(b) && !self.fits_two(a) && !self.fits_two(b) && fits(a, b) && fits(b, a)
    }

    /// `words` with the one reading that somebody has with no line end.
    fn read<'w>(&self, words: &'w Words) -> Cow<'w, Words> {
        match words.over_lines() && self.plain.iter().any(|one| **one == *words) {
            true => Cow::Owned(words.as_shown()),
            false => Cow::Borrowed(words),
        }
    }

    fn has_twin(&self, words: &Words) -> bool {
        (self.twins.iter()).any(|(a, b)| **a == *words || **b == *words)
    }

    fn fits_two(&self, words: &Words) -> bool {
        !self.has_twin(words)
            && (self.twins.iter()).any(|(a, b)| words.case_of(a) && words.case_of(b))
    }
}

impl<'a> Asked<'a> {
    pub fn of(seen: &'a Seen<'a>, spans: Vec<Span>) -> Self {
        let words: Vec<_> = (spans.iter())
            .map(|find| {
                let words = &seen.open.text[find.range.clone()];
                Rc::new(Words::named(words, Some(find.category)))
            })
            .collect();
        let wordings = Wordings::of(&[seen], &words);
        let words = (words.into_iter())
            .map(|words| match wordings.read(&words) {
                Cow::Owned(read) => Rc::new(read),
                Cow::Borrowed(_) => words,
            })
            .collect();
        Self {
            seen,
            spans,
            words,
            wordings,
            said: RefCell::default(),
            of_words: RefCell::default(),
            people: OnceCell::new(),
            grown: OnceCell::new(),
            firms: OnceCell::new(),
        }
    }

    /// Whose the proposal `at` is; `corrected`: the user said that these
    /// words are a name's.
    pub fn whose(&self, at: usize, corrected: bool) -> Who {
        if let Some(who) = self.said.borrow().get(&(at, corrected)) {
            return who.clone();
        }
        // A number without a name is nobody's to give.
        let named = |number: &Number| self.seen.names.get(*number).is_some();
        let who = match self.decide(at, corrected) {
            Ok(number) if !named(&number) => Err(self.first(&self.words[at])),
            who => who,
        };
        self.said.borrow_mut().insert((at, corrected), who.clone());
        who
    }

    fn decide(&self, at: usize, corrected: bool) -> Who {
        let (seen, open) = (self.seen, self.seen.open);
        let (range, category) = (&self.spans[at].range, self.spans[at].category);
        let words = &self.words[at];
        if let Some(one) = self.decided_inside(range, category) {
            return Ok(one);
        }
        // Perhaps half of somebody else's name.
        if words.len() == 1
            && let Some(near) = seen.half_of(range)
            && !seen.left_beside(&near, range)
        {
            return Err(words.half(&Words::of(&open.text[near])));
        }
        let woman = (category == Category::Person)
            .then(|| seen.text.woman(range))
            .flatten();
        let family = category == Category::Person && !corrected && seen.text.family(range);
        let key = (words.written.clone(), category, corrected, woman, family);
        if let Some(who) = self.of_words.borrow().get(&key) {
            return who.clone();
        }
        let who = self.whose_words(words, category, corrected, woman, family);
        self.of_words.borrow_mut().insert(key, who.clone());
        who
    }

    /// Whose `words` are wherever they stand alone in the document; `family`:
    /// after "the", which makes "Grants" none of the people called Grant.
    fn whose_words(
        &self,
        words: &Rc<Words>,
        category: Category,
        corrected: bool,
        woman: Option<bool>,
        family: bool,
    ) -> Who {
        let (seen, names, open) = (self.seen, self.seen.names, self.seen.open);
        if category == Category::Person
            && words.len() == 1
            && let Some(who) = self.of_couple(words, corrected, woman)
        {
            return who;
        }
        if words.len() > 1
            && let Some(one) = names.one_of(&self.named(|at| {
                open.marks[at].corrected()
                    && !open.marks[at].by_hand()
                    && self.wordings.one(&seen.words[at], words)
            }))
        {
            return Ok(one);
        }
        let by_hand = seen.given(words, &self.wordings);
        let sure = |one: Number| by_hand.iter().all(|n| names.root(*n) == names.root(one));
        // Who has the other title here, also by these words elsewhere.
        let mut never: Vec<Number> = Vec::new();
        let mut two_fit = None;
        if category == Category::Person && !corrected {
            let mut longer = self.longer(words, &[]);
            // But "the Harts" may be Peter Harts, as before.
            let own = |one: &Longer| one.words.as_ref().is_some_and(|full| words.stands_in(full));
            if family && !longer.iter().any(own) {
                never.extend(longer.drain(..).filter_map(|one| one.who));
            }
            longer.retain(|one| {
                let may = self.may_be(one, words, woman);
                if !may && let Some(Ok(one)) = (one.words.as_ref()).and_then(|w| self.is(w, words))
                {
                    never.push(names.root(one));
                }
                may
            });
            let mut half = None;
            if let [
                Longer {
                    words: Some(full),
                    lends: true,
                    ..
                },
            ] = &longer[..]
            {
                let one = self.is(full, words);
                let number = |who: &Option<Who>| who.as_ref()?.as_ref().ok().copied();
                let theirs = self.woman(full, words);
                if self.fits_another(words, full, number(&one), theirs, woman) {
                    // As in a document with the word alone; but where it stands
                    // for somebody here, it stays theirs.
                    let here = seen.stands_for(words, woman, &self.wordings);
                    if let Some(one) = names.one_of(&here).filter(|one| sure(*one)) {
                        return Ok(one);
                    }
                    (two_fit, longer) = (Some(theirs), Vec::new());
                } else {
                    match one {
                        Some(Ok(one)) if sure(one) && names.is_person(one) => return Ok(one),
                        Some(Err(key)) if by_hand.is_empty() => return Err(key),
                        None if by_hand.is_empty() => half = Some(words.half(full)),
                        _ => {}
                    }
                }
            }
            if !longer.is_empty() {
                // Nobody can say whose it is: the name such places have here
                // already, or a new one.
                let lone = self.named(|at| {
                    let name = open.marks[at].name();
                    seen.teaches[at]
                        && self.wordings.one(&seen.words[at], words)
                        && !seen
                            .named()
                            .any(|(_, n, w)| Some(n) == name && words.within(w, true))
                });
                let new = || half.unwrap_or_else(|| self.first(words));
                return names.one_of(&lone).ok_or_else(new);
            }
        }
        let mut exact = seen.holders(words, category, woman, &self.wordings);
        // What was said of the word in other documents doesn't choose, and
        // "Whitlock" beside "Mrs Agnes Whitlock" is no "Mr Whitlock" for sure.
        if let Some(theirs) = two_fit {
            exact.retain(|n| seen.is_open(*n) && !two(theirs, seen.woman(*n)));
        }
        let firm = || match exact.is_empty() {
            true => self.firm(words),
            false => self.of_two_firms(words),
        };
        if category == Category::Organization
            && let Some(who) = firm()
        {
            return match who {
                Ok(one) if !sure(one) => Err(format!("which {}", self.first(words))),
                who => who,
            };
        }
        exact.retain(|n| seen.fits(*n, words) && !never.contains(&names.root(*n)));
        if !exact.is_empty() && names.one_of(&exact).is_none() {
            // Two people of the same words: the one of this document.
            let here = self.named(|at| {
                seen.teaches[at] && open.marks[at].name().is_some_and(|n| exact.contains(&n))
            });
            if !here.is_empty() {
                exact = here;
            }
        }
        // Of some that are one, the one with these very words: Separate gives
        // it back.
        let mut very: Vec<Number> = exact.clone();
        very.retain(|n| {
            let full = seen.full.get(n).into_iter().flatten();
            full.into_iter().any(|w| **w == **words)
        });
        let very = names.one_of(&very);
        match names.one_of(&exact) {
            Some(one) if sure(one) => Ok(very.unwrap_or(one)),
            None if exact.is_empty() => {
                // The same words over a place decided before are one name with
                // these, whichever is accepted first.
                let grown = (self.grown().iter()).filter(|(w, _)| self.wordings.one(w, words));
                let grown: Vec<Number> = grown.map(|(_, number)| *number).collect();
                let one = names.one_of(&grown).filter(|one| sure(*one));
                one.ok_or_else(|| self.first(words))
            }
            _ => Err(format!("which {}", self.first(words))),
        }
    }

    /// The persons' places and finds of the document, each with its title:
    /// whether it is a woman's.
    fn titled(&self) -> impl Iterator<Item = (&Rc<Words>, Option<bool>)> {
        let seen = self.seen;
        let placed = (seen.named())
            .filter(|(_, number, _)| seen.names.is_person(*number))
            .map(|(at, _, words)| (words, &seen.open.marks[at].range));
        let asked = (self.spans.iter().zip(&self.words))
            .filter(|(find, _)| find.category == Category::Person)
            .map(|(find, words)| (words, &find.range));
        (placed.chain(asked)).map(|(words, at)| (words, seen.text.woman(at)))
    }

    /// Which titles speak of `full`, a woman's or a man's: those before it, or
    /// before its shorter forms of more than one word, but for `form`, which is
    /// asked about. Those of a name combined with it count, too, and those in
    /// the Project's other documents. The same name with both is one person,
    /// and says nothing.
    fn titles(&self, full: &Words, form: &Words) -> HashSet<bool> {
        let said = |theirs: &dyn Fn(&Words) -> bool| -> HashSet<bool> {
            let titled = self.titled().filter(|(w, _)| theirs(w));
            titled.filter_map(|(_, woman)| woman).collect()
        };
        let mut own = said(&|w| w.same(full));
        let seen = self.seen;
        let its = self.named(|at| seen.words[at].same(full));
        let combined = seen.named().filter(|(_, number, _)| {
            let one = |n: &Number| seen.names.root(*n) == seen.names.root(*number);
            !its.contains(number) && its.iter().any(one)
        });
        own.extend(combined.filter_map(|(at, ..)| seen.text.woman(&seen.open.marks[at].range)));
        if let Some(one) = self.called(full) {
            // Also before another name of theirs that waits here, but not a
            // shorter form of this one.
            let waits = self.spans.iter().zip(&self.words).zip(self.people());
            let theirs = waits.filter(|((_, w), who)| **who == Some(one) && !w.within(full, true));
            own.extend(theirs.filter_map(|((find, _), _)| seen.text.woman(&find.range)));
            own.extend(seen.titles_there(one));
        }
        match own.len() {
            0 => said(&|w| w.len() > 1 && !w.same(form) && w.within(full, true)),
            1 => own,
            _ => HashSet::new(),
        }
    }

    /// Who is called `full`, here or in the Project.
    fn called(&self, full: &Words) -> Option<Number> {
        let seen = self.seen;
        match &self.named(|at| seen.words[at].same(full))[..] {
            [] => seen.called(full, &self.wordings),
            its => seen.names.one_of(its).map(|one| seen.names.root(one)),
        }
    }

    /// The same for each find with a full name; none beside a longer one that
    /// it may be short for, as "S. Morgan" beside "Sarah Morgan".
    fn people(&self) -> &[Option<Number>] {
        self.people.get_or_init(|| {
            let finds = self.spans.iter().zip(&self.words);
            let person = |find: &Span| find.category == Category::Person;
            let short = |w: &Words| {
                let mut all = self.seen.words.iter().chain(&self.words);
                all.any(|full| w.within(full, true) && !w.same(full))
            };
            finds
                .map(|(find, w)| {
                    let full = person(find) && w.len() > 1 && !short(w);
                    full.then(|| self.called(w)).flatten()
                })
                .collect()
        })
    }

    /// Whether `full` is a woman's name by its [`Self::titles`].
    fn woman(&self, full: &Words, form: &Words) -> Option<bool> {
        only(&self.titles(full, form))
    }

    /// Whether `form` with its title may be `longer`: no man's name is a
    /// woman's.
    fn may_be(&self, longer: &Longer, form: &Words, woman: Option<bool>) -> bool {
        let (Some(full), Some(woman)) = (&longer.words, woman) else {
            return true;
        };
        !self.titles(full, form).contains(&!woman)
    }

    /// Whose the lone word `words` is where both a man's title and a woman's
    /// stand in the document before it or a full name with it: the only full
    /// name that it may be and its couple may not, or whoever has it here with
    /// the same title. None where it is no such couple's.
    fn of_couple(&self, words: &Words, corrected: bool, woman: Option<bool>) -> Option<Who> {
        let seen = self.seen;
        let lone = |w: &Words| w.len() == 1 && self.wordings.one(w, words);
        let mut titles: HashSet<bool> = (self.titled())
            .filter_map(|(w, woman)| woman.filter(|_| lone(w)))
            .collect();
        let both = titles.len() == 2;
        let full = (self.titled())
            .filter(|(w, _)| words.within(w, true))
            .filter(|(w, woman)| {
                let there = || self.called(w).map(|one| seen.titles_there(one));
                woman.is_some() || there().is_some_and(|all| !all.is_empty())
            });
        titles.extend(full.flat_map(|(w, _)| self.titles(w, words)));
        if titles.len() < 2 {
            return None;
        }
        if let Some(title) = woman.filter(|_| !corrected)
            && seen.given(words, &self.wordings).is_empty()
        {
            let mut longer = self.longer(words, &[]);
            longer.retain(|one| {
                let couple = both && self.may_be(one, words, Some(!title));
                self.may_be(one, words, woman) && !(one.words.is_some() && couple)
            });
            if let [
                Longer {
                    words: Some(full),
                    lends: true,
                    ..
                },
            ] = &longer[..]
                && let Some(who) = self.is(full, words)
                && let theirs = self.woman(full, words)
                && !self.fits_another(words, full, who.as_ref().ok().copied(), theirs, Some(title))
                && (who.as_ref()).map_or(true, |n| seen.names.is_person(*n))
            {
                return Some(who);
            }
        }
        // Without a title, none whose full name stands here.
        let full = |number: Number| {
            let mut all = seen.named().filter(|(_, n, _)| *n == number);
            all.any(|(.., w)| words.within(w, true))
        };
        let same = self.named(|at| {
            let mark = &seen.open.marks[at];
            seen.teaches[at]
                && lone(&seen.words[at])
                && seen.text.woman(&mark.range) == woman
                && mark
                    .name()
                    .is_some_and(|n| seen.names.is_person(n) && (woman.is_some() || !full(n)))
        });
        let key = || format!("{woman:?} {}", self.first(words));
        Some(seen.names.one_of(&same).ok_or_else(key))
    }

    /// The full names asked about over places decided before, with those
    /// places' numbers.
    fn grown(&self) -> &[(Rc<Words>, Number)] {
        self.grown.get_or_init(|| {
            let spans = self.spans.iter().zip(&self.words);
            let full = spans.filter(|(find, words)| words.len() > 1 && !self.by_hand(find));
            full.filter_map(|(find, words)| {
                let number = self.decided_inside(&find.range, find.category)?;
                Some((words.clone(), number))
            })
            .collect()
        })
    }

    /// Whether `find` is over a place whose name the user chose, which is for
    /// that place only.
    fn by_hand(&self, find: &Span) -> bool {
        let mut marks = self.seen.open.marks.iter();
        marks.any(|mark| mark.by_hand() && mark.over(&find.range))
    }

    /// The names that `words` themselves have in the document.
    pub fn said_here(&self, words: &Words) -> Vec<Number> {
        self.named(|at| self.seen.teaches[at] && self.wordings.one(&self.seen.words[at], words))
    }

    /// Whether `number` stands in the document, not only by hand.
    pub fn stands_here(&self, number: Number) -> bool {
        let mut here = self.seen.named();
        here.any(|(at, n, _)| n == number && self.seen.teaches[at])
    }

    /// The names at the marks that `which` picks, each once.
    fn named(&self, which: impl Fn(usize) -> bool) -> Vec<Number> {
        let found: HashSet<Number> = (self.seen.named())
            .filter(|(at, ..)| which(*at))
            .map(|(_, number, _)| number)
            .collect();
        found.into_iter().collect()
    }

    /// The name of a place decided before that is now seen whole.
    fn decided_inside(&self, range: &Range<usize>, category: Category) -> Option<Number> {
        let (seen, names) = (self.seen, self.seen.names);
        let marks = &seen.open.marks;
        let inside: Vec<usize> = seen
            .named()
            .map(|(at, ..)| at)
            .filter(|at| marks[*at].over(range))
            .collect();
        let one = marks[*inside.last()?].name()?;
        let is_one = |number: Number| names.root(number) == names.root(one);
        if !(inside.iter()).all(|at| marks[*at].name().is_some_and(is_one))
            || names.category(one) != Some(category)
        {
            return None;
        }
        let all = Words::of(&seen.open.text[range.clone()]);
        let mut chosen =
            (inside.iter().filter(|at| marks[**at].by_hand())).map(|at| &seen.words[*at]);
        if chosen.clone().any(|words| words.same(&all)) {
            return Some(one);
        }
        // What else is said of names: here, in the other documents, and once.
        let here = (seen.named().filter(|(at, ..)| !inside.contains(at)))
            .map(|(at, number, words)| (number, words, marks[at].by_hand()));
        let there = (seen.elsewhere()).map(|(number, words, by_hand, _)| (number, words, by_hand));
        let said: Vec<_> = here.chain(there).chain(seen.remembered()).collect();
        // Whoever has the whole name comes first, or else who has it by hand;
        // but this one not by a slip.
        let mut whole = seen.holders(&all, category, None, &self.wordings);
        if whole.is_empty() && all.len() > 1 {
            let by_hand = said.iter().filter(|(number, words, by_hand)| {
                *by_hand
                    && self.wordings.one(words, &all)
                    && (!is_one(*number) || seen.is_called(*number, words))
            });
            whole.extend(by_hand.map(|(number, ..)| *number));
        }
        if !whole.is_empty() {
            // Of some that are one, who has it: Separate gives it back.
            let own = whole.contains(&one).then_some(one);
            return own.or_else(|| whole.into_iter().find(|number| is_one(*number)));
        }
        // What the user said of "Farrow" says nothing of a "Lucas Farrow".
        if chosen.any(|words| words.len() > 1) {
            return Some(one);
        }
        // Nobody has it: it may be a form of what this one is called, by hand
        // only where nothing else says a full name. No "Bob Lee" is Ann Lee.
        let of_one = || said.iter().filter(|(number, ..)| is_one(*number));
        let mut others: Vec<_> = (of_one().filter(|(.., by_hand)| !by_hand))
            .map(|(_, words, _)| *words)
            .collect();
        if others.iter().all(|words| words.len() < 2) {
            others.extend((of_one().map(|(_, words, _)| *words)).filter(|words| words.len() > 1));
        }
        // Another one asked about over a place of the same name, too: both may
        // be accepted at once.
        let beside = self.spans.iter().zip(&self.words).filter(|(find, _)| {
            let mut over = seen.named().filter(|(at, ..)| marks[*at].over(&find.range));
            let other = |at: usize| !marks[at].by_hand() && !inside.contains(&at);
            !overlap(&find.range, range) && over.any(|(at, number, _)| is_one(number) && other(at))
        });
        others.extend(beside.map(|(_, words)| words));
        fit(&others, &all, category == Category::Person).then_some(one)
    }

    /// Whose the proposal `at` is, asked for a form of it: only of one that
    /// says more, so that this ends.
    fn whose_fuller(&self, at: usize, form: &Words) -> Option<Who> {
        (self.words[at].fuller(form)).then(|| self.whose(at, false))
    }

    /// Who the full name `words` of this document is, asked for its `form`;
    /// none where it was left as is, or never found.
    fn is(&self, words: &Words, form: &Words) -> Option<Who> {
        let seen = self.seen;
        if let Some((_, one, _)) = seen
            .named()
            .find(|(at, n, w)| seen.teaches[*at] && w.same(words) && seen.names.is_person(*n))
        {
            return Some(Ok(one));
        }
        let asked = (words.len() > 1)
            .then(|| {
                let mut asked = self.spans.iter().zip(&self.words);
                asked.position(|(find, w)| find.category == Category::Person && w.same(words))
            })
            .flatten()
            .filter(|at| !self.by_hand(&self.spans[*at]));
        self.whose_fuller(asked?, form)
    }

    /// Whether the lone word `words`, which is short for `full` alone in the
    /// document, that is `one`, may be somebody else whom the Project knows:
    /// decided as if they all stood in the document, too.
    pub fn fits_another(
        &self,
        words: &Words,
        full: &Rc<Words>,
        one: Option<Number>,
        theirs: Option<bool>,
        woman: Option<bool>,
    ) -> bool {
        let seen = self.seen;
        if words.len() != 1 {
            return false;
        }
        let others = seen.besides(words, (full, one, theirs), woman, &self.wordings);
        let all: Vec<_> = (others.iter().map(|(who, _)| *who)).chain([one]).collect();
        if seen.goes_by(words, woman, &all, theirs, &self.wordings) {
            return true;
        }
        if others.is_empty() {
            return false;
        }
        let is_other = |longer: &Longer| {
            let named = |full: &Rc<Words>| others.iter().any(|(_, w)| w == full);
            longer.words.as_ref().is_some_and(named)
        };
        let all = [&others[..], &[(one, full.clone())]].concat();
        self.longer(words, &all).iter().any(is_other)
    }

    /// Each longer person's name with `words` in it that the document has or
    /// only hints at, and those of `others`. A firm's doesn't count: "Whitlock
    /// & Crane LLP".
    fn longer(&self, words: &Words, others: &[(Option<Number>, Rc<Words>)]) -> Vec<Longer> {
        let seen = self.seen;
        let mut out: Vec<Longer> = Vec::new();
        let mut add = |full: &Rc<Words>, who: Option<Number>, lends: bool| {
            // Nothing is short for "ann.lee@x.invalid", whoever has it.
            if !words.within(full, true) || full.key().contains('@') {
                return;
            }
            let known = out.iter_mut().find(|one| {
                one.words.as_ref().is_some_and(|w| w.same(full))
                    && (who.is_none() || one.who.is_none() || one.who == who)
            });
            match known {
                Some(one) => {
                    one.who = one.who.or(who);
                    one.lends |= lends;
                }
                None => out.push(Longer {
                    words: Some(full.clone()),
                    who,
                    lends,
                }),
            }
        };
        let may = |category: Category| category == Category::Person;
        // They only take the word from others: no title makes it theirs.
        let mut behind: Vec<Longer> = Vec::new();
        let mut add = |full: &Rc<Words>, who: Option<Number>, lends: bool| {
            if words.len() == 1 && words.surname_behind(full) {
                let words = Some(full.clone());
                behind.push(Longer {
                    words,
                    who,
                    lends: false,
                });
            }
            add(full, who, lends);
        };
        for (at, number, full) in seen.named() {
            let (who, by_hand) = (seen.names.root(number), seen.open.marks[at].by_hand());
            if seen.names.category(who).is_none_or(may) {
                let person = seen.names.is_person(who);
                add(full, Some(who), !by_hand && person);
            }
        }
        for (find, full) in self.spans.iter().zip(&self.words) {
            if may(find.category) {
                let lends = find.category == Category::Person && !self.by_hand(find);
                add(full, None, lends);
            }
        }
        for (who, full) in others {
            add(full, *who, true);
        }
        // "Letter Ann Lee" hints at nobody longer.
        if words.len() == 1 {
            let mut said = HashSet::new();
            for near in (seen.text.occurrences(words, true).iter()).filter_map(|r| seen.half_of(r))
            {
                let full = Rc::new(Words::of(&seen.open.text[near]));
                if !said.insert(full.key()) {
                    continue;
                }
                // Nor does a part of a name that was looked at above.
                let mut all = seen.words.iter().chain(&self.words);
                if !all.any(|w| w.same(&full) || full.within(w, true)) {
                    out.push(Longer {
                        words: Some(full),
                        who: None,
                        lends: true,
                    });
                }
            }
        }
        let gone = || seen.open.marks.iter().any(|mark| mark.is_gone());
        if (words.len() == 1 || !out.is_empty()) && gone() {
            out.push(Longer {
                words: None,
                who: None,
                lends: false,
            });
        }
        // Of two that are the same person, the full name alone.
        let who = |one: &Longer| {
            let asked = || {
                self.words
                    .iter()
                    .position(|w| Some(w) == one.words.as_ref())
            };
            let new = || {
                Some(
                    self.whose_fuller(asked()?, words)?
                        .map(|n| seen.names.root(n)),
                )
            };
            one.who.map(Ok).or_else(new)
        };
        let shorter: Vec<bool> = (out.iter())
            .map(|one| {
                let inside =
                    |full: &Longer| Some(one.words.as_ref()?.within(full.words.as_ref()?, true));
                let apart =
                    |full: &Longer| matches!((who(one), who(full)), (Some(a), Some(b)) if a != b);
                (out.iter()).any(|full| inside(full) == Some(true) && !apart(full))
            })
            .collect();
        let mut shorter = shorter.into_iter();
        out.retain(|_| !shorter.next().unwrap_or_default());
        if words.len() == 1 && out.len() > 1 {
            // "Павлова" is Марина Павлова before it is a case of the name in
            // "Павлову Дмитрию Андреевичу", whose basic form nobody wrote
            // here; but Ирина's in "Павловой Ирине" it can be as well.
            let written = |one: &Longer, says: &dyn Fn(&Words) -> bool| {
                let Some(full) = &one.words else { return true };
                let all = seen.words.iter().chain(&self.words);
                let mut all = all.chain(others.iter().map(|(_, words)| words));
                all.any(|w| w.same(full) && says(w))
            };
            let exact: Vec<bool> = (out.iter())
                .map(|one| written(one, &|full| words.stands_in(full)))
                .collect();
            if exact.contains(&true) {
                let mut exact = exact.into_iter();
                out.retain(|one| {
                    exact.next().unwrap_or_default() || written(one, &|full| words.basic_in(full))
                });
            }
        }
        // "Титов" is no more Игорь Титов than the one of "Олега Титова".
        let surname =
            |one: &Longer| (one.words.as_ref()).is_some_and(|full| words.surname_in(full));
        if out.iter().any(surname) {
            let same = |a: &Longer, b: &Longer| match (who(a), who(b)) {
                (Some(a), Some(b)) => a == b,
                _ => matches!((&a.words, &b.words), (Some(a), Some(b)) if a.same(b)),
            };
            behind.retain(|other| !out.iter().any(|one| same(one, other)));
            out.append(&mut behind);
        }
        out
    }

    /// The key of somebody new with `words`: the first proposal here of the
    /// same ones, in any case form.
    fn first(&self, words: &Words) -> String {
        self.words
            .iter()
            .find(|w| self.wordings.one(w, words))
            .map_or_else(|| words.key(), |w| w.key())
    }
}

/// Where a known name stands, whether it is a lone word of one, and by which of
/// what is said it is known.
type KnownAt = (Range<usize>, Category, bool, Rc<Vec<usize>>);

/// What was decided in a document, and what of all that is `said` it hides:
/// just the words it was said of, and what is known by their name alone.
struct Decided<'s> {
    seen: &'s Seen<'s>,
    said: &'s [SaidBy],
    over: Decisions,
    /// The same without words that were left in another Project: what this one
    /// knows, nobody said there.
    here: Decisions,
    /// Where all words of a longer name are decided, and whose it is.
    whole: Vec<(Range<usize>, usize)>,
    whole_at: ByPlace,
}

impl<'s> Decided<'s> {
    /// An alias that the text says itself, one of `own`, is as one of its
    /// places.
    fn of(seen: &'s Seen<'s>, said: &'s [SaidBy], own: &[Range<usize>], known: &[KnownAt]) -> Self {
        let marks = |all: bool| {
            let over = (seen.open.over()).filter(|(_, said_in)| all || !seen.is_away(*said_in));
            let own = seen.fixed().map(|find| &find.range).chain(own);
            let own = own.map(|range| Over {
                range: range.clone(),
                replaced: true,
                left: None,
            });
            Decisions::of(over.map(|(over, _)| over).chain(own).collect())
        };
        let mut decided = Self {
            seen,
            said,
            over: marks(true),
            here: marks(false),
            whole: Vec::new(),
            whole_at: ByPlace::default(),
        };
        let long = known.iter().filter(|(.., lone, _)| !lone);
        let all = long.flat_map(|(range, .., who)| who.iter().map(move |one| (range, *one)));
        // What was said of "Ann Smith-Jones" is not said of Ann Smith.
        let hers = |range: &Range<usize>, one: usize| {
            !Words::of(&seen.open.text[range.clone()]).grown(&said[one].words)
        };
        decided.whole = all
            .filter(|(range, one)| decided.hides(range, Some(*one)) && hers(range, *one))
            .map(|(range, one)| (range.clone(), one))
            .collect();
        decided.whole_at = ByPlace::of(decided.whole.iter().map(|(range, _)| range));
        decided
    }

    fn ranges(&self) -> impl Iterator<Item = Range<usize>> {
        self.over.all.iter().map(|over| over.range.clone())
    }

    /// Whether nothing asks about `range` any more, which is known by what
    /// `who` of [`Self::said`] says, or was found.
    fn hides(&self, range: &Range<usize>, who: Option<usize>) -> bool {
        let who = who.map(|who| &self.said[who]);
        let over = match who {
            Some(one) if !one.here => &self.here,
            _ => &self.over,
        };
        self.seen.text.covered(range, over)
            || who.is_some_and(|one| {
                self.is_own_part(range, one, over) || self.is_left_firm(range, one.category, over)
            })
    }

    /// Whether the firm at `range` is that of words left there: the legal form
    /// is no part of its name, so what the user said of "Elm Row Ltd" is said
    /// of the "Elm Row" in it, and the other way round. What was asked about
    /// as a person says nothing of a firm: "Ann Lee" in "Ann Lee Ltd".
    fn is_left_firm(&self, range: &Range<usize>, category: Category, over: &Decisions) -> bool {
        let words = |at: &Range<usize>| Words::of(&self.seen.open.text[at.clone()]);
        let has = |a: &Range<usize>, b: &Range<usize>| a.start <= b.start && b.end <= a.end;
        let is_it = |left: &&Over| {
            (has(&left.range, range) || has(range, &left.range))
                && firm::same_words(&words(&left.range), &words(range))
        };
        let firm = Some(Category::Organization);
        let is_left = |over: &&Over| over.left == firm && self.still_left(range, over);
        category == Category::Organization
            && over.at(range).filter(is_left).any(|left| is_it(&left))
    }

    /// Whether the user said something of just these words, and of none of them
    /// since. What is left of a longer name is asked about like any other.
    fn is_answered(&self, find: &Span) -> bool {
        let (range, text) = (&find.range, &self.seen.text);
        let same = |over: &&Over| {
            let all = |a, b| text.is_all_of(a, b);
            over.left.is_some() && all(range, &over.range) && all(&over.range, range)
        };
        let mut said = self.here.at(range).filter(same);
        said.any(|over| self.still_left(range, over))
            || self.is_left_firm(range, find.category, &self.here)
    }

    /// Whether what the user said of the words `over` still counts for `range`
    /// in them. An alias there changes nothing, but the user's own later mark
    /// takes its words out of them, and a link's address was never read there.
    fn still_left(&self, range: &Range<usize>, over: &Over) -> bool {
        let open = self.seen.open;
        !open.is_wide(&over.range) || {
            let (rests, places): (Vec<_>, Vec<_>) =
                open.marks.iter().partition(|mark| mark.is_left());
            let [places, rests] =
                [places, rests].map(|all| all.iter().map(|mark| &mark.range).collect::<Vec<_>>());
            (self.seen.text).still_in(range, &over.range, &places, &rests)
        }
    }

    /// Whether `range` is in words that are decided and are that name's.
    fn is_own_part(&self, range: &Range<usize>, one: &SaidBy, over: &Decisions) -> bool {
        let inside = |at: &Range<usize>| at.start <= range.start && range.end <= at.end;
        let is_one = |other: &SaidBy| match (one.number, other.number) {
            (None, None) => one.words == other.words && one.category == other.category,
            (one, other) => one == other,
        };
        let whole = self.whole_at.touched(range).into_iter();
        let mut whole = whole.map(|at| &self.whole[at]);
        let is_left = |over: &&Over| !over.replaced && self.still_left(range, over);
        let mut left = over.at(range).filter(is_left);
        // What this document alone says hides nobody of the new Project.
        let counts = |at: &Range<usize>, other: &SaidBy| {
            one.here || !other.here || self.seen.text.covered(at, &self.here)
        };
        let is_one_at = |at, other| inside(at) && is_one(other) && counts(at, other);
        // A comment in them says another name of theirs, which nobody read.
        let read = |at: &Range<usize>| self.seen.text.reads(at, range);
        whole.any(|(at, who)| is_one_at(at, &self.said[*who]) && read(at))
            || left.any(|over| {
                let words = || Words::of(&self.seen.open.text[over.range.clone()]);
                let says = |words: Words| {
                    let mut its = self.said.iter().filter(|other| is_one(other));
                    its.any(|its| says_all(&words, &its.words, its.category))
                };
                // Nothing leaves before what waits here is decided.
                let waits = one.here && one.number.is_none();
                inside(&over.range) && (waits || says(words()))
            })
    }

    /// The words left in another Project that `range` has all of, where another
    /// document of this one says it.
    fn left_elsewhere(&self, range: &Range<usize>, who: &[usize]) -> Vec<Range<usize>> {
        if self.here.all.len() == self.over.all.len() || who.iter().all(|one| self.said[*one].here)
        {
            return Vec::new();
        }
        let marks = self.seen.open.marks.iter();
        let left = marks.filter(|mark| self.seen.is_away(mark.said_in()) && mark.over(range));
        left.map(|mark| mark.range.clone())
            .filter(|at| self.seen.text.is_all_of(range, at))
            .collect()
    }
}

/// Whether `words` are all of the known `name`, or a shorter form of a
/// person's.
fn says_all(words: &Words, name: &Words, category: Category) -> bool {
    words.same(name) || category == Category::Person && words.within(name, true)
}

impl Words {
    /// The key of somebody new whom only these words of `longer` name. Its
    /// other words have one of their own: what the user says of one half is
    /// not said of the other.
    fn half(&self, longer: &Self) -> String {
        format!("{} of {}", self.key(), longer.key())
    }
}

impl Seen<'_> {
    /// Whom the user gave `words` by hand: one word only in this document, a
    /// full name in any one of the Project, if that person goes by it. "Олег
    /// Титов" under Марк Титов was a slip there and says nothing elsewhere.
    pub fn given(&self, words: &Words, wordings: &Wordings) -> Vec<Number> {
        let here = self
            .named()
            .filter(|(at, ..)| self.open.marks[*at].by_hand());
        let there = (self.there())
            .filter(|one| one.by_hand && one.stands && words.len() > 1)
            .map(|one| (one.number, &one.words));
        (here.map(|(_, n, w)| (n, w)).chain(there))
            .filter(|(_, w)| wordings.one(w, words))
            .filter(|(n, w)| words.len() < 2 || self.is_called(*n, w))
            .map(|(n, _)| n)
            .collect()
    }

    /// Whether `number` goes by these `words` of it ([`goes_by`]).
    pub fn is_called(&self, number: Number, words: &Words) -> bool {
        let here = (self.named()).map(|(at, n, w)| (n, w, self.open.marks[at].by_hand()));
        let there = (self.elsewhere()).map(|(n, w, by_hand, _)| (n, w, by_hand));
        let all = here.chain(there).chain(self.remembered());
        let all: Vec<_> = (all.filter(|(n, ..)| *n == number))
            .map(|(_, w, by_hand)| (w.written.as_str(), by_hand))
            .collect();
        goes_by(&all, self.names.category(number)).contains(&words.written.as_str())
    }

    /// Whose these words are in the Project, by the full names there. A lone
    /// word is whoever's it is in this document, else somebody's of whom the
    /// Project knows no more, unless they are another person than a full name
    /// that it fits. Whom the user said it is elsewhere counts only where one
    /// full name fits it: "Okafor" may be Daniel or Samuel Okafor. `woman`:
    /// what the title before the words says; it rules people out.
    pub fn holders(
        &self,
        words: &Words,
        is: Category,
        woman: Option<bool>,
        wordings: &Wordings,
    ) -> Vec<Number> {
        // Each form it has: "Петрову" is his or hers.
        let fits = |w: &Rc<Words>| words.same(w) || words.len() != w.len() && w.len() > 1;
        let mut held: Vec<Number> = (self.full.iter())
            .filter(|(_, full)| full.iter().any(|w| wordings.one(words, w)))
            .filter(|(_, full)| words.len() > 1 || full.iter().all(fits))
            .map(|(number, _)| *number)
            .collect();
        let person = |n: &Number| self.names.is_person(*n);
        if words.len() > 1 {
            return held;
        }
        // "Mrs Whitlock" is nobody known as a Mr, nor the firm that the user
        // made of a Mr, and "Mr Whitlock" not Agnes.
        let may_be = |n: Number| !two(self.woman(n), woman);
        let people = held.iter().any(person);
        held.retain(|n| may_be(*n));
        if !held.iter().any(person) {
            held.retain(|n| !people || woman.is_some() && self.woman(*n) == woman);
            return held;
        }
        let placed = (self.named())
            .filter(|(at, ..)| self.teaches[*at])
            .map(|(_, n, w)| (n, w));
        let once = (self.once().filter(|(.., by_hand)| !by_hand)).map(|(n, w, _)| (n, w));
        let here: HashSet<Number> = (placed.chain(once))
            .filter(|(_, w)| wordings.one(words, w))
            .map(|(n, _)| n)
            .collect();
        if held.iter().any(|n| here.contains(n)) {
            held.retain(|n| here.contains(n));
            return held;
        }
        let mut full = self.fitting(words, wordings);
        full.retain(|one| one.is_none_or(may_be));
        if held.iter().any(|n| self.is_open(*n)) {
            // Whom it may be: a "Mr Whitlock" beside a "Mrs Whitlock", too.
            let open = self.perhaps(words, wordings).filter(|n| may_be(*n));
            let held_open = held.iter().copied().filter(|n| self.is_open(*n));
            full.extend((held_open.chain(open)).map(|n| Some(self.names.root(n))));
            let shares = |n: &Number| self.is_open(*n) && !self.is_other(*n, &full);
            let any = held.iter().any(shares);
            // A firm of this name says nothing of the people.
            held.retain(|n| any && (shares(n) || !person(n) && is != Category::Person));
            // "Mr Whitlock" is the one with that title before one without.
            let titled = |n: &Number| person(n) && woman.is_some() && self.woman(*n) == woman;
            if held.iter().any(titled) {
                held.retain(titled);
            }
        } else if full.len() > 1 {
            held.clear();
        }
        held
    }

    /// Whom the lone word `words` stands for in this document, or did once,
    /// but for those with the other title.
    fn stands_for(&self, words: &Words, woman: Option<bool>, wordings: &Wordings) -> Vec<Number> {
        let placed = (self.named())
            .filter(|(at, ..)| self.teaches[*at])
            .map(|(_, n, w)| (n, w));
        let once = (self.once().filter(|(.., by_hand)| !by_hand)).map(|(n, w, _)| (n, w));
        (placed.chain(once))
            .filter(|(n, w)| wordings.one(words, w) && !two(self.woman(*n), woman))
            .map(|(n, _)| n)
            .collect()
    }

    /// The people of the Project beside `one`, called `full` in this document,
    /// whose full names the lone `word` shortens; none: one who waits in
    /// another document to be replaced. Who has a full name with it here was
    /// looked at there, and "D. Okafor" is no second Daniel Okafor.
    fn besides(
        &self,
        word: &Words,
        (full, one, theirs): (&Rc<Words>, Option<Number>, Option<bool>),
        woman: Option<bool>,
        wordings: &Wordings,
    ) -> Vec<(Option<Number>, Rc<Words>)> {
        let root = |number: Number| self.names.root(number);
        let here: HashSet<Number> = (self.named())
            .filter(|(.., words)| word.within(words, true))
            .map(|(_, number, _)| root(number))
            .chain(one.map(root))
            .collect();
        let fits = |full: &Words| {
            (word.shortens(full) || word.surname_behind(full)) && !full.key().contains('@')
        };
        let known: Vec<_> = (self.full.iter())
            .filter(|(n, _)| self.names.is_person(**n))
            .flat_map(|(n, all)| all.iter().map(|w| (*n, w)))
            .filter(|(_, w)| fits(w))
            .collect();
        // Who is known already is looked at with their title.
        let waits: Vec<_> = self.waits_here().collect();
        let found = (self.said.finds.iter())
            .filter(|(_, category, only)| *category == Category::Person && self.others(*only))
            .map(|(words, ..)| words)
            .filter(|w| fits(w) && !known.iter().any(|(_, own)| wordings.one(own, w)))
            .filter(|w| !waits.iter().any(|own| wordings.one(own, w)));
        let may_be = |n: Number| woman.is_none() || !two(self.woman(n), woman);
        let known = (known.iter())
            .filter(|(n, _)| !here.contains(&root(*n)) && may_be(*n))
            .map(|(n, w)| (Some(root(*n)), *w));
        let all: Vec<_> = (known.chain(found.map(|w| (None, w))))
            .map(|(who, w)| (who, w.clone()))
            .collect();
        // Who has only initials beside the word may be one of the rest, unless
        // it is known whose they are.
        let same = |a: &Words, b: &Words| a.loose() && a.shortens(b);
        let group = one.map(|one| self.names.group(one)).unwrap_or_default();
        let mut its = (group.iter().filter_map(|n| self.full.get(n))).flatten();
        let known = its.any(|w| fits(w) && !w.loose());
        let titled = |who: &Option<Number>| who.and_then(|n| self.woman(n));
        let is_one = |(who, w): &&(Option<Number>, Rc<Words>)| {
            let may_be = |title: Option<bool>| !two(titled(who), title);
            (same(w, full) || !known && same(full, w)) && may_be(theirs)
                || (all.iter()).any(|(other, full)| same(w, full) && may_be(titled(other)))
        };
        (all.iter().filter(|one| !is_one(one)).cloned()).collect()
    }

    /// Whether somebody is known by the lone `word` alone and is none of `all`,
    /// whom it may be, or there are two such who are not one person: of a Mr
    /// and a Mrs Lee, Alex Lee can be one only.
    fn goes_by(
        &self,
        word: &Words,
        woman: Option<bool>,
        all: &[Option<Number>],
        theirs: Option<bool>,
        wordings: &Wordings,
    ) -> bool {
        let open = self.lone_people(word, wordings);
        let open: BTreeMap<Number, Option<bool>> = (open.map(|n| self.names.root(n)))
            .map(|n| (n, self.woman(n)))
            .filter(|(_, its)| woman.is_none() || !two(*its, woman))
            .collect();
        let mut may_be = open.clone();
        may_be.extend((all.iter().flatten()).map(|n| (self.names.root(*n), self.woman(*n))));
        let titled = |who: &BTreeMap<_, _>, woman| who.values().any(|its| *its == Some(woman));
        let apart = |(a, b): &(Number, Number)| {
            let (a, b) = (self.names.root(*a), self.names.root(*b));
            a != b
                && (open.contains_key(&a) && may_be.contains_key(&b)
                    || open.contains_key(&b) && may_be.contains_key(&a))
        };
        open.values().any(|its| two(*its, theirs))
            || [true, false]
                .iter()
                .any(|&w| titled(&open, w) && titled(&may_be, !w))
            || self.apart.iter().any(apart)
    }

    /// Whether `number` is a person of whom the Project knows a lone word only.
    pub fn is_open(&self, number: Number) -> bool {
        let group = self.names.group(number);
        let mut known = (group.iter().filter_map(|n| self.full.get(n))).flatten();
        self.names.is_person(number) && known.all(|w| w.len() < 2)
    }

    /// Whether `number` is somebody else than one of `all`: the user said so,
    /// or one is a Mr and the other a Mrs.
    fn is_other(&self, number: Number, all: &[Option<Number>]) -> bool {
        let root = |number: Number| self.names.root(number);
        let apart = |one: Number| {
            (self.apart.iter()).any(|(a, b)| {
                let pair = (root(*a), root(*b));
                pair == (root(number), one) || pair == (one, root(number))
            })
        };
        (all.iter().flatten()).any(|one| apart(*one) || two(self.woman(*one), self.woman(number)))
    }

    /// Whether the titles before `number`, and before all that is combined
    /// with it, are a woman's; none without one, or with both kinds.
    pub fn woman(&self, number: Number) -> Option<bool> {
        let root = self.names.root(number);
        let its = |n: Number| self.names.root(n) == root;
        let here = (self.named().filter(|(_, n, _)| its(*n)))
            .filter_map(|(at, ..)| self.text.woman(&self.open.marks[at].range));
        only(&here.chain(self.titles_there(root)).collect())
    }

    /// The titles before `number`, and before all that is combined with it,
    /// in the Project's other documents and on the Names page.
    fn titles_there(&self, number: Number) -> HashSet<bool> {
        let root = self.names.root(number);
        let there = (self.said.titles.iter())
            .filter(|(n, _, at)| Some(*at) != self.own && self.names.root(*n) == root)
            .map(|(_, woman, _)| *woman);
        // "Mr Whitlock", added on the Names page.
        let added = (self.names.group(root).into_iter())
            .filter_map(|n| self.names.get(n))
            .flat_map(|name| name.known().filter_map(|held| title(&held.words)));
        there.chain(added).collect()
    }

    /// Who is called `full` in the Project.
    fn called(&self, full: &Words, wordings: &Wordings) -> Option<Number> {
        let held = self.holders(full, Category::Person, None, wordings);
        let one = self.names.one_of(&held);
        one.filter(|one| self.names.is_person(*one))
            .map(|one| self.names.root(one))
    }

    /// Whether `full`, one of those that wait, is a woman's name, by the titles
    /// there and by those that the Project knows.
    pub fn woman_waiting(
        &self,
        full: &Words,
        waits: &[(Rc<Words>, Option<bool>)],
        wordings: &Wordings,
    ) -> Option<bool> {
        let one = self.called(full, wordings);
        let other = |w: &Words| w.len() > 1 && !w.within(full, true);
        let is_one = |w: &Words| {
            w.same(full) || one.is_some() && other(w) && self.called(w, wordings) == one
        };
        let here = (waits.iter())
            .filter(|(w, _)| is_one(w))
            .filter_map(|(_, woman)| *woman);
        let there = one.map(|one| self.titles_there(one)).unwrap_or_default();
        only(&here.chain(there).collect())
    }

    /// Where the people's names wait here to be replaced. The "Maya Hart" found
    /// in "Maya Hart Ltd" is nobody of this document.
    fn people_here(&self) -> &[Range<usize>] {
        self.people_here.get_or_init(|| {
            let finds = &self.open.finds;
            let names: Vec<_> = finds.iter().map(|find| find.range.clone()).collect();
            let firms: Vec<_> = (finds.iter())
                .filter(|find| find.category == Category::Organization)
                .map(|find| &find.range)
                .filter(|at| firm::has_form(&self.open.text[(*at).clone()]))
                .collect();
            let in_firm = |find: &Span| {
                let at = &find.range;
                let has = |firm: &&Range<usize>| {
                    overlap(firm, at) && (firm.start < at.start || at.end < firm.end)
                };
                firms.iter().any(has)
                    || self.open.in_firm(find, self.names)
                    || (self.firm_around(at, None, find.category, &names)).is_some()
            };
            let people = (self.open.waiting()).filter(|find| find.category == Category::Person);
            people
                .filter(|find| !in_firm(find))
                .map(|find| find.range.clone())
                .collect()
        })
    }

    /// The people's names that wait here to be replaced.
    pub fn waits_here(&self) -> impl Iterator<Item = Rc<Words>> {
        self.people_here().iter().map(|at| {
            let words = &self.open.text[at.clone()];
            Rc::new(Words::named(words, Some(Category::Person)))
        })
    }

    /// What the title before each of [`Self::waits_here`] says.
    pub fn titles_here(&self) -> impl Iterator<Item = Option<bool>> {
        (self.people_here().iter()).map(|at| self.text.woman(at))
    }

    /// Those, and the ones of the other documents.
    fn waiting(&self) -> &[Rc<Words>] {
        self.waiting.get_or_init(|| {
            let there = (self.said.finds.iter())
                .filter(|(_, category, only)| *category == Category::Person && self.others(*only))
                .map(|(words, ..)| words.clone());
            self.waits_here().chain(there).collect()
        })
    }

    /// Whether a `lone` word may be two people that the Project knows: the
    /// full names of two fit it, or somebody known by the word alone is not
    /// one of the others whom it may be.
    pub fn two_fit(&self, lone: &Words, wordings: &Wordings) -> bool {
        let mut all = self.fitting(lone, wordings);
        if all.len() > 1 {
            return true;
        }
        let open = (self.lone_people(lone, wordings)).filter(|_| lone.len() == 1);
        let open: Vec<Number> = open.map(|n| self.names.root(n)).collect();
        all.extend(open.iter().map(|n| Some(*n)));
        open.iter().any(|n| self.is_other(*n, &all))
    }

    /// The people whose full name a `lone` word shortens, by their roots; none:
    /// one who waits to be replaced. "D. Okafor" may be Daniel Okafor, and is
    /// no second one.
    fn fitting(&self, lone: &Words, wordings: &Wordings) -> Vec<Option<Number>> {
        if lone.len() != 1 {
            return Vec::new();
        }
        let shortens = |full: &Words| lone.shortens(full) && !full.key().contains('@');
        // Those who wait have no number: each is a known one, or one more.
        let mut fit: Vec<(Option<Number>, Vec<&Rc<Words>>)> = Vec::new();
        let named = (self.full.iter())
            .filter(|(number, _)| self.names.is_person(**number))
            .flat_map(|(number, all)| all.iter().map(|w| (Some(self.names.root(*number)), w)));
        let waiting = self.waiting().iter().map(|w| (None, w));
        for (who, full) in named.chain(waiting).filter(|(_, full)| shortens(full)) {
            let known = fit.iter_mut().find(|(one, all)| match who {
                Some(_) => *one == who,
                None => all.iter().any(|w| wordings.one(full, w)),
            });
            match known {
                Some((_, all)) => all.push(full),
                None => fit.push((who, vec![full])),
            }
        }
        let shorter = |one: &[&Rc<Words>], other: &[&Rc<Words>]| {
            let of = |words: &Words| other.iter().any(|full| words.shortens(full));
            (one.iter()).all(|words| words.loose() && of(words))
        };
        let own = (fit.iter()).filter(|(_, one)| !fit.iter().any(|(_, all)| shorter(one, all)));
        own.map(|(who, _)| *who).collect()
    }

    /// Whether `number` stands in this document for nobody but whom `words`
    /// may mean: "Bob Hart" there is no "Ann Lee".
    pub fn fits(&self, number: Number, words: &Words) -> bool {
        let here: Vec<_> = (self.named())
            .filter(|(at, n, _)| *n == number && !self.open.marks[*at].by_hand())
            .map(|(.., w)| w)
            .chain(
                self.once()
                    .filter(|(n, _, by_hand)| *n == number && !by_hand)
                    .map(|(_, w, _)| w),
            )
            .collect();
        fit(&here, words, self.names.is_person(number))
    }

    /// [`Self::fits`], in each other document too, and beside what the name
    /// holds.
    pub(crate) fn fits_everywhere(&self, number: Number, words: &Words) -> bool {
        let held = (self.names.get(number).into_iter()).flat_map(|name| name.known());
        let held: Vec<_> = (held.filter(|held| !held.by_hand))
            .filter_map(|held| self.known.get(held.words.as_str()))
            .collect();
        self.fits(number, words)
            && fit(&held, words, self.names.is_person(number))
            && self.documents.iter().enumerate().all(|(at, other)| {
                let there: Vec<_> = (other.places.iter())
                    .filter(|used| used.number == number && !used.by_hand)
                    .filter_map(|used| Some(self.said.words(used.words.as_deref()?)))
                    .collect();
                let there: Vec<_> = there.iter().collect();
                Some(at) == self.own || fit(&there, words, self.names.is_person(number))
            })
    }
}

/// The one of these titles; none where there are both kinds.
fn only(said: &HashSet<bool>) -> Option<bool> {
    said.iter().next().copied().filter(|_| said.len() == 1)
}

/// Whether one title is a man's and the other a woman's.
pub(super) fn two(one: Option<bool>, other: Option<bool>) -> bool {
    one.zip(other).is_some_and(|(one, other)| one != other)
}

/// Whether the fullest of `all` are `words`, in a longer or shorter form.
fn fit(all: &[&Rc<Words>], words: &Words, person: bool) -> bool {
    (all.iter())
        .filter(|w| !all.iter().any(|full| w.within(full, person)))
        .all(|w| {
            words.same(w)
                || words.within(w, person)
                || w.within(words, person)
                || !person && firm::one_firm(w, words)
        })
}

/// The words of `all`, without a lone case of another one: "Посла" of "Нил
/// Посол" says nothing about "после".
fn known_words(all: &[(Rc<Words>, Category)]) -> HashSet<String> {
    let lowers = |words: &Rc<Words>| words.lowers().map(str::to_owned).collect::<Vec<_>>();
    let said = all.iter().flat_map(|(words, _)| lowers(words)).collect();
    (all.iter()
        .filter(|(words, _)| !words.is_case(&said, |_| true)))
    .flat_map(|(words, _)| lowers(words))
    .collect()
}

/// `all`, and the words of a person's name that give them away alone, each with
/// the places in `all` of those that have it.
fn with_alone(all: &[(Rc<Words>, Category)]) -> Vec<(Rc<Words>, Category, Vec<usize>)> {
    let mut known: Vec<(Rc<Words>, Category, Vec<usize>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (from, (words, category)) in all.iter().enumerate() {
        let alone = match category {
            Category::Person => words.alone(),
            _ => Vec::new(),
        };
        for words in std::iter::once(words.clone()).chain(alone.into_iter().map(Rc::new)) {
            if words.is_empty() {
                continue;
            }
            let next = known.len();
            match *at.entry(words.key()).or_insert(next) {
                old if old < next => {
                    if *category == Category::Person {
                        known[old].1 = *category;
                    }
                    known[old].2.push(from);
                }
                _ => known.push((words, *category, vec![from])),
            }
        }
    }
    known
}
