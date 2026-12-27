//! The legal form is no part of a firm's name: "Quennell Estates Ltd" is
//! called "Quennell Estates" too.
use super::{
    open::Span,
    records::Number,
    whose::{Asked, Seen, Who},
    words::{Words, ranges},
};
use crate::{Category, legal_forms::form_at};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    rc::Rc,
};

/// Which forms a name has; none: it is written without one.
type Forms = BTreeSet<usize>;

pub(super) struct Firm {
    /// Its words without the form.
    pub bare: Words,
    forms: Forms,
}

impl Words {
    /// The firm that these words name. None where fewer than two words are
    /// left without the form, articles and numbers aside: "Apple Ltd", "The
    /// Property Company", "Studio 54 Corp".
    pub(super) fn firm(&self) -> Option<Firm> {
        let at = ranges(&self.read);
        let words: Vec<&str> = at.iter().map(|at| &self.read[at.clone()]).collect();
        let (mut from, mut to) = (0, words.len());
        let mut forms = Forms::new();
        while let Some((form, n)) = form_at(&words[from..to], true) {
            // "Penrow & Co" is all a name.
            let before = (to - n).checked_sub(1).map(|k| at[k].end).unwrap_or(0);
            let joined = self.read[before..at[to - n].start].contains('&')
                || (to - n).checked_sub(1).is_some_and(|k| words[k] == "and");
            if joined {
                break;
            }
            forms.insert(form);
            to -= n;
        }
        while let Some((form, n)) = form_at(&words[from..to], false) {
            forms.insert(form);
            from += n;
        }
        let counts = |word: &&&str| {
            let article = ["the", "a", "an"].contains(&word.to_lowercase().as_str());
            !article && word.contains(char::is_alphabetic)
        };
        if words[from..to].iter().filter(counts).count() < 2 {
            return None;
        }
        let bare = &self.read[at[from].start..at[to - 1].end];
        Some(Firm {
            bare: Words::named(bare, Some(Category::Organization)),
            forms,
        })
    }
}

/// Whether both name one firm, one of them perhaps without its form.
pub(super) fn one_firm(a: &Words, b: &Words) -> bool {
    let (Some(a), Some(b)) = (a.firm(), b.firm()) else {
        return false;
    };
    let forms = a.forms == b.forms || a.forms.is_empty() || b.forms.is_empty();
    forms && a.bare.same(&b.bare)
}

/// What the firms among `known` are called without their forms, where that is
/// no person's name.
pub(super) fn without_forms(known: &[(Rc<Words>, Category)]) -> Vec<Rc<Words>> {
    let of = |one: Category| known.iter().filter(move |(_, category)| *category == one);
    let firms = of(Category::Organization).filter_map(|(words, _)| words.firm());
    let firms: Vec<_> = firms.filter(|firm| !firm.forms.is_empty()).collect();
    if firms.is_empty() {
        return Vec::new();
    }
    let mut people: HashMap<String, Vec<&Words>> = HashMap::new();
    for (words, _) in of(Category::Person) {
        people.entry(words.letters()).or_default().push(words);
    }
    let person = |bare: &Words| {
        let alike = people.get(&bare.letters());
        alike.is_some_and(|alike| alike.iter().any(|words| words.same(bare)))
    };
    (firms.into_iter().filter(|firm| !person(&firm.bare)))
        .map(|firm| Rc::new(firm.bare))
        .collect()
}

/// The known firm at `range` of `text` with the forms beside it: "Elm Row" of
/// "Elm Row LLP" may be another one than "Elm Row Ltd".
pub(super) fn with_form(text: &str, range: Range<usize>) -> Range<usize> {
    const OPEN: [char; 4] = ['«', '"', '“', '„'];
    const CLOSE: [char; 4] = ['»', '"', '”', '“'];
    let named = Words::of(&text[range.clone()]).firm();
    if named.is_none_or(|firm| !firm.forms.is_empty()) {
        return range;
    }
    // Over a line break, but not into the next paragraph.
    let beside = |gap: &str, marks: &[char]| {
        gap.contains(char::is_whitespace)
            && gap.matches('\n').count() < 2
            && gap.chars().all(|c| c.is_whitespace() || marks.contains(&c))
    };
    let mut wide = range.clone();
    loop {
        let (at, after) = beyond(text, wide.end, true);
        let words: Vec<&str> = at.iter().map(|at| &after[at.clone()]).collect();
        // "Elm Row inc VAT".
        let form = form_at(&words, false).filter(|_| words[0] != "inc");
        let marks: &[char] = match wide.end == range.end {
            true => &[',', '»', '"', '”', '“'],
            false => &[',', '.'],
        };
        match form {
            Some((_, n)) if beside(&after[..at[0].start], marks) => wide.end += at[n - 1].end,
            _ => break,
        }
    }
    let opened = text[..range.start].chars().next_back();
    if text[range.end..wide.end].starts_with(CLOSE)
        && let Some(open) = opened.filter(|c| OPEN.contains(c))
    {
        wide.start -= open.len_utf8();
    }
    if wide != range {
        return wide;
    }
    let (at, before) = beyond(text, range.start, false);
    let words: Vec<&str> = at.iter().map(|at| &before[at.clone()]).collect();
    let Some((_, n)) = form_at(&words, true) else {
        return range;
    };
    let gap = &before[at[at.len() - 1].end..];
    if !beside(gap, &OPEN) {
        return range;
    }
    let close = |c: &char| gap.contains(OPEN) && CLOSE.contains(c);
    let close = text[range.end..].chars().next().filter(close);
    let start = range.start - before.len() + at[at.len() - n].start;
    start..range.end + close.map_or(0, char::len_utf8)
}

