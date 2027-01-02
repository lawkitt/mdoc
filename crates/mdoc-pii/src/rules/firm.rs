//! The legal form is no part of a firm's name: "Quennell Estates Ltd" is
//! called "Quennell Estates" too.
use super::{
    open::Span,
    records::Number,
    whose::{Asked, Seen, Who},
    words::{Text, Words, ranges},
};
use crate::{
    Category,
    legal_forms::{form_at, is_short},
};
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

/// The firm that `range` of `text`, a known or found name, is part of: the name
/// with the legal form right beside it, and all that stands in quotes with it
/// there. `person`: it is a person's, so the form must stand closer. `whole`:
/// the name that a word belongs to.
pub(super) fn around(
    text: &str,
    range: &Range<usize>,
    person: bool,
    whole: impl Fn(Range<usize>) -> Range<usize>,
) -> Option<Range<usize>> {
    let (at, words) = pieces(&text[range.clone()]);
    let (left, forms) = bare(&text[range.clone()], &at, &words);
    let left = at.get(left)?;
    let core = range.start + left.first()?.start..range.start + left.last()?.end;
    if !forms.is_empty() {
        // "Lee Limited", taken for a person's, or "Lee GmbH" before "& Co. KG".
        let wide = with_form(text, core.clone(), person)
            .or_else(|| with_form(text, quoted(text, &core)?, person))?;
        let has = wide.start <= range.start && range.end <= wide.end;
        return (has && (person || wide != *range)).then_some(wide);
    }
    // "Lee Ltd has paid", said in quotes, is no name as a whole.
    let name = with_form(text, joined(text, range, whole), person);
    name.or_else(|| with_form(text, quoted(text, range)?, person))
}

/// `core` with the legal form right beside it.
fn with_form(text: &str, core: Range<usize>, person: bool) -> Option<Range<usize>> {
    let beside = |gap: &str, comma: bool| {
        let lines = gap.matches('\n').count();
        let blank = |c: char| c.is_whitespace() || comma && c == ',';
        gap.contains(char::is_whitespace)
            && lines < if person { 1 } else { 2 }
            && gap.chars().all(blank)
    };
    let mut end = core.end;
    loop {
        let after = beyond(text, end, true);
        let (at, words) = pieces(after);
        let Some((_, n)) = form_at(&words, false) else {
            break;
        };
        // "Elm Row inc VAT", and "ИП" is the person himself.
        if words[0] == "inc" || person && words[0] == "ИП" {
            break;
        }
        let gap = &after[..at[0].start];
        let gap = if end == core.end {
            gap
        } else {
            gap.trim_start_matches('.')
        };
        let to = end + at[n - 1].end;
        if !beside(gap, !person || end != core.end) || goes_on(text, to, &words[0]) {
            break;
        }
        end = to;
    }
    if end != core.end {
        return Some(core.start..partnership(text, end));
    }
    let before = beyond(text, core.start, false);
    let (at, words) = pieces(before);
    let (_, n) = form_at(&words, true)?;
    let first = &words[words.len() - n];
    // "Director of Elm Row Ltd Ann Lee": a Latin form stands after its name.
    let gap = &before[at[at.len() - 1].end..];
    (!first.is_ascii() && !(person && first == "ИП") && beside(gap, false))
        .then(|| core.start - before.len() + at[at.len() - n].start..core.end)
}

/// Where the form that ends at `end` is over: "Lorenz GmbH" is another firm than
/// "Lorenz GmbH & Co. KG".
fn partnership(text: &str, end: usize) -> usize {
    let blank = |c: char| c.is_whitespace() && c != '\n';
    let tail = || {
        let after = text[end..].trim_start_matches(|c| c == '.' || blank(c));
        let after = after.strip_prefix('&')?.trim_start_matches(blank);
        let after = after.strip_prefix("Co").or(after.strip_prefix("CO"))?;
        let kg = after.strip_prefix('.').unwrap_or(after);
        kg.trim_start_matches(blank).strip_prefix("KG")
    };
    let rest = tail().filter(|rest| !rest.starts_with(char::is_alphanumeric));
    rest.map_or(end, |rest| text.len() - rest.len())
}

