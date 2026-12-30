//! Who may be the same: the loose names of a Project, each with all it may
//! be. mdoc only asks; the user joins or keeps them apart.
use crate::names::Listed;
use mdoc_pii::{
    Category,
    merge_hints::{Someone, may_be_same},
    rules::{Document, Names, Number, title, untitled},
};
use mdoc_vault::Known;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// A loose name ("Okafor") and all whom it may be. `T`: what an app knows
/// names by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question<T> {
    pub name: T,
    pub fits: Vec<T>,
    /// Whether an answer counts in the whole Project, also for later
    /// documents. If not, it counts for those that `name` stands in now.
    pub everywhere: bool,
}

/// A name, with all that is joined to it.
pub(crate) struct One<T> {
    pub who: T,
    pub category: Category,
    /// What it goes by.
    pub words: Vec<String>,
    /// What the titles before it say: a woman's or not.
    pub titles: BTreeSet<bool>,
}

/// The questions about `all`, but for the pairs that are `apart`. `again`:
/// which of some words are asked about again in each new document, whoever they
/// are here.
pub(crate) fn questions<T: Clone>(
    all: &[One<T>],
    apart: impl Fn(&T, &T) -> bool,
    again: impl FnOnce(&[&str]) -> Vec<bool>,
) -> Vec<Question<T>> {
    let people = all.iter().map(|one| Someone {
        category: one.category,
        words: one.words.iter().map(String::as_str).collect(),
        woman: (one.titles.first().copied()).filter(|_| one.titles.len() == 1),
    });
    let people: Vec<_> = people.collect();
    let pairs: BTreeSet<_> = (may_be_same(&people).into_iter())
        .filter(|(one, other)| !apart(&all[*one].who, &all[*other].who))
        .collect();
    let mut of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (name, whom) in &pairs {
        of.entry(*name).or_default().push(*whom);
    }
    let asked: Vec<(usize, &str)> = (of.keys())
        .filter(|name| people[**name].category == Category::Person)
        .flat_map(|name| people[*name].words.iter().map(|words| (*name, *words)))
        .collect();
    let words: Vec<_> = asked.iter().map(|(_, words)| *words).collect();
    let again: BTreeSet<usize> = (asked.iter().zip(again(&words)))
        .filter_map(|((name, _), again)| again.then_some(*name))
        .collect();
    let loose =
        |at: usize| (all[at].words.iter()).all(|words| fullness(words, all[at].category).0 < 2);
    let question = |(name, whom): (usize, Vec<usize>)| {
        // "D. Okafor" is Daniel or somebody of his own: Okafor may be Daniel.
        // "Daniel Robert" is a full name beside "Daniel Roberts": both fit.
        let shorter = |one: usize, two: usize| pairs.contains(&(one, two)) && loose(one);
        let fits = whom
            .iter()
            .filter(|one| !whom.iter().any(|two| shorter(**one, *two)));
        Question {
            name: all[name].who.clone(),
            fits: fits.map(|one| all[*one].who.clone()).collect(),
            everywhere: !again.contains(&name),
        }
    };
    of.into_iter().map(question).collect()
}

/// How much of a name `words` say: how many whole words, and how many with the
/// initials. A person's title is none of them: "Mr Okafor" is a lone surname.
pub fn fullness(words: &str, category: Category) -> (usize, usize) {
    let own = match category {
        Category::Person => untitled(words),
        _ => words.to_owned(),
    };
    let words = || own.split_whitespace();
    // "J." is an initial, and so is "**J.**".
    let own = |word: &str| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .chars()
            .count()
    };
    let whole = words().filter(|word| own(word) > 1);
    (whole.count(), words().count())
}

/// The questions about the names of `known`, as [`list`] has them, but for the
/// pairs of `dismissed`: those the user said are two. A name that stands in no
/// document may be somebody's, but isn't asked about.
///
/// [`list`]: crate::names::list
pub fn of_project(
    known: &mut Known,
    list: &[Listed],
    dismissed: &[(Number, Number)],
) -> Vec<Question<Number>> {
    let apart = Apart::of(known.names(), dismissed);
    let all = names(known, list);
    let nowhere = Document::default();
    let again = |words: &[&str]| known.project().asked_again(&nowhere, words);
    let mut questions = questions(&all, |a, b| apart.has(*a, *b), again);
    let standing = list.iter().filter(|one| !one.documents.is_empty());
    let standing: HashSet<_> = standing.map(|one| known.names().root(one.number)).collect();
    questions.retain(|one| standing.contains(&one.name));
    questions
}

/// The names of `list` that show.
pub(crate) fn names(known: &mut Known, list: &[Listed]) -> Vec<One<Number>> {
    let mut shown: BTreeMap<Number, One<Number>> = BTreeMap::new();
    let one = |who, category| One {
        who,
        category,
        words: Vec::new(),
        titles: BTreeSet::new(),
    };
    for listed in list {
        let root = known.names().root(listed.number);
        let category = (known.names().seen(root)).map_or(listed.category, |(.., own)| own);
        let name = (shown.entry(root)).or_insert_with(|| one(root, category));
        let called = listed.words[..listed.called].iter().cloned();
        name.titles
            .extend(called.clone().filter_map(|words| title(&words)));
        name.words.extend(called);
    }
    let project = known.project();
    for used in project.documents.iter().flat_map(|one| &one.places) {
        if let Some(name) = shown.get_mut(&project.names.root(used.number)) {
            name.titles.extend(used.woman);
        }
    }
    let all = shown.into_values();
    all.filter(|one| !one.words.is_empty()).collect()
}

/// The pairs that the user said are two, by the names they show as now.
pub(crate) struct Apart(HashSet<(Number, Number)>);

impl Apart {
    pub fn of(names: &Names, dismissed: &[(Number, Number)]) -> Self {
        let root = |number: &Number| names.root(*number);
        let pairs = dismissed.iter().map(|(a, b)| pair(root(a), root(b)));
        Self(pairs.collect())
    }

    pub fn has(&self, a: Number, b: Number) -> bool {
        self.0.contains(&pair(a, b))
    }

    /// Whether `one` is in a pair.
    pub fn any(&self, one: Number) -> bool {
        self.0.iter().any(|(a, b)| one == *a || one == *b)
    }
}

fn pair(a: Number, b: Number) -> (Number, Number) {
    (a.min(b), a.max(b))
}