/// The text just before or `after` the place `at`, as far as the longest form
/// goes, and where its words are.
fn beyond(text: &str, at: usize, after: bool) -> (Vec<Range<usize>>, &str) {
    let long = |all: &mut dyn Iterator<Item = char>| all.take(80).map(char::len_utf8).sum();
    let part = match after {
        true => {
            let n: usize = long(&mut text[at..].chars());
            &text[at..at + n]
        }
        false => {
            let n: usize = long(&mut text[..at].chars().rev());
            &text[at - n..at]
        }
    };
    (ranges(part), part)
}

impl Seen<'_> {
    /// Whether somebody of the Project has these words as a full name.
    fn is_person(&self, words: &Words) -> bool {
        let people = self.full.iter().filter(|(n, _)| self.names.is_person(**n));
        people
            .flat_map(|(_, full)| full)
            .any(|full| full.same(words))
    }

    /// Whose `words` are by the firm they name, with nothing asked about.
    pub(super) fn firm(&self, words: &Words) -> Option<Number> {
        Asked::of(self, Vec::new()).firm(words)?.ok()
    }

    /// The firms of the Project, by their full names there.
    pub(super) fn firms(&self) -> &[(Number, Firm)] {
        self.firms.get_or_init(|| {
            let firm = |n: &Number| self.names.category(*n) == Some(Category::Organization);
            (self.full.iter().filter(|(n, _)| firm(n)))
                .flat_map(|(n, full)| full.iter().filter_map(|words| Some((*n, words.firm()?))))
                .collect()
        })
    }
}

impl Asked<'_> {
    /// The firms asked about, each with its place among the finds.
    fn firms(&self) -> &[(usize, Firm)] {
        self.firms.get_or_init(|| {
            (self.spans.iter().zip(&self.words).enumerate())
                .filter(|(_, (find, _))| find.category == Category::Organization)
                .filter_map(|(at, (_, words))| Some((at, words.firm()?)))
                .collect()
        })
    }

    /// Whose `words` without a form are where firms of two forms stand in the
    /// document, whoever has these words elsewhere: "Elm Row" beside "Elm Row
    /// Ltd" and "Elm Row LLP". None: there are no two.
    pub(super) fn of_two_firms(&self, words: &Words) -> Option<Who> {
        let own = words.firm().filter(|own| own.forms.is_empty())?;
        let known = self.seen.firms().iter();
        let known = known.filter(|(n, _)| self.stands_here(*n));
        let asked = self.firms().iter().map(|(_, firm)| firm);
        let forms: BTreeSet<&Forms> = (known.map(|(_, firm)| firm).chain(asked))
            .filter(|firm| !firm.forms.is_empty() && firm.bare.same(&own.bare))
            .map(|firm| &firm.forms)
            .collect();
        if forms.len() < 2 {
            return None;
        }
        let here = self.said_here(words);
        match self.seen.names.one_of(&here) {
            Some(one) => Some(Ok(one)),
            None => self.firm(words),
        }
    }

    /// Whose `words`, an organization's that nobody has, are by the firm they
    /// name. None: the legal form says nothing about them.
    pub(super) fn firm(&self, words: &Words) -> Option<Who> {
        let own = words.firm()?;
        let same = |firm: &Firm| firm.bare.same(&own.bare);
        let known: Vec<_> = (self.seen.firms().iter())
            .filter(|(_, firm)| same(firm))
            .collect();
        let asked: Vec<_> = (self.firms().iter())
            .filter(|(_, firm)| same(firm))
            .collect();
        let forms = |here: bool| -> BTreeSet<&Forms> {
            let known = known.iter().filter(|(n, _)| !here || self.stands_here(*n));
            (known.map(|(_, firm)| &firm.forms))
                .chain(asked.iter().map(|(_, firm)| &firm.forms))
                .filter(|forms| !forms.is_empty())
                .collect()
        };
        let which = || format!("which {}", own.bare.key());
        let one = |numbers: Vec<Number>| self.seen.names.one_of(&numbers).ok_or_else(which);
        let of = |form: &Forms| -> Who {
            let numbers = |form: &Forms| -> Vec<Number> {
                let with = known.iter().filter(|(_, firm)| firm.forms == *form);
                with.map(|(n, _)| *n).collect()
            };
            let (with, without) = (numbers(form), numbers(&Forms::new()));
            // "Elm Row Ltd" is "Elm Row", unless there is an "Elm Row LLP".
            match forms(false).iter().all(|other| *other == form) {
                _ if !with.is_empty() => one(with),
                true if !without.is_empty() => one(without),
                _ => {
                    let first = asked.iter().find(|(_, firm)| firm.forms == *form);
                    Err(first.map_or_else(|| words.key(), |(at, _)| self.words[*at].key()))
                }
            }
        };
        if !own.forms.is_empty() {
            return Some(of(&own.forms));
        }
        let person = |(find, words): (&Span, &Rc<Words>)| {
            find.category == Category::Person && words.same(&own.bare)
        };
        if self.seen.is_person(&own.bare) || self.spans.iter().zip(&self.words).any(person) {
            return None;
        }
        // Those of this document, or else of the others.
        let mut all = forms(true);
        if all.is_empty() {
            all = forms(false);
        }
        let mut who = all.into_iter().map(of);
        let first = who.next()?;
        let root = |who: &Who| who.clone().map(|n| self.seen.names.root(n));
        let alone = who.all(|other| root(&other) == root(&first));
        Some(if alone { first } else { Err(which()) })
    }
}