/// The name at `range` with those that "&" joins to it, each as `whole` as it
/// is: "Lee & Sons", "Ann Lee & Bob Hart". A legal form ends the name before
/// "&": "Elm Row Ltd & Bob Hart Ltd" are two.
fn joined(
    text: &str,
    range: &Range<usize>,
    whole: impl Fn(Range<usize>) -> Range<usize>,
) -> Range<usize> {
    let Range { mut start, mut end } = *range;
    // "Petrov-Vodkin", "O'Connor"; one that a line end parts is not read here.
    let letter = |c: char| c.is_alphanumeric() || ['-', '‑', '\'', '’'].contains(&c);
    let name = |at: &Range<usize>| {
        text[at.clone()].starts_with(char::is_uppercase)
            && !text[..at.start].trim_end().ends_with(['-', '‑'])
            && !text[at.clone()].ends_with(['-', '‑'])
    };
    // No firm has more names than these.
    let mut left = MOST_NAMES;
    while let Some(before) = text[..start].strip_suffix(" & ") {
        left -= 1;
        if left == 0 {
            return range.clone();
        }
        let from = before.trim_end_matches(letter).len();
        let marks = before[from..].len() - before[from..].trim_start_matches(['\'', '’']).len();
        let one = from + marks..before.len();
        if !name(&one) || only_form(&text[one.clone()]) {
            break;
        }
        start = whole(one).start;
    }
    while let Some(after) = text[end..].strip_prefix(" & ") {
        left -= 1;
        if left == 0 {
            return range.clone();
        }
        let from = text.len() - after.len();
        let one = from..text.len() - after.trim_start_matches(letter).len();
        if !name(&one) {
            break;
        }
        // "Lee & Co. Ltd", "Lee & Co & Sons Ltd": no name of its own.
        if text[one.clone()].eq_ignore_ascii_case("co") {
            end = one.end + usize::from(text[one.end..].starts_with('.'));
            continue;
        }
        let all = whole(one);
        end = all.end;
        if has_form(&text[all]) {
            break;
        }
    }
    start..end
}

/// The one of `names` that `word` is in, or the one that it is half of.
pub(super) fn whole(
    text: &Text,
    source: &str,
    names: &[Range<usize>],
    word: Range<usize>,
) -> Range<usize> {
    let has = |at: &&Range<usize>| at.start <= word.start && word.end <= at.end;
    let known = names.iter().filter(has).max_by_key(|at| at.len()).cloned();
    let half = || {
        text.half_of(&word)
            .filter(|at| !has_form(&source[at.clone()]))
    };
    known
        .filter(|at| *at != word)
        .or_else(half)
        .unwrap_or(word.clone())
}

/// Whether the `form` that ends at `at` is the next name's: "ООО «Ромашка»"
/// after "Анна Кравец", and "Company Secretary", as it is spelled out.
fn goes_on(text: &str, at: usize, form: &str) -> bool {
    let next = &text[at..];
    // "Co-Director" has no form in it; "Ltd's" has.
    if next.starts_with(['-', '‑']) {
        return true;
    }
    if let Some(rest) = next.strip_prefix(['\'', '’']) {
        let ending = rest.split(|c: char| !c.is_alphanumeric()).next();
        return !matches!(ending, Some("" | "s" | "S"));
    }
    let own = next.trim_start_matches([' ', '\u{a0}']);
    let long = !is_short(form) || !form.is_ascii();
    own.len() < next.len()
        && (!form.is_ascii() && own.starts_with(['«', '"', '“', '„'])
            || long && own.starts_with(char::is_uppercase))
}

/// The quotation on one line that `range` stands in, with its marks.
fn quoted(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let pairs = [('«', "»"), ('“', "”"), ('„', "“”"), ('"', "\"")];
    let from = text.floor_char_boundary(range.start.saturating_sub(QUOTED));
    let to = text.floor_char_boundary(range.end + QUOTED);
    let before = text[from..range.start].rsplit('\n').next()?;
    let after = text[range.end..to].split('\n').next()?;
    pairs.iter().find_map(|(open, close)| {
        let from = before.rfind(*open)?;
        let inside = &before[from + open.len_utf8()..];
        // An odd one opens where both marks are the same.
        let opens = *open != '"' || before.matches('"').count() % 2 == 1;
        let (to, mark) = after.match_indices(|c| close.contains(c)).next()?;
        // Neither a quotation in another one, nor over a table's cells.
        let marks = ['«', '»', '“', '”', '„', '"', '|'];
        let plain = !inside.contains(marks) && !after[..to].contains(marks);
        (opens && plain).then(|| range.start - before.len() + from..range.end + to + mark.len())
    })
}

/// As far as a line is looked through for quotation marks, in bytes.
const QUOTED: usize = 10_000;
/// As many names "&" joins to one.
const MOST_NAMES: usize = 8;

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
    pub(super) fn is_person(&self, words: &Words) -> bool {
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
