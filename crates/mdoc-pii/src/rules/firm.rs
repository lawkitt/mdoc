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
    bare: Words,
    forms: Forms,
    /// One word at most is left without the form, articles and numbers aside:
    /// "Apple Ltd", "The Property Company", "Studio 54 Corp". Alone it says
    /// nothing.
    lone: bool,
}

impl Firm {
    fn same(&self, other: &Self) -> bool {
        self.bare.same(&other.bare)
    }
}

/// The words of `text` and where they are, "L.L.C" as "LLC".
fn pieces(text: &str) -> (Vec<Range<usize>>, Vec<String>) {
    let (mut at, mut words): (Vec<Range<usize>>, Vec<String>) = Default::default();
    let mut letter = false;
    for range in ranges(text) {
        let word = &text[range.clone()];
        let one = word.chars().count() == 1 && word.contains(char::is_alphabetic);
        match (at.last_mut(), words.last_mut()) {
            (Some(last), Some(run)) if letter && one && &text[last.end..range.start] == "." => {
                last.end = range.end;
                run.push_str(word);
            }
            _ => {
                at.push(range.clone());
                words.push(word.to_owned());
            }
        }
        letter = one;
    }
    (at, words)
}

/// Which of the `words` of `read`, at `at`, are left without its forms.
fn bare(read: &str, at: &[Range<usize>], words: &[String]) -> (Range<usize>, Forms) {
    let (mut from, mut to) = (0, words.len());
    let mut forms = Forms::new();
    if let Some(form) = limited_partnership(read, at, words) {
        forms.insert(form);
        to -= 2;
    }
    while let Some((form, n)) = form_at(&words[from..to], true) {
        // "Penrow & Co" is all a name.
        let before = (to - n).checked_sub(1).map(|k| at[k].end).unwrap_or(0);
        let joined = read[before..at[to - n].start].contains('&')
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
    (from..to, forms)
}

/// The "Co. KG" at the end of "Lorenz GmbH & Co. KG", as one more form.
fn limited_partnership(read: &str, at: &[Range<usize>], words: &[String]) -> Option<usize> {
    let to = words.len().checked_sub(2).filter(|to| *to > 0)?;
    let tail = words[to].eq_ignore_ascii_case("co") && words[to + 1] == "KG";
    let joined = read[at[to - 1].end..at[to].start].trim() == "&";
    (tail && joined && form_at(&words[..to], true).is_some()).then_some(usize::MAX)
}

/// Whether `text` is a firm's name with its legal form.
pub(super) fn has_form(text: &str) -> bool {
    let (at, words) = pieces(text);
    let (left, forms) = bare(text, &at, &words);
    !left.is_empty() && !forms.is_empty()
}

impl Words {
    /// The firm that these words name; none if they are only forms.
    pub(super) fn firm(&self) -> Option<Firm> {
        let (at, words) = pieces(&self.read);
        let (
            Range {
                start: from,
                end: to,
            },
            forms,
        ) = bare(&self.read, &at, &words);
        let counts = |word: &&String| {
            let article = ["the", "a", "an"].contains(&word.to_lowercase().as_str());
            !article && word.contains(char::is_alphabetic)
        };
        let bare = &self.read[at.get(from..to)?.first()?.start..at[to - 1].end];
        Some(Firm {
            bare: Words::named(bare, Some(Category::Organization)),
            forms,
            lone: words[from..to].iter().filter(counts).count() < 2,
        })
    }
}

/// Whether both name one firm, one of them perhaps without its form.
pub(super) fn one_firm(a: &Words, b: &Words) -> bool {
    let (Some(a), Some(b)) = (a.firm(), b.firm()) else {
        return false;
    };
    let without = a.forms.is_empty() || b.forms.is_empty();
    (a.forms == b.forms || without) && !(without && a.lone) && a.same(&b)
}

/// Whether both name one firm, one of them perhaps without its form, also by one
/// word: "Lorenz GmbH" is not "Lorenz GmbH & Co. KG".
pub(super) fn same_words(a: &Words, b: &Words) -> bool {
    let forms = |a: &Firm, b: &Firm| a.forms == b.forms || a.forms.is_empty() || b.forms.is_empty();
    matches!((a.firm(), b.firm()), (Some(a), Some(b)) if forms(&a, &b) && a.same(&b))
}

/// What the firms among `known` are called without their forms, where that is
/// no person's name, each with that one's place among them.
pub(super) fn without_forms(known: &[(Rc<Words>, Category)]) -> Vec<(usize, Rc<Words>)> {
    let of = |one: Category| {
        let all = known.iter().enumerate();
        all.filter_map(move |(at, (words, category))| (*category == one).then_some((at, words)))
    };
    let firms = of(Category::Organization).filter_map(|(at, words)| Some((at, words.firm()?)));
    let firms: Vec<_> = firms
        .filter(|(_, firm)| !firm.forms.is_empty() && !firm.lone)
        .collect();
    if firms.is_empty() {
        return Vec::new();
    }
    let mut people: HashMap<String, Vec<&Words>> = HashMap::new();
    for (_, words) in of(Category::Person) {
        people.entry(words.letters()).or_default().push(words);
    }
    let person = |bare: &Words| {
        let alike = people.get(&bare.letters());
        alike.is_some_and(|alike| alike.iter().any(|words| words.same(bare)))
    };
    (firms.into_iter().filter(|(_, firm)| !person(&firm.bare)))
        .map(|(at, firm)| (at, Rc::new(firm.bare)))
        .collect()
}

/// Whether `text` begins with a legal form.
pub(super) fn is_form(text: &str) -> bool {
    form_at(&pieces(text).1, false).is_some()
}

/// Whether `text` is a legal form and nothing else: "Ltd".
pub(super) fn only_form(text: &str) -> bool {
    let (at, words) = pieces(text);
    let own = match limited_partnership(text, &at, &words) {
        Some(_) => words.len() - 2,
        None => words.len(),
    };
    form_at(&words, false).is_some_and(|(_, n)| n == own)
}

/// The known firm at `range` of `text` with the forms beside it: "Elm Row" of
/// "Elm Row LLP" may be another one than "Elm Row Ltd".
pub(super) fn with_form(text: &str, range: Range<usize>) -> Range<usize> {
    const OPEN: [char; 4] = ['«', '"', '“', '„'];
    const CLOSE: [char; 4] = ['»', '"', '”', '“'];
    let named = Words::of(&text[range.clone()]).firm();
    if named.is_none_or(|firm| firm.lone || !firm.forms.is_empty()) {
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
        let after = beyond(text, wide.end, true);
        let (at, words) = pieces(after);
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
    let before = beyond(text, range.start, false);
    let (at, words) = pieces(before);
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
/// goes.
fn beyond(text: &str, at: usize, after: bool) -> &str {
    let long = |all: &mut dyn Iterator<Item = char>| all.take(80).map(char::len_utf8).sum();
    match after {
        true => {
            let n: usize = long(&mut text[at..].chars());
            &text[at..at + n]
        }
        false => {
            let n: usize = long(&mut text[..at].chars().rev());
            &text[at - n..at]
        }
    }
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
        let own = words
            .firm()
            .filter(|own| own.forms.is_empty() && !own.lone)?;
        let known = self.seen.firms().iter();
        let known = known.filter(|(n, _)| self.stands_here(*n));
        let asked = self.firms().iter().map(|(_, firm)| firm);
        let forms: BTreeSet<&Forms> = (known.map(|(_, firm)| firm).chain(asked))
            .filter(|firm| !firm.forms.is_empty() && firm.same(&own))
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
        let own = (words.firm()).filter(|own| !own.lone || !own.forms.is_empty())?;
        let same = |firm: &Firm| firm.same(&own);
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
                true if !without.is_empty() && !own.lone => one(without),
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
