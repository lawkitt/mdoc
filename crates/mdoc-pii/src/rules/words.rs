//! What the rules know of language: a name's words, whether two names are the
//! same words, whether one is a shorter form of the other, and where words
//! stand in a Markdown text. Everything that reads case forms or formatting
//! is here, over the crate's matcher and [`Reading`].
use super::open::overlap;
use crate::{
    Category,
    full_names::{
        ADDRESS, MONTHS, TITLES, cyrillic, is_particle, opens_surname, split_full_name,
        stands_for_nobody, woman_by_title,
    },
    lookalikes::{Mixed, Script, as_latin, either, mixed, one_script, script, unmixed},
    name_forms::{
        common_word, form_of, given_forms, nicknames, patronymic_after_name, sentence_start_near,
        woman_by_patronymic,
    },
    reading::{self, Part, Reading},
    surnames,
    values::amount,
    view::{mojibake_space, note_marker},
    wordings::{self, InTextCause},
};
use std::{
    borrow::Cow,
    cell::OnceCell,
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// What parts a word from the one before it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Gap {
    /// Another paragraph, row or list item.
    Apart,
    Joined,
    Blank,
    Mark(String),
}

#[derive(Clone, Debug)]
struct Word {
    lower: String,
    capital: bool,
    /// More than an initial.
    long: bool,
    /// One letter that is a word where it stands ([`letter_word`]).
    apart: bool,
    gap: Gap,
    /// The nominatives it may be a case of; none for a word without cases.
    bases: Vec<String>,
    /// The surnames it may be another case of ([`surnames::basic`]).
    cases: Vec<String>,
    /// The names in Latin letters that it may be with an "s": "Müllers".
    with_s: Vec<String>,
    /// The surnames of a family it may name, which is none of them alone.
    family: Vec<String>,
    /// A first name or a patronymic: "Иванов" is no family of one.
    given: bool,
    /// The surname of a full name.
    surname: bool,
    /// What hyphens and apostrophes make one word of.
    parts: Vec<Word>,
    /// It in Latin letters, where nothing says that it is Cyrillic: "TАМАРА".
    latin: Option<Box<Word>>,
}

/// Letters that are words.
const LETTER_WORDS: [&str; 10] = ["а", "в", "и", "к", "о", "с", "у", "я", "a", "i"];

/// Whether the letter at `k` of `words`, with no full stop after it, is a word
/// and no initial: where a name would begin with it, "С Орлова" and "A Hart",
/// and a Russian one between two words too, "ОРЛОВ И ПЕТРОВ". In a row with a
/// letter that is no word it is an initial: "A M Lee", but no "И С ОРЛОВА".
fn letter_word<'w>(words: impl Fn(usize) -> Option<&'w Word>, k: usize, first: bool) -> bool {
    let a_word = |word: &Word| LETTER_WORDS.contains(&word.lower.as_str());
    let blank = |k: usize| words(k).filter(|word| word.gap == Gap::Blank);
    let (Some(letter), Some(next)) = (words(k).filter(|w| a_word(w)), blank(k + 1)) else {
        return false;
    };
    let initial = |word: &&Word| word.capital && !word.long;
    let after = (k + 1..).map_while(|k| blank(k).filter(initial));
    let before = (0..k)
        .rev()
        .map_while(|k| blank(k + 1).and(words(k)).filter(initial));
    (first || next.long && letter.lower.chars().any(is_cyrillic))
        && !(letter.capital && after.chain(before).any(|word| !a_word(word)))
}

/// Whether a note's mark is glued to `word`: "3Anna" and "Jo3", but not "3D",
/// "12Б" or "Q3".
fn noted(word: &str) -> bool {
    let bare = word.trim_matches(char::is_numeric);
    let second = bare.chars().nth(1);
    bare.len() < word.len() && (second.is_some_and(char::is_lowercase) || bare.chars().count() > 2)
}

/// Endings of men's surnames that women have with an "а".
const MENS: [&str; 5] = ["ов", "ев", "ёв", "ин", "ын"];

impl Word {
    fn new(written: &str, gap: Gap, mixed_as: Mixed) -> Self {
        let read = unmixed(written, mixed_as);
        let latin = (mixed_as == Mixed::Whole && mixed(written))
            .then(|| as_latin(&read))
            .flatten()
            .filter(|latin| *latin != read)
            .map(|latin| Box::new(Self::new(&latin, gap.clone(), Mixed::Sure)));
        let read: String = read.nfc().map(plain).collect();
        let lower = read.to_lowercase();
        let bare = read.trim_start_matches(char::is_numeric);
        let capital = if noted(&read) { bare } else { &read }.starts_with(char::is_uppercase);
        let mut parts = Vec::new();
        let mut mark = String::new();
        for part in written
            .split_inclusive(HYPHENS)
            .filter(|_| written.contains(HYPHENS))
        {
            let gap = match mark.is_empty() {
                true => gap.clone(),
                false => Gap::Mark(mark),
            };
            let bare = part.trim_end_matches(HYPHENS);
            mark = part[bare.len()..].chars().map(plain).collect();
            parts.push(Self::new(bare, gap, mixed_as));
        }
        let russian = lower.chars().any(is_cyrillic);
        let bases = if russian { bases(&lower) } else { Vec::new() };
        let (cases, family) = match russian {
            true => more_bases(&lower, &bases, capital),
            false => Default::default(),
        };
        Self {
            parts,
            given: russian && !nicknames(&lower).is_empty(),
            surname: false,
            bases,
            cases,
            with_s: match capital && !russian {
                true => surnames::without_s(&lower),
                false => Vec::new(),
            },
            family,
            long: lower.chars().count() > 1,
            apart: false,
            capital,
            lower,
            gap,
            latin,
        }
    }

    fn parts(&self) -> &[Self] {
        match self.parts.is_empty() {
            true => std::slice::from_ref(self),
            false => &self.parts,
        }
    }

    fn letters(&self) -> usize {
        self.lower.chars().filter(|c| c.is_alphabetic()).count()
    }

    fn hyphened(&self) -> bool {
        matches!(&self.gap, Gap::Mark(mark) if mark == "-" || mark == "'")
    }

    /// "a near miss" has none.
    fn is_title(&self) -> bool {
        TITLES.contains(&self.lower.as_str()) && (self.capital || self.lower != "miss")
    }

    /// Whether it is a title where a name follows: "Herr Weber".
    fn is_title_before(&self) -> bool {
        self.is_title() || self.lower != "miss" && woman_by_title(&self.lower).is_some()
    }

    /// Whether it joins two people: "and". "y", "e" and "i" stand inside one
    /// person's name.
    fn is_and(&self) -> bool {
        matches!(self.lower.as_str(), "and" | "und" | "et" | "и")
    }

    /// One word, or a case form of it.
    fn alike(&self, other: &Self) -> bool {
        // "Толстую" is no case of a man's "Толстой", which is one of "Толстая".
        let cases = |a: &Self, b: &Self| {
            a.cases.contains(&b.lower)
                || b.cases.contains(&a.lower)
                || !surnames::like_adjective(&a.lower)
                    && !surnames::like_adjective(&b.lower)
                    && a.cases.iter().any(|base| b.cases.contains(base))
        };
        // "Ильины" are not the "Ильина" of a full name, but "Марины" is a case.
        let family = |a: &Self, b: &Self| surnames::may_be_family(&a.lower) && b.surname;
        // The Пётр of "Анна и Пётр Петровы" is a "Петров", but a "Шмидтов" is
        // no "Шмидт".
        let one_of = |a: &Self, b: &Self| {
            a.surname
                && surnames::may_be_family(&a.lower)
                && a.family.iter().any(|base| b.bases.contains(base))
        };
        self.either_way(other, |a, b| {
            a.lower == b.lower
                // "Daniels" may be somebody's surname.
                || b.surname && a.with_s.contains(&b.lower)
                || one_of(a, b)
                || one_of(b, a)
                || !family(a, b)
                    && !family(b, a)
                    && (a.bases.iter().any(|base| b.bases.contains(base)) || cases(a, b))
        })
    }

    /// Whether it may name whoever is known as `name`, or that one's family.
    fn may_be(&self, name: &Self) -> bool {
        self.either_way(name, |a, name| {
            let known = |base: &String| {
                let small = !a.capital && surnames::like_adjective(base);
                *base == name.lower
                    || name.bases.contains(base)
                    || !small && name.cases.contains(base)
            };
            let of_first_name = name.given && a.lower.ends_with('в');
            // "Бельские" and "Бельских", but no "Кредиторы" and "Кредиторов".
            let one = |base: &String| surnames::own_kind(base) && name.family.contains(base);
            known(&a.lower)
                || a.with_s.contains(&name.lower)
                || a.bases.iter().chain(&a.cases).any(known)
                || !of_first_name && (a.family.iter()).any(|base| known(base) || one(base))
        })
    }

    fn either_way(&self, other: &Self, is: impl Fn(&Self, &Self) -> bool) -> bool {
        (self.readings()).any(|a| other.readings().any(|b| is(a, b)))
    }

    /// It, and as it may read too.
    fn readings(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.latin.as_deref())
    }

    /// What it is found by.
    fn keys(&self) -> impl Iterator<Item = &String> {
        self.readings().flat_map(|word| {
            let bases = word.bases.iter().filter(|base| **base != word.lower);
            let more = word.cases.iter().chain(&word.family).chain(&word.with_s);
            std::iter::once(&word.lower).chain(bases).chain(more)
        })
    }

    fn nick_of(&self, given: &Self) -> bool {
        let nick = |name: &String| nicknames(name).contains(&self.lower.as_str());
        let form = |name: &String| {
            nicknames(name)
                .iter()
                .any(|n| self.bases.iter().any(|b| b == n))
        };
        nick(&given.lower) || given.bases.iter().any(|name| nick(name) || form(name))
    }

    /// Whether it is the surname of the two in a case that hides it: "Седову"
    /// beside "Олегу". "Ильину" is one beside a man's name in the same case,
    /// but "Ирину Гринь" and "Нина Сорока" are women.
    fn surname_before(&self, first: &Self) -> bool {
        let of = |word: &Self, ends: [&str; 2]| {
            (word.bases.iter()).any(|base| ends.iter().any(|end| base.ends_with(end)))
        };
        let known = |word: &Self| word.bases.iter().any(|base| !nicknames(base).is_empty());
        let same = [("у", "у"), ("ым", "ом")];
        let same =
            || (same.iter()).any(|(a, b)| self.lower.ends_with(a) && first.lower.ends_with(b));
        !known(self)
            && !of(first, ["ов", "ев"])
            && (of(self, ["ов", "ев"]) || of(self, ["ин", "ын"]) && same())
    }

    fn initial_of(&self, other: &Self) -> bool {
        !self.long && !self.apart && other.lower.starts_with(&self.lower)
    }

    /// A man's surname beside the woman's it may be read from: "Петров" is a
    /// relative of "Петрова", not she. "Толстой" may be one of "Толстая", and
    /// "Петровы" are a family.
    fn relative_of(&self, other: &Self) -> bool {
        if surnames::two_own(&self.lower, &other.lower) {
            return true;
        }
        let Some(stem) = other.lower.strip_suffix('а') else {
            return false;
        };
        MENS.iter().any(|s| stem.ends_with(s))
            && (self.lower == stem || self.lower.strip_suffix("ым") == Some(stem))
    }

    /// Whether it can be a form of `surname`, whose bearer's patronymic says
    /// whether it is a `woman`: "Павловой" is none of "Павлову Дмитрию
    /// Андреевичу".
    fn fits_gender(&self, surname: &Self, woman: Option<bool>) -> bool {
        let Some(her) = woman.filter(|_| self.lower != surname.lower) else {
            return true;
        };
        let known = |base: &&String| surname.lower == **base || surname.cases.contains(base);
        (surname.basic(woman)).any(|base| self.bases.contains(base))
            || (self.cases.iter().chain([&self.lower]))
                .filter(known)
                .any(|base| surnames::of_woman(base).is_none_or(|woman| woman == her))
    }

    /// The basic forms it may have, of "Павлов" and "Павлова" the one that a
    /// `woman` has or has not.
    fn basic(&self, woman: Option<bool>) -> impl Iterator<Item = &String> {
        self.bases.iter().filter(move |base| match woman {
            Some(true) => !self.bases.iter().any(|her| surname_of_both(base, her)),
            Some(false) => !self.bases.iter().any(|his| surname_of_both(his, base)),
            None => true,
        })
    }
}

impl Word {
    /// Whether it can only be a Russian name's basic form: "Орлов".
    fn is_basic(&self) -> bool {
        let declines = || given_forms(&self.lower).len() > 1;
        matches!(&self.bases[..], [_]) && declines()
    }

    /// Whether it reads as another case of a Russian name: "Павлову". A woman's
    /// own name can be a case of a man's: "Марина", but not "Дмитрия".
    fn is_case(&self) -> bool {
        let known = |name: &String| !nicknames(name).is_empty();
        let mut others = self.bases.iter().filter(|base| **base != self.lower);
        match self.lower.ends_with(['а', 'я']) {
            true => {
                woman_by_patronymic(&self.lower) == Some(false)
                    || !known(&self.lower) && others.any(known)
            }
            false => others.next().is_some(),
        }
    }
}

/// Whether `his` surname has the woman's form `her`: "Павлов", "Павлова".
fn surname_of_both(his: &str, her: &str) -> bool {
    MENS.iter().any(|end| his.ends_with(end)) && her.strip_suffix('а') == Some(his)
}

/// Whether `her` is `his` with the ending that a woman's own name has too, or
/// one of the two is a family's.
fn own_of_woman(his: &str, her: &str) -> bool {
    if surnames::two_own(his, her) {
        return true;
    }
    match her.strip_suffix('а') {
        Some("павл") => his == "павел",
        Some(stem) => stem == his && !his.ends_with("ич"),
        None => {
            (her.strip_suffix('я')).is_some_and(|stem| his.strip_suffix(['й', 'ь']) == Some(stem))
        }
    }
}

/// `text` with plain letters for the Latin ones with accents: "Müller" is
/// "Muller".
pub(super) fn latin(text: &str) -> String {
    let mut plain = String::new();
    for c in text.nfd().filter(|c| !is_combining_mark(*c)) {
        match c {
            'ß' => plain += "ss",
            'æ' | 'Æ' => plain += "ae",
            'œ' | 'Œ' => plain += "oe",
            'þ' | 'Þ' => plain += "th",
            'ø' | 'Ø' => plain.push('o'),
            'ł' | 'Ł' => plain.push('l'),
            'đ' | 'Đ' | 'ð' | 'Ð' => plain.push('d'),
            'ı' => plain.push('i'),
            c => plain.push(c),
        }
    }
    plain
}

fn is_cyrillic(c: char) -> bool {
    script(c) == Some(Script::Cyrillic)
}

/// The nominatives that `word` (lowercase Cyrillic) is a case form of, by
/// the matcher's own tables read backwards, itself included.
fn bases(word: &str) -> Vec<String> {
    const ENDINGS: [&str; 21] = [
        "", "а", "я", "у", "ю", "е", "и", "ы", "ом", "ем", "ым", "им", "ой", "ей", "ии", "ию",
        "ией", "ия", "ием", "ого", "ому",
    ];
    const NOMINATIVE: [&str; 8] = ["", "а", "я", "ия", "ий", "й", "ь", "ая"];
    // Each part has forms of its own; a chain of them is no name.
    if word.matches('-').count() > 2 {
        return vec![word.to_owned()];
    }
    if let Some((first, rest)) = word.split_once('-') {
        let rest = bases(rest);
        return (bases(first).iter())
            .flat_map(|a| rest.iter().map(move |b| format!("{a}-{b}")))
            .collect();
    }
    let mut found = vec![word.to_owned()];
    if !cyrillic(word) {
        return found;
    }
    let mut base = String::new();
    for ending in ENDINGS.iter().chain(&["ую"]) {
        let Some(stem) = (word.strip_suffix(ending)).filter(|s| s.chars().count() >= 2) else {
            continue;
        };
        // The two given names that lose a vowel, which the tables don't have.
        let whole = match stem {
            "павл" => Some("павел"),
            "льв" => Some("лев"),
            _ => None,
        };
        found.extend(whole.map(str::to_owned));
        for nominative in NOMINATIVE {
            base.clear();
            base.extend([stem, nominative]);
            // "Ивановы" are a family, but "Вовы" is Вова's.
            let family = nominative == "а"
                && *ending == "ы"
                && ["ов", "ев"].iter().any(|end| stem.ends_with(end))
                && stem.chars().count() > 3;
            if !found.contains(&base) && !family && form_of(word, &base) {
                found.push(base.clone());
            }
        }
    }
    found
}

/// The surnames beside `known`, its [`bases`], that `word` (lowercase
/// Cyrillic) is another case of, and those whose family it may be.
fn more_bases(word: &str, known: &[String], capital: bool) -> (Vec<String>, Vec<String>) {
    if word.matches('-').count() > 2 {
        return Default::default();
    }
    let new = |found: Vec<String>| -> Vec<String> {
        let new = |base: &String| base != word && !known.contains(base);
        found.into_iter().filter(new).collect()
    };
    let Some((first, rest)) = word.split_once('-') else {
        return match cyrillic(word) {
            true => {
                let (cases, family) = surnames::basic(word, capital);
                (new(cases), new(family))
            }
            false => Default::default(),
        };
    };
    // Each part has forms of its own: "Кравца-Белого".
    let [one, other] = [first, rest].map(|part| {
        let bases = bases(part);
        let (cases, family) = more_bases(part, &bases, capital);
        ([bases, cases].concat(), family)
    });
    let both = |one: &[String], other: &[String]| -> Vec<String> {
        let with = |a| other.iter().map(move |b| format!("{a}-{b}"));
        one.iter().flat_map(with).collect()
    };
    let family = [
        both(&one.1, &other.0),
        both(&one.0, &other.1),
        both(&one.1, &other.1),
    ];
    (new(both(&one.0, &other.0)), new(family.concat()))
}

/// A letter, a hyphen or an apostrophe as each keyboard writes it.
fn plain(c: char) -> char {
    match c {
        '’' => '\'',
        '\u{2010}' | '\u{2011}' => '-',
        // Most Russian texts don't tell them apart.
        'ё' => 'е',
        'Ё' => 'Е',
        c => c,
    }
}

/// The words of `text` with their ranges. A word ends where Latin and
/// Cyrillic letters meet of no [`one_script`], at each of `cuts`, and before
/// a possessive "'s".
fn tokens(text: &str, cuts: &[usize], mixed: Mixed) -> Vec<(Range<usize>, Gap)> {
    let mut cuts = cuts.to_vec();
    cuts.sort_unstable();
    let cut = |at: usize| cuts.binary_search(&at).is_ok();
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut open: Option<usize> = None;
    let mut before: Option<Script> = None;
    // The letters that are of one script, which, and whether of either.
    let mut run: (usize, Option<Script>, bool) = (0, None, false);
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        // Also where what follows it is no word of the same.
        let space = mojibake_space(&text[at..]) || c == 'Â' && cut(at + c.len_utf8());
        let part = (c.is_alphanumeric() || is_combining_mark(c)) && !space && !note_marker(c);
        if c.is_alphabetic() && at >= run.0 {
            let letter = |(i, c): &(usize, char)| {
                (c.is_alphabetic() || is_combining_mark(*c)) && (*i == 0 || !cut(at + i))
            };
            let rest = text[at..].char_indices().take_while(letter).last();
            let end = rest.map_or(at, |(i, c)| at + i + c.len_utf8());
            let letters = &text[at..end];
            run = (end, one_script(letters, mixed), either(letters, mixed));
        }
        // "TАМАРА" meets neither.
        let script = script(c).filter(|_| !run.2);
        let script = script.map(|own| run.1.unwrap_or(own));
        let meets = script.is_some() && before.is_some() && script != before;
        if let Some(start) = open
            && (meets || cut(at))
        {
            found.push(start..at);
            open = None;
            before = None;
        }
        if part {
            if open.is_none() && !is_combining_mark(c) {
                open = Some(at);
            }
            before = script.or(before);
            continue;
        }
        let Some(start) = open else { continue };
        let after = &text[at + c.len_utf8()..];
        let own = matches!(c, '\'' | '’')
            && (possessive(after) || after.starts_with(['s', 'S']) && cut(at + c.len_utf8() + 1));
        let joins = HYPHENS.contains(&c)
            && !cut(at + c.len_utf8())
            && after.starts_with(char::is_alphanumeric)
            && !own;
        if !joins {
            found.push(start..at);
            open = None;
            before = None;
            if own {
                chars.next();
            }
        }
    }
    found.extend(open.map(|start| start..text.len()));
    let mut end = 0;
    (found.into_iter())
        .map(|range| {
            let between = &text[end..range.start];
            end = range.end;
            let gap = match between.trim_matches(|c: char| c.is_whitespace() || c == 'Â') {
                _ if between.contains('\n') => Gap::Apart,
                "" if between.is_empty() => Gap::Joined,
                "" => Gap::Blank,
                mark => {
                    let words: Vec<_> = mark.split_whitespace().collect();
                    let mark: String = words.join(" ").chars().map(plain).collect();
                    // "Anna - Maria" is no "Anna-Maria".
                    let dash = mark == "-" && between.contains(char::is_whitespace);
                    Gap::Mark(if dash { " - ".to_owned() } else { mark })
                }
            };
            (range, gap)
        })
        .collect()
}

/// The name `written` with no line end after a hyphen, in a quoted mail too.
/// The hyphen stays before a capital ("Smith-\nJones"). Before a small letter
/// it stays if it is `kept`; where that is not said, if another one follows in
/// the word: "Barrow-\nin-Furness", but "Whit-\nlock".
pub(super) fn rejoined(written: &str, kept: Option<bool>) -> Cow<'_, str> {
    if !written.contains("-\n") && !written.contains("-\r\n") {
        return Cow::Borrowed(written);
    }
    let letter = |c: char| c.is_alphabetic() || is_combining_mark(c);
    let mut pieces = written.split_inclusive('-');
    let mut read = String::new();
    let mut rest = written;
    while let Some(piece) = pieces.next() {
        rest = &rest[piece.len()..];
        read.push_str(piece);
        let next = rest.trim_start_matches(LINE_START);
        let breaks = rest.starts_with(['\r', '\n']) && next.starts_with(char::is_alphabetic);
        if !breaks || !read.trim_end_matches('-').ends_with(letter) {
            continue;
        }
        let word = next.split(char::is_whitespace).next().unwrap_or_default();
        let kept =
            word.starts_with(char::is_uppercase) || kept.unwrap_or_else(|| word.contains(HYPHENS));
        if !kept {
            read.pop();
        }
        rest = next;
        pieces = next.split_inclusive('-');
    }
    Cow::Owned(read)
}

/// Where the words of `text` are.
pub(super) fn ranges(text: &str) -> Vec<Range<usize>> {
    tokens(text, &[], Mixed::Sure)
        .into_iter()
        .map(|(at, _)| at)
        .collect()
}

/// Whether `after`, right after an apostrophe, is the "s" of a possessive.
fn possessive(after: &str) -> bool {
    after
        .strip_prefix(['s', 'S'])
        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
}

/// Whether `word`, a single one in small letters, is no name. The words here
/// are no [`common_word`]: that one also counts for full names and capitals.
fn ordinary(word: &str) -> bool {
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        // "don't" is no Don.
        "and", "bank", "bond", "book", "bridge", "can", "chance", "child", "close", "court",
        "day", "don", "drew", "early", "east", "english", "fields", "fine", "free", "french",
        "friend", "gates", "gold", "good", "hall", "hand", "head", "home", "house", "judge",
        "key", "land", "lord", "major", "means", "mills", "moon", "more", "north", "order",
        "pool", "post", "pound", "power", "powers", "purchase", "read", "rice", "ring", "round",
        "sales", "self", "sharp", "small", "south", "spring", "still", "street", "strong",
        "sweet", "the", "trust", "van", "wall", "waters", "way", "weeks", "well", "wells",
        "west", "winter", "wise", "won", "worth",
        // Only the forms that are words: "мартой" is Марта.
        "август", "августа", "августе", "августом", "августу", "весна", "весне", "весной",
        "весну", "весны", "глава", "главе", "главой", "главу", "главы", "голова", "голове",
        "головой", "голову", "головы", "дан", "дана", "доле", "долей", "доли", "долю", "доля",
        "зима", "зиме", "зимой", "зиму", "зимы", "король", "королю", "короля", "марка", "марке",
        "марки", "марку", "марта", "марте", "марту", "мая", "мороз", "мороза", "морозы", "нам",
        "победа", "победе", "победой", "победу", "победы", "поле", "полей", "полю", "поля",
        "правда", "правде", "правду", "правды", "рад", "рада", "раде", "раду", "рады", "рае",
        "раю", "рая", "сам", "сама", "самой", "самом", "саму", "суд", "суда", "суде", "судом",
        "суду", "том", "тома", "томе", "томом", "тому",
        // Those that a surname which loses a vowel has: "Посол", "День".
        "после", "для", "дне", "дни", "дню", "дня",
    ];
    common_word(word) || WORDS.contains(&word)
}

/// Whether the title in `written`, a name with one, is a woman's.
pub fn title(written: &str) -> Option<bool> {
    let one = written.trim().contains(char::is_whitespace);
    one.then(|| Text::of(written, &[]).woman(&(0..written.len())))?
}

/// A person's name as it reads without a title: "Whitlock" of "Mr Whitlock".
pub fn untitled(written: &str) -> String {
    Words::of(written).read
}

/// Whether `written` has the words of `name`, in any case form, or a part of
/// them: "Lee" of "Ann Lee".
pub fn is_part(written: &str, name: &str, person: bool) -> bool {
    let (words, name) = (Words::of(written), Words::of(name));
    words.same(&name) || words.within(&name, person)
}

/// A name's words, without its title, formatting and line breaks.
#[derive(Clone, Debug, Default)]
pub(super) struct Words {
    /// As an AI reads them.
    pub read: String,
    /// As the text has them.
    pub written: String,
    words: Vec<Word>,
    /// Known to be no person's: "B Plan" is not the firm "Plan B".
    thing: bool,
    /// Its other readings, where a hyphen stands at a line end: "Smith-\njones"
    /// may be "Smith-jones", and "Ander-\nson-Smith" "Anderson-Smith".
    hyphened: Vec<Words>,
}

impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        self.lower().eq(other.lower()) && (self.reads(other, 0) || other.reads(self, 0))
    }
}
impl Eq for Words {}

impl Words {
    pub fn of(written: &str) -> Self {
        Self::reading(written, Mixed::Sure)
    }

    fn reading(written: &str, mixed: Mixed) -> Self {
        let whole = rejoined(written, None);
        let hyphened = [true, false].map(|kept| rejoined(written, Some(kept)));
        let hyphened = hyphened.iter().filter(|other| **other != whole);
        let hyphened = hyphened.map(|other| Self::reading(other, mixed)).collect();
        let mut read = reading::flow(&whole).into_owned();
        let mut found = tokens(&read, &[], mixed);
        // "Dr" of "Drагунов" is none.
        let apart = |k: usize| found.get(k + 1).is_none_or(|(_, gap)| *gap != Gap::Joined);
        let titles = (found.iter().enumerate())
            .take_while(|(k, (at, _))| {
                TITLES.contains(&read[at.clone()].to_lowercase().as_str()) && apart(*k)
            })
            .count();
        // Titles alone stay: a firm may be called "MS".
        if titles < found.len() {
            found.drain(..titles);
            let from = found[0].0.start;
            for (at, _) in &mut found {
                *at = at.start - from..at.end - from;
            }
            read.drain(..from);
        }
        let mut words: Vec<Word> = (found.into_iter())
            .map(|(at, gap)| Word::new(&read[at], gap, mixed))
            .collect();
        for k in 0..words.len() {
            words[k].apart = letter_word(|k| words.get(k), k, k == 0);
        }
        if words.len() > 1 && words.iter().all(|word| word.bases.is_empty()) {
            // "Müller, Sabine" and "S. Müller".
            let first = matches!(&words[1].gap, Gap::Mark(mark) if mark == ",");
            let surname = match first {
                true => Some(0),
                false => words.iter().rposition(|word| word.long),
            };
            if let Some(k) = surname {
                words[k].surname = true;
            }
        }
        if words.iter().any(|word| !word.bases.is_empty()) {
            let (mut surname, mut given) = split_full_name(&read).unwrap_or_default();
            if let [one, other] = &words[..]
                && let (true, first, last) = match one.surname_before(other) {
                    true => (true, one, other),
                    false => (other.surname_before(one), other, one),
                }
            {
                (surname, given) = (first.lower.clone(), vec![last.lower.clone()]);
            }
            // The Нина of "Нина Сорока" only ends like a surname.
            let unsure = matches!(&words[..], [one, other] if one.lower.ends_with("ина")
                && other.bases.iter().all(|base| nicknames(base).is_empty()));
            if unsure && words[0].lower == surname {
                surname.clear();
            }
            for word in &mut words {
                let of = |base: &String| *base == word.lower || word.bases.contains(base);
                word.given |= given.iter().any(of);
                word.surname = !word.given && of(&surname);
            }
        }
        Self {
            read,
            written: written.to_owned(),
            words,
            thing: false,
            hyphened,
        }
    }

    pub fn named(written: &str, category: Option<Category>) -> Self {
        let thing = category.is_some_and(|category| category != Category::Person);
        let mut words = Self::of(written);
        words.hyphened.iter_mut().for_each(|one| one.thing = thing);
        Self { thing, ..words }
    }

    /// Whether `is` holds of the two, each as it may read at its line ends.
    fn at_line_ends(&self, other: &Self, is: impl Fn(&Self, &Self) -> bool) -> bool {
        (self.read_at_line_ends()).any(|a| other.read_at_line_ends().any(|b| is(a, b)))
    }

    /// Whether a hyphen at a line end gives it another reading.
    pub(super) fn over_lines(&self) -> bool {
        !self.hyphened.is_empty()
    }

    /// With only the reading that is shown.
    pub(super) fn as_shown(&self) -> Self {
        Self {
            hyphened: Vec::new(),
            ..self.clone()
        }
    }

    fn read_at_line_ends(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.hyphened)
    }

    /// One for each spelling.
    pub fn key(&self) -> String {
        let mut key = String::new();
        for (n, word) in self.words.iter().enumerate() {
            key += match &word.gap {
                _ if n == 0 => "",
                Gap::Apart => "\n",
                Gap::Joined => "",
                Gap::Blank => " ",
                Gap::Mark(mark) => mark,
            };
            key += if word.capital { "^" } else { "" };
            key += &word.lower;
        }
        key
    }

    /// Whether these words, all of them, are `name` as it may be written:
    /// in any case form and in capitals; `turn`: from which word of it on.
    fn reads(&self, name: &Self, turn: usize) -> bool {
        let (here, want) = (self.parts(0), name.parts(turn));
        here.len() == want.len() && read(&want, turn != 0, |k| here[k], Word::alike)
    }

    /// All it is made of, from its word `turn` on: a text is parted at each
    /// hyphen too.
    fn parts(&self, turn: usize) -> Vec<&Word> {
        let (last, first) = self.words.split_at(turn);
        first.iter().chain(last).flat_map(Word::parts).collect()
    }

    /// From which of its words a name may be written: a Russian one has its
    /// surname first or last, and so has any with initials.
    fn turns(&self, person: bool) -> Range<usize> {
        let letter = |word: &Word| word.lower.starts_with(char::is_alphabetic);
        let either = self.russian() || self.fullness().0 == 1 && self.words.iter().all(letter);
        match person && (2..=3).contains(&self.len()) && either {
            true => 0..self.len(),
            false => 0..1.min(self.len()),
        }
    }

    /// Whether it is a name in small letters too, a lone word where `here`
    /// stands. "Rose Hill", a firm's lone word, a short and an ordinary one
    /// are names by their capital: with Марка Ли known, "марком" is one.
    fn any_case(&self, person: bool, here: &str) -> bool {
        match self.words.as_slice() {
            [word] => person && word.letters() > 2 && !ordinary(here),
            _ => !self.lower().all(common_word),
        }
    }

    fn lower(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(|word| word.lower.as_str())
    }
    pub fn len(&self) -> usize {
        self.words.len()
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether these are titles at most: beside a name they are nobody.
    pub fn nobody(&self) -> bool {
        self.words.iter().all(Word::is_title)
    }

    /// Whether `label` says these words, or one of a `person`'s name, also
    /// run together ("BOBHART") or apart ("MC_DONALD"). A label has no
    /// accents ("MULLER") and no digits.
    pub fn say(&self, label: &str, person: bool) -> bool {
        let bare = |word: &str| -> String {
            let word = latin(word);
            word.chars().filter(char::is_ascii_alphabetic).collect()
        };
        let label = label.to_lowercase();
        let label: Vec<&str> = label.split('_').collect();
        let says = |words: &str| {
            (0..label.len()).any(|from| {
                let mut run = String::new();
                label[from..].iter().any(|part| {
                    run += part;
                    run == words
                })
            })
        };
        let all: String = self.words.iter().map(|word| bare(&word.lower)).collect();
        let alone = |word: &&Word| !word.is_title();
        // Also "Khoury" of "al-Khoury".
        let mut single = (self.words.iter().filter(alone)).flat_map(|word| {
            let parts = word.parts.iter().chain([word]);
            let capital = parts.filter(|part| part.capital || word.capital);
            capital.map(|part| bare(&part.lower))
        });
        all.len() > 1 && says(&all) || person && single.any(|word| word.len() > 2 && says(&word))
    }

    /// The same words, in any case form or in capitals; a Russian name with
    /// its surname first or last.
    pub fn same(&self, other: &Self) -> bool {
        let is = |a: &Self, b: &Self| {
            let mut turns = b.turns(!a.thing && !b.thing);
            turns.any(|turn| a.reads(b, turn) && (a.len() != b.len() || !a.two_own_names(b, turn)))
        };
        self.at_line_ends(other, |a, b| is(a, b) || is(b, a))
    }

    /// Whether it is `name` with a word that goes on after a hyphen: "Ann
    /// Smith-Jones" of "Ann Smith".
    pub fn grown(&self, name: &Self) -> bool {
        let parts = |of: &Self| -> usize { of.words.iter().map(|word| word.parts.len()).sum() };
        self.len() == name.len() && parts(self) > parts(name) && !self.same(name)
    }

    /// Whether they are two people's own names, one a case of the other.
    pub(crate) fn two_own(&self, other: &Self) -> bool {
        !self.same(other) && (self.case_of(other) || other.case_of(self))
    }

    /// The first letters of its words: the same wherever [`Self::same`] or
    /// [`Self::two_own`] may say yes.
    pub fn letters(&self) -> String {
        let words = self.words.iter();
        let mut letters: Vec<char> = words.filter_map(|word| word.lower.chars().next()).collect();
        letters.sort_unstable();
        letters.into_iter().collect()
    }

    /// Whether it is `name`, written in the nominative, or a case of it.
    pub(crate) fn case_of(&self, name: &Self) -> bool {
        let n = self.len();
        let of = |turn: usize| {
            (self.words.iter().enumerate()).all(|(i, w)| {
                let name = &name.words[(i + turn) % n].lower;
                let mut all = w.bases.iter().chain(&w.cases).chain(&w.with_s);
                w.lower == *name || all.any(|base| base == name)
            })
        };
        n == name.len() && (0..n).any(of)
    }

    /// Whether both may be somebody's own name: "Александра Петрова" is a
    /// case of "Александр Петров", and a woman's name. One case ending that
    /// no woman's name has ("Ивановича", "Петрову") says that it is a case.
    fn two_own_names(&self, other: &Self, turn: usize) -> bool {
        let n = self.len();
        // So may "Daniel Roberts" beside "Daniel Robert".
        let with_s = |(i, w): (usize, &Word)| {
            let other = &other.words[(i + turn) % n];
            w.with_s.contains(&other.lower) || other.with_s.contains(&w.lower)
        };
        if self.words.iter().enumerate().any(with_s) {
            return true;
        }
        let differ = (self.words.iter().enumerate())
            .map(|(i, w)| (&w.lower, &other.words[(i + turn) % n].lower))
            .filter(|(a, b)| a != b);
        let differ: Vec<_> = differ.collect();
        let women = |his: fn(&(&String, &String)) -> (String, String)| {
            let pairs: Vec<_> = differ.iter().map(his).collect();
            let surname = |(his, her): &(String, String)| {
                MENS.iter().any(|end| his.ends_with(end)) || surnames::two_own(his, her)
            };
            // Where all words of a full name differ, one must be a surname that
            // has a woman's form: "Ивана Литвака" is his alone.
            pairs.iter().all(|(his, her)| own_of_woman(his, her))
                && (pairs.len() < n || n == 1 || pairs.iter().any(surname))
        };
        !differ.is_empty()
            && (women(|(a, b)| ((*a).clone(), (*b).clone()))
                || women(|(a, b)| ((*b).clone(), (*a).clone())))
    }

    /// Whether it is one word, and only a case that is often an ordinary word
    /// of one of `known`: "Белого", to "белый", "После", to "посол", and
    /// "Terms", to "term".
    pub(super) fn ordinary_case(&self, known: &HashSet<String>) -> bool {
        // "Has" where a Ha is known.
        let plain = |name: &str| common_word(name) || name.chars().count() < 3;
        self.is_case(known, |_| true) && !self.plain_case(known) || self.only_s(known, plain)
    }

    /// The same where a small letter makes it that word: "белого" and
    /// "grants", but "кравцу" is "Кравец".
    pub(super) fn small_case(&self, known: &HashSet<String>) -> bool {
        self.is_case(known, surnames::like_adjective) && !self.plain_case(known)
            || self.only_s(known, |_| true)
    }

    fn plain_case(&self, known: &HashSet<String>) -> bool {
        (self.words.iter()).any(|word| word.bases.iter().any(|base| known.contains(base)))
    }

    /// Whether it is one word, itself none of `known`, but such a one of them
    /// with an "s": "Müllers".
    pub(super) fn only_s(&self, known: &HashSet<String>, of: impl Fn(&str) -> bool) -> bool {
        let [word] = &self.words[..] else {
            return false;
        };
        let mut bases = word.with_s.iter();
        !known.contains(&word.lower) && bases.any(|base| known.contains(base) && of(base))
    }

    /// Whether it is one word and such a case, whatever else it may be.
    /// "Кравцов" and "Ивановы" are words for people only.
    pub(super) fn is_case(&self, known: &HashSet<String>, of: impl Fn(&str) -> bool) -> bool {
        let [word] = &self.words[..] else {
            return false;
        };
        let mut bases = word.cases.iter().chain(&word.family);
        !surnames::own_kind(&word.lower)
            && bases.any(|base| known.contains(base) && of(base) && !surnames::like_ivanov(base))
    }

    /// Its words in lower case.
    pub(super) fn lowers(&self) -> impl Iterator<Item = &str> {
        self.lower()
    }

    /// Whether another case form of it may be written.
    pub(crate) fn declines(&self) -> bool {
        self.words.iter().any(|word| !word.bases.is_empty())
    }

    /// Whether it may be a case form of another name.
    pub(crate) fn may_be_case(&self) -> bool {
        self.declines() || self.words.iter().any(|word| !word.with_s.is_empty())
    }

    fn russian(&self) -> bool {
        self.words.iter().all(|word| cyrillic(&word.lower))
    }

    /// "J. L." is no name.
    pub fn initials(&self) -> bool {
        self.words.iter().all(|word| !word.long)
    }

    /// Whether it has no two words written out: "Okafor", "D. Okafor".
    pub fn loose(&self) -> bool {
        self.fullness().0 < 2
    }

    /// Whether it says more of a name than `other`.
    pub fn fuller(&self, other: &Self) -> bool {
        self.fullness() > other.fullness()
    }

    /// How much of a name it says: its written-out words, then all of them.
    fn fullness(&self) -> (usize, usize) {
        let long = self.words.iter().filter(|word| word.long).count();
        (long, self.len())
    }

    /// Its words as they are written: where Latin and Cyrillic letters meet,
    /// [`tokens`] makes two of one.
    fn whole(&self) -> impl Iterator<Item = &[Word]> {
        self.words.chunk_by(|_, next| next.gap == Gap::Joined)
    }

    /// Whether these are a shorter form of `full`: some of its words, some
    /// only as an initial, or its initials alone; of a person also a
    /// nickname, and each form the matcher knows. "Мирнова" is no word of
    /// "Cмирнова" with a Latin "C".
    pub fn within(&self, full: &Self, person: bool) -> bool {
        self.at_line_ends(full, |words, full| words.within_as_read(full, person))
    }

    fn within_as_read(&self, full: &Self, person: bool) -> bool {
        if self.is_empty() || full.len() < 2 || !full.fuller(self) {
            return false;
        }
        let full_name = match full.fullness().0 {
            // "Penrow" of J. L. Penrow.
            1 => person && !self.initials(),
            long => long > 1,
        };
        full_name && self.some_of(full, person)
    }

    /// Whether it is a shorter form of a person's `full` name by its own
    /// words, not by a nickname.
    pub fn shortens(&self, full: &Self) -> bool {
        let said = |word: &Word| !word.long || full.words.iter().any(|w| word.alike(w));
        self.words.iter().all(said) && self.within(full, true)
    }

    fn some_of(&self, full: &Self, person: bool) -> bool {
        let mut left: Vec<&[Word]> = full.whole().collect();
        let first = |word: &&[Word]| word[0].lower.chars().next();
        // "EH" for Edda Hollin.
        if let [one] = &self.words[..]
            && (2..=3).contains(&self.read.chars().count())
            && self.read.chars().all(char::is_uppercase)
            && one.lower.chars().map(Some).eq(left.iter().map(first))
        {
            return true;
        }
        if self.whole().all(|word| word.len() == 1 && !word[0].long) {
            return (2..=left.len()).contains(&self.len())
                && (self.words.iter().zip(&left)).all(|(a, b)| a.initial_of(&b[0]));
        }
        let woman = full.woman();
        // "Daniel Roberts" is no shorter "Daniel James Robert".
        let lone = self.whole().nth(1).is_none();
        let is = |word: &Word, w: &Word| match person {
            true => {
                word.alike(w)
                    && (lone || !word.with_s.contains(&w.lower))
                    && !word.relative_of(w)
                    && word.fits_gender(w, woman)
                    || word.nick_of(w)
            }
            false => word.alike(w),
        };
        let (long, letters): (Vec<&[Word]>, Vec<&[Word]>) =
            (self.whole()).partition(|word| word.len() > 1 || word[0].long);
        let written = long.into_iter().all(|word| {
            let hit = left
                .iter()
                .position(|w| word.len() == w.len() && word.iter().zip(*w).all(|(a, b)| is(a, b)));
            hit.map(|at| left.remove(at)).is_some()
        });
        // "J. M. Hart" is John Mark, not Mark John.
        let mut rest = left.iter();
        written && (letters.iter()).all(|letter| rest.any(|w| letter[0].initial_of(&w[0])))
    }

    /// Whether a full name's patronymic says that it is a woman's.
    fn woman(&self) -> Option<bool> {
        let said = self.words.iter().filter(|_| self.len() > 2);
        said.filter_map(|word| woman_by_patronymic(&word.lower))
            .max()
    }

    /// Whether it stands letter for letter in `full`, which is written in its
    /// basic form.
    pub fn stands_in(&self, full: &Self) -> bool {
        // "Артем Орлов" is no case of "Арть", as "Орлов" says.
        let basic = full.words.iter().any(Word::is_basic) || !full.words.iter().any(Word::is_case);
        basic && (self.words.iter()).all(|word| full.words.iter().any(|w| w.lower == word.lower))
    }

    /// The surname of a full name, also one with initials alone.
    fn surnames(&self) -> impl Iterator<Item = &Word> {
        let initials = self.fullness().0 == 1;
        (self.words.iter()).filter(move |w| w.surname || initials && w.long)
    }

    /// Whether it is the surname of `full`, in any form.
    pub fn surname_in(&self, full: &Self) -> bool {
        let is = |word: &Word| full.surnames().any(|w| w.alike(word));
        self.words.iter().all(is)
    }

    /// Whether it can be the basic form of a surname that `full` has in
    /// another case: "Титов" of "Олега Титова", "Hart" of "Daniel Harts".
    /// It is none of "Анна Титова"; but nothing here says whether "Вера" is a
    /// woman's own name, as "Олега" is not, nor whose "О. С. Титова" is.
    pub fn surname_behind(&self, full: &Self) -> bool {
        let may_be_case =
            |w: &Word| !w.surname && w.bases.len() > 1 && nicknames(&w.lower).is_empty();
        let his = full.woman() != Some(true)
            && (full.fullness().0 == 1 || full.words.iter().any(may_be_case));
        let is = |word: &Word, w: &Word| {
            w.with_s.contains(&word.lower) || his && surname_of_both(&word.lower, &w.lower)
        };
        let of = |word: &Word| full.surnames().any(|w| is(word, w));
        full.len() > 1 && self.words.iter().all(of)
    }

    /// Whether it is a word of `full` in its basic form, or a case of one
    /// that `full` has in its basic form.
    pub fn basic_in(&self, full: &Self) -> bool {
        let woman = full.woman();
        self.words.iter().all(|word| {
            (full.words.iter()).any(|w| {
                // "Smith" has no cases, also in "Анне Smith".
                w.bases.is_empty() && w.lower == word.lower
                    || word.bases.contains(&w.lower)
                    || word.cases.contains(&w.lower)
                    || word.with_s.contains(&w.lower)
                    || w.cases.contains(&word.lower)
                    || w.basic(woman).any(|base| *base == word.lower)
            })
        })
    }

    /// The words of a person's name that give them away alone. A name learned
    /// in small letters gives them as with capitals, but no "van".
    pub fn alone(&self) -> Vec<Self> {
        let mut found = self.lone_words();
        for word in self.other_readings().flat_map(|name| name.lone_words()) {
            if !found.contains(&word) {
                found.push(word);
            }
        }
        found
    }

    fn lone_words(&self) -> Vec<Self> {
        let small = !self.words.iter().any(|word| word.capital);
        let name = |i: usize| {
            let word = &self.words[i];
            let cased = word.lower.starts_with(|c: char| c < '\u{590}');
            // A title before it aside, "Van" opens "Mr Van Morrison".
            let first = word.capital && self.words[..i].iter().all(Word::is_title);
            !stands_for_nobody(&word.lower, first)
                && (word.capital || small && cased && !word.is_title())
        };
        let whole = |i: usize| {
            self.words[i].gap != Gap::Joined
                && self
                    .words
                    .get(i + 1)
                    .is_none_or(|next| next.gap != Gap::Joined)
        };
        (0..self.len())
            .filter(|_| self.len() > 1)
            .filter(|&i| i == 0 || whole(i))
            .filter(|&i| name(i) && self.words[i].letters() > 2)
            .map(|i| Self {
                read: self.words[i].lower.clone(),
                written: String::new(),
                thing: self.thing,
                hyphened: Vec::new(),
                words: vec![Word {
                    gap: Gap::Apart,
                    capital: true,
                    ..self.words[i].clone()
                }],
            })
            .collect()
    }

    /// How a name with a word of Latin and Cyrillic letters may be read too:
    /// "TАМАРА" as "Тамара", and "Annеtte" with a Cyrillic "е" has "Ann". So may
    /// one with letters in a row: "О Р Л О В" alone is one word, and beside
    /// another word it is five. And one with its hyphen at a line end.
    fn other_readings(&self) -> impl Iterator<Item = Self> {
        let letters = self.written.split_whitespace();
        let row = letters.filter(|word| word.chars().count() == 1).count() > 1;
        let beside = row.then(|| {
            let mut name = Self::reading(&format!("{} x", self.written), Mixed::Sure);
            name.read.truncate(name.read.strip_suffix(" x")?.len());
            name.words.pop();
            name.thing = self.thing;
            Some(name)
        });
        let other = [Mixed::Whole, Mixed::Written];
        (other.into_iter().filter(|_| mixed(&self.read)))
            .map(|mixed| Self {
                thing: self.thing,
                ..Self::reading(&self.read, mixed)
            })
            .chain(beside.flatten())
            .chain(self.hyphened.iter().cloned())
            .filter(|name| !name.lower().eq(self.lower()))
    }
}

/// A word of a [`Text`].
struct Placed {
    word: Word,
    at: Range<usize>,
    part: Part,
    /// Where it is in that part's text.
    read: Range<usize>,
    /// Only something a reader doesn't see parts it from the word before:
    /// "Lee" of "Lee\u{ad}way" is no name.
    soft: bool,
}

/// What makes one word of two, or a word of a name and an ending.
pub(super) const HYPHENS: [char; 5] = ['-', '\'', '’', '\u{2010}', '\u{2011}'];
/// What stands between a line end and the next word, in a quoted mail too.
const LINE_START: [char; 5] = ['\n', '\r', ' ', '\t', '>'];

type Index = HashMap<String, Vec<usize>>;

/// Words, or names, by where they stand.
#[derive(Default)]
pub(super) struct ByPlace {
    /// Which one, where it is, and how far any up to it reach.
    sorted: Vec<(usize, Range<usize>, usize)>,
}

impl ByPlace {
    pub fn of<'r>(all: impl Iterator<Item = &'r Range<usize>>) -> Self {
        let mut sorted: Vec<_> = (all.enumerate())
            .map(|(i, at)| (i, at.clone(), at.end))
            .collect();
        sorted.sort_by_key(|(_, at, _)| at.start);
        let mut reach = 0;
        for (.., end) in &mut sorted {
            reach = reach.max(*end);
            *end = reach;
        }
        Self { sorted }
    }

    /// Those that `range` overlaps, in their own order.
    pub fn touched(&self, range: &Range<usize>) -> Vec<usize> {
        let end = (self.sorted).partition_point(|(_, at, _)| at.start < range.end);
        let near = self.sorted[..end].iter().rev();
        let near = near.take_while(|(.., reach)| range.start < *reach);
        let mut touched: Vec<usize> = near
            .filter(|(_, at, _)| range.start < at.end)
            .map(|(i, ..)| *i)
            .collect();
        touched.sort_unstable();
        touched
    }
}

fn index(words: &[Placed]) -> Index {
    let mut index = Index::new();
    for (i, placed) in words.iter().enumerate() {
        for key in placed.word.keys() {
            index.entry(key.clone()).or_default().push(i);
        }
    }
    index
}

/// A document's real words, read once for all questions about them.
pub(super) struct Text<'s> {
    source: &'s str,
    reading: Reading<'s>,
    words: Vec<Placed>,
    index: Index,
    /// The parts in which something unseen stands inside a word, parted there
    /// too: "Row LLP\u{200e}and". Empty where there is none.
    split: Vec<Placed>,
    split_index: Index,
    /// The parts with a hyphenated word, parted at the hyphens too, and those
    /// with a word of Latin and Cyrillic letters, as it may be read too.
    hyphens: Vec<Placed>,
    hyphens_index: Index,
    /// The parts where a hyphen at a line end was left out, with it, parted at
    /// the hyphens. Only a name with a hyphen is looked for in them: "Berg" is
    /// not in "Heidel-\nberg".
    rejoined: Vec<Placed>,
    rejoined_index: Index,
    by_place: ByPlace,
    /// Where a word ends before what nobody sees in it, by where it starts.
    pieces: HashMap<usize, usize>,
    /// Its replaced places, and those whose words the user corrected.
    pub named: Vec<Range<usize>>,
    pub corrected: Vec<Range<usize>>,
    /// Its finds that are more than initials.
    pub found: Vec<Range<usize>>,
    /// Words of it, in lower case, that are no half of a name.
    pub roles: &'s [String],
}

impl<'s> Text<'s> {
    /// `cuts`: where its replaced places start and end, which parts words.
    pub fn of(source: &'s str, cuts: &[usize]) -> Self {
        let reading = Reading::of(source);
        let has = |which: Part| reading.parts().any(|(part, _)| part == which);
        let (formatted, asides) = (has(Part::Flow), has(Part::Asides));
        let (mut words, mut split, mut hyphens) = (Vec::new(), Vec::new(), Vec::new());
        let mut rejoined = Vec::new();
        let mut pieces = HashMap::new();
        for (part, text) in reading.parts() {
            // The flow reads all but the links' targets, tags and comments.
            let beside_only = part == Part::Plain && formatted;
            if beside_only && asides {
                continue;
            }
            // `back`: where a place of `text` is in the part's own.
            type Back<'b> = &'b dyn Fn(usize) -> usize;
            let place = |text: &str, back: Back, cuts: &[usize], soft: &[usize], mixed: Mixed| {
                let mut placed: Vec<Placed> = Vec::new();
                let mut follows = false;
                for (own, gap) in tokens(text, cuts, mixed) {
                    let read = back(own.start)..back(own.end);
                    let at = reading.source_range(part, read.clone());
                    if beside_only && !reading.is_aside(&at) {
                        follows = false;
                        continue;
                    }
                    let gap = if follows { gap } else { Gap::Apart };
                    placed.push(Placed {
                        word: Word::new(&text[own], gap, mixed),
                        at,
                        part,
                        soft: soft.contains(&read.start),
                        read,
                    });
                    follows = true;
                }
                placed
            };
            let cuts: Vec<usize> = (cuts.iter())
                .map(|&at| reading.read_range(part, at..at).start)
                .filter(|_| part != Part::Labels)
                .collect();
            let as_is: Back = &|at| at;
            let placed = place(text, as_is, &cuts, &[], Mixed::Sure);
            // The word that starts before `at`, and whether `at` is in it or
            // where it meets the next.
            let before = |placed: &[Placed], at: usize| {
                let next = placed.partition_point(|w| w.read.start < at);
                let meets = (placed.get(next))
                    .is_some_and(|w| w.read.start == at && w.word.gap == Gap::Joined);
                (next.checked_sub(1)).filter(|&k| at < placed[k].read.end || meets)
            };
            let unseen: Vec<usize> = (reading.unseen(part).into_iter())
                .filter(|&at| before(&placed, at).is_some())
                .collect();
            let mut parted = |cuts: &[usize], placed: &[Placed], mixed: Mixed| {
                let mut cuts = cuts.to_vec();
                // "Harrow & Finch-owned", "Lee'll".
                let whole = cuts.len();
                for word in placed {
                    let marks = text[word.read.clone()].match_indices(HYPHENS);
                    cuts.extend(marks.map(|(at, mark)| word.read.start + at + mark.len()));
                }
                if cuts.len() > whole {
                    // Words that meet stay apart: "AB-12Римский-Корсаков".
                    let meet = placed.iter().filter(|w| w.word.gap == Gap::Joined);
                    cuts.extend(meet.map(|w| w.read.start));
                    hyphens.extend(place(text, as_is, &cuts, &[], mixed));
                }
                if unseen.is_empty() {
                    return;
                }
                cuts.extend(&unseen);
                let parted = place(text, as_is, &cuts, &unseen, mixed);
                for &mark in &unseen {
                    let Some(k) = before(placed, mark) else {
                        continue;
                    };
                    let ended = parted.partition_point(|piece| piece.read.end <= mark);
                    let piece = ended.checked_sub(1).map(|i| &parted[i]);
                    if let Some(piece) = piece.filter(|p| placed[k].read.start <= p.read.start) {
                        pieces.entry(placed[k].at.start).or_insert(piece.at.end);
                    }
                }
                split.extend(parted);
            };
            parted(&cuts, &placed, Mixed::Sure);
            // "TАМАРА" may be "Тамара", and "xАнна" is "Анна" with something
            // typed before her.
            let mut other = Vec::new();
            let meet = placed.iter().any(|w| w.word.gap == Gap::Joined);
            if meet || placed.iter().any(|w| mixed(&text[w.read.clone()])) {
                for mixed in [Mixed::Whole, Mixed::Written] {
                    let read = place(text, as_is, &cuts, &[], mixed);
                    let ranges = |words: &[Placed]| -> Vec<_> {
                        words.iter().map(|w| w.read.clone()).collect()
                    };
                    if ranges(&read) != ranges(&placed) {
                        parted(&cuts, &read, mixed);
                        other.extend(read);
                    }
                }
            }
            hyphens.extend(other);
            // "Rostov-\non-Don" reads "Rostovon-Don", as "Brin-\nsett" reads
            // "Brinsett": a known name with a hyphen may stand there.
            let dropped = reading.without_hyphen(source, part);
            if !dropped.is_empty() {
                let mut whole = String::new();
                let mut from = 0;
                for &at in &dropped {
                    whole.push_str(&text[from..at]);
                    whole.push('-');
                    from = at;
                }
                whole.push_str(&text[from..]);
                let put: Vec<usize> = (dropped.iter().enumerate()).map(|(i, at)| at + i).collect();
                let back = |at: usize| at - put.partition_point(|&hyphen| hyphen < at);
                let there = |at: usize| at + dropped.partition_point(|&hyphen| hyphen < at);
                let mut cuts: Vec<usize> = cuts.iter().map(|&at| there(at)).collect();
                for word in place(&whole, &back, &cuts, &[], Mixed::Sure) {
                    let read = there(word.read.start)..there(word.read.end);
                    let marks = whole[read.clone()].match_indices(HYPHENS);
                    cuts.extend(marks.map(|(at, mark)| read.start + at + mark.len()));
                    // As above, words that meet stay apart.
                    cuts.extend((word.word.gap == Gap::Joined).then_some(read.start));
                }
                rejoined.extend(place(&whole, &back, &cuts, &[], Mixed::Sure));
                // What nobody sees may end one.
                let unseen: Vec<usize> = (unseen.iter().copied())
                    .filter(|at| !dropped.contains(at))
                    .collect();
                if !unseen.is_empty() {
                    cuts.extend(unseen.iter().map(|&at| there(at)));
                    rejoined.extend(place(&whole, &back, &cuts, &unseen, Mixed::Sure));
                }
            }
            words.extend(placed);
        }
        Self {
            source,
            reading,
            by_place: ByPlace::of(words.iter().map(|word| &word.at)),
            pieces,
            index: index(&words),
            words,
            split_index: index(&split),
            split,
            hyphens_index: index(&hyphens),
            hyphens,
            rejoined_index: index(&rejoined),
            rejoined,
            named: Vec::new(),
            found: Vec::new(),
            corrected: Vec::new(),
            roles: &[],
        }
    }

    /// Where `name` stands, in any case form, in capitals too.
    pub fn occurrences(&self, name: &Words, person: bool) -> Vec<Range<usize>> {
        // "MS" is no "Ms Lee": only the exact check finds it.
        if name.nobody() {
            return Vec::new();
        }
        // Beside what nobody sees a lone word is a name where the exact check
        // of a text says so.
        let stands = |word: &Placed| {
            [word.part, Part::Plain].into_iter().any(|part| {
                let read = match part == word.part {
                    true => word.read.clone(),
                    false => self.reading.read_range(part, word.at.clone()),
                };
                self.reading.stands(self.source, part, &read, true)
            })
        };
        let of = |words: &_, index: &_, name: &_| occurrences(words, index, name, person, stands);
        let mut found = of(&self.words, &self.index, name);
        let parted = |name: &Words| {
            let mut found = of(&self.split, &self.split_index, name);
            found.extend(of(&self.hyphens, &self.hyphens_index, name));
            if name.words.iter().any(|word| !word.parts.is_empty()) {
                found.extend(of(&self.rejoined, &self.rejoined_index, name));
            }
            found
        };
        let mut more = parted(name);
        for name in name.other_readings() {
            more.extend(of(&self.words, &self.index, &name));
            more.extend(parted(&name));
        }
        for range in more {
            let range = self.widened(range);
            if !found.contains(&range) {
                found.push(range);
            }
        }
        found.retain(|range| !self.reading.is_html(self.source, range));
        found
    }

    /// Whether the word at `k` is no part of a name beside it, however it is
    /// written: a form of address, "Sie", or the month of "30 January".
    fn is_aside(&self, k: usize) -> bool {
        let Placed { at, word, .. } = &self.words[k];
        let day = |day: &Placed| {
            let number = day.word.lower.trim_end_matches(char::is_alphabetic).parse();
            // Not the number of "PERSON_1".
            let before = self.source[..day.at.start].chars().next_back();
            number.is_ok_and(|number: u8| (1..=31).contains(&number))
                && before.is_none_or(|c| c.is_whitespace() || "(\"«“„".contains(c))
        };
        let of_date = || {
            let before = &self.words[k.checked_sub(1)?];
            let between = self.source.get(before.at.end..at.start)?;
            // "12. May Smith" at the start of a line is an item of a list.
            let line = self.source[..before.at.start].rsplit('\n').next()?;
            let item = between.contains('.') && line.trim().is_empty();
            let one_line = between.ends_with(char::is_whitespace) && !between.contains('\n');
            (day(before) && one_line && !item).then(|| between.trim_end())
        };
        ADDRESS.contains(&word.lower.as_str())
            || MONTHS.contains(&word.lower.as_str()) && matches!(of_date(), Some("" | "."))
    }

    /// Whether the word at `k` is a title, "Herr" only before a name, or
    /// stands like one.
    fn is_title(&self, k: usize) -> bool {
        let word = &self.words[k].word;
        word.is_title()
            || self.is_aside(k)
            || word.is_title_before()
                && (self.words.get(k + 1))
                    .is_some_and(|next| next.word.capital && next.word.gap == Gap::Blank)
    }

    /// Whether the title of the name at `range`, in it or before it, is a
    /// woman's, if it says so.
    pub fn woman(&self, range: &Range<usize>) -> Option<bool> {
        let touched = self.by_place.touched(range).into_iter();
        let name = touched.max_by_key(|k| (!self.is_title(*k), Reverse(*k)))?;
        let mut titles = (0..name).rev().map_while(|k| {
            let (title, next) = (&self.words[k], &self.words[k + 1]);
            let beside = match &next.word.gap {
                Gap::Blank => true,
                Gap::Mark(mark) => mark == ".",
                _ => false,
            };
            (beside && title.part == next.part && title.word.is_title_before())
                .then(|| woman_by_title(&title.word.lower))
        });
        titles.find_map(|woman| woman)
    }

    /// Where the name that starts with `word` ends in it: before what nobody
    /// sees.
    fn end_of(&self, word: &Range<usize>) -> usize {
        self.pieces.get(&word.start).copied().unwrap_or(word.end)
    }

    /// Whether only an ending parts `name` from `longer`: "Finch-owned".
    pub fn ending(&self, name: &Range<usize>, longer: &Range<usize>) -> bool {
        name.start == longer.start
            && (self.source.get(name.end..longer.end)).is_some_and(|rest| rest.starts_with(HYPHENS))
            && hyphened(self.source, longer, name.clone()) == *name
    }

    /// `range` with what a hyphen makes one name of it.
    pub fn widened(&self, range: Range<usize>) -> Range<usize> {
        let words: Vec<_> = self.touched(&range).map(|w| w.at.clone()).collect();
        (words.iter()).fold(range, |range, word| hyphened(self.source, word, range))
    }

    /// `range` with the rest of a word that only Markdown's marks cut there:
    /// "Rich**ards" for "Rich", and no "**Tenant**Maya" for "Maya".
    pub fn over_marks(&self, range: Range<usize>) -> Range<usize> {
        let touched = self.by_place.touched(&range);
        let letters = |i: &usize| -> Vec<(char, Range<usize>)> {
            let Placed { part, read, .. } = &self.words[*i];
            let text = self.reading.parts().find(|(of, _)| of == part);
            let text = text.map_or("", |(_, text)| &text[read.clone()]);
            let chars = text.char_indices().map(|(at, c)| {
                let at = read.start + at;
                let at = self.reading.source_range(*part, at..at + c.len_utf8());
                (c, at)
            });
            chars.collect()
        };
        let word = |c: char| c.is_alphanumeric() || is_combining_mark(c);
        // What nobody sees parts two words: "Hart\u{200e}and", "Hart&lrm;and".
        let marks = |gap: Range<usize>| {
            let gap = self.source.get(gap).unwrap_or_default();
            gap.is_ascii() && !gap.contains('&')
        };
        let Range { mut start, mut end } = range;
        let first = touched.first().map(letters).unwrap_or_default();
        let (before, from) = first.split_at(first.partition_point(|(_, at)| at.start < start));
        if from.first().is_some_and(|(c, _)| c.is_lowercase()) {
            for (c, at) in before.iter().rev() {
                if !word(*c) || !marks(at.end..start) {
                    break;
                }
                start = at.start;
            }
        }
        let last = touched.last().map(letters).unwrap_or_default();
        let after = &last[last.partition_point(|(_, at)| at.start < end)..];
        if after.first().is_some_and(|(c, _)| c.is_lowercase()) {
            for (c, at) in after {
                if !word(*c) || !marks(end..at.start) {
                    break;
                }
                end = at.end;
            }
        }
        start..end
    }

    /// `range`, a person's name, without the initials after its surname that
    /// are the next name's: "Penrow, J. Smith" is two people. Two with no
    /// comma are the surname's: "Иванов И. И. Иванов показал".
    pub fn without_next(&self, range: Range<usize>) -> Range<usize> {
        let touched = self.by_place.touched(&range);
        let long = touched.into_iter().rev().find(|i| self.words[*i].word.long);
        match long.filter(|i| self.words[*i].at.end < range.end && self.next_has_initials(*i)) {
            Some(surname) => range.start..self.words[surname].at.end,
            None => range,
        }
    }

    /// Whether the initials right after the word `at` are of the name that
    /// follows them.
    fn next_has_initials(&self, at: usize) -> bool {
        let near = |k: usize| {
            let word = self.words.get(k)?;
            (word.part == self.words[at].part && word.word.capital).then_some(&word.word)
        };
        let mark = |word: &Word, of: &str| matches!(&word.gap, Gap::Mark(mark) if mark == of);
        let parted = |word: &Word| word.gap == Gap::Blank || mark(word, ".");
        let comma = near(at + 1).is_some_and(|word| mark(word, ","));
        let initials = (at + 1..)
            .map_while(near)
            .take_while(|word| !word.long)
            .enumerate()
            .take_while(|(k, word)| parted(word) || *k == 0 && comma)
            .count();
        let next = near(at + 1 + initials).filter(|word| word.long && parted(word));
        next.is_some() && (initials == 1 || comma && initials > 0)
    }

    /// The words that `range` touches, in the order of the text.
    fn touched(&self, range: &Range<usize>) -> impl Iterator<Item = &Placed> {
        let touched = self.by_place.touched(range);
        touched.into_iter().map(|i| &self.words[i])
    }

    /// Whether what stands at `range` may be nothing known: an ordinary word
    /// whose capital only starts the sentence ("Grant of a room"), or a
    /// number that is an amount ("7316 рублей").
    pub fn ordinary(&self, range: &Range<usize>) -> bool {
        let mut words = self.touched(range).map(|w| &w.word.lower);
        let lone = words.next().filter(|_| words.next().is_none());
        let digits = |word: &String| word.chars().all(char::is_numeric);
        lone.is_some_and(|word| match digits(word) {
            true => amount(self.source, range),
            false => common_word(word) && self.opens_sentence(range),
        })
    }

    pub fn opens_sentence(&self, range: &Range<usize>) -> bool {
        sentence_start_near(self.source, range.start)
    }

    /// Whether it is no word of a name: a title, or the name of a tag.
    fn no_word_of(&self, word: &Placed) -> bool {
        TITLES.contains(&word.word.lower.as_str()) || self.is_syntax(&word.at)
    }

    /// Whether the name at `range` has each word of `mark`, but for titles, the
    /// names of tags and what stands beside the words.
    pub fn is_all_of(&self, range: &Range<usize>, mark: &Range<usize>) -> bool {
        let all = self.touched(mark).filter(|w| !self.no_word_of(w));
        let mut all: Vec<_> = all.collect();
        self.only_words(&mut all, |w| &w.at);
        (all.iter()).all(|w| range.start <= w.at.start && w.at.end <= range.end)
    }

    /// Whether each word in `range` is under one of `over`, titles, the names
    /// of tags and what stands beside the words aside.
    pub fn covered(&self, range: &Range<usize>, over: &Decisions) -> bool {
        let words = self.words_in(range);
        let over: Vec<_> = (over.at(range))
            .filter(|mark| mark.replaced || self.is_all_of(range, &mark.range))
            .collect();
        if words.is_empty() {
            return self.is_under(range, &over);
        }
        words.iter().all(|w| self.is_under(&w.at, &over))
    }

    /// The words that make a name of `range`.
    fn words_in(&self, range: &Range<usize>) -> Vec<&Placed> {
        let mut words: Vec<_> = self
            .touched(range)
            .filter(|w| !self.no_word_of(w))
            .collect();
        // "Rob Hart" of `Os<span title="Rob Hart">trand` is no part of the word.
        match self.reading.is_aside(range) {
            true => words.retain(|w| self.reading.is_aside(&w.at)),
            false => self.only_words(&mut words, |w| &w.at),
        }
        words
    }

    /// `range` from the first word of the name in it to the last, without a
    /// `person`'s title before it and a link's address.
    pub fn name_in(&self, range: &Range<usize>, person: bool) -> Range<usize> {
        let mut words: Vec<_> = (self.touched(range))
            .filter(|w| !self.is_syntax(&w.at))
            .collect();
        self.only_words(&mut words, |w| &w.at);
        words.sort_by_key(|w| w.at.start);
        let first = words.iter().find(|w| !person || !self.no_word_of(w));
        let end = words.iter().map(|w| w.at.end).max();
        (first.zip(end)).map_or(range.clone(), |(first, end)| {
            first.at.start.max(range.start)..end.min(range.end)
        })
    }

    /// Whether the words `at` show the name at `range` in them to a reader.
    pub fn reads(&self, at: &Range<usize>, range: &Range<usize>) -> bool {
        self.reading.excuses(at, range)
    }

    /// Whether each word in `range` is under one of `places`, or is in `left`,
    /// where the user could read it, and under one of its `rests`.
    pub fn still_in(
        &self,
        range: &Range<usize>,
        left: &Range<usize>,
        places: &[&Range<usize>],
        rests: &[&Range<usize>],
    ) -> bool {
        let under = |word: &Range<usize>, all: &[&Range<usize>]| {
            (all.iter()).any(|at| at.start <= word.start && word.end <= at.end)
        };
        let words = self.words_in(range);
        let still = |w: &&Placed| {
            under(&w.at, places) || under(&w.at, rests) && self.reading.excuses(left, &w.at)
        };
        !words.is_empty() && words.iter().all(still)
    }

    /// `words` without a link's address or what a tag says, which are no part
    /// of the name over them.
    fn only_words<T>(&self, words: &mut Vec<T>, at: impl Fn(&T) -> &Range<usize>) {
        if words.iter().any(|word| !self.reading.is_aside(at(word))) {
            words.retain(|word| !self.reading.is_aside(at(word)));
        }
    }

    /// Whether `word` is under one of `over`. One left as is hides nothing
    /// that the user could not read there: a link's target, a comment.
    fn is_under(&self, word: &Range<usize>, over: &[&Over]) -> bool {
        over.iter().any(|mark| {
            mark.range.start <= word.start
                && word.end <= mark.range.end
                && (mark.replaced || self.reading.excuses(&mark.range, word))
        })
    }

    /// The runs of whole words in `range` that none of `over` touches. The
    /// name of a tag begins or ends none.
    pub fn runs(&self, range: &Range<usize>, over: &[Range<usize>]) -> Vec<Range<usize>> {
        self.runs_of(range, over, |word| !self.is_syntax(&word.at))
    }

    /// The same, but the names of tags count where there is nothing else: what
    /// the user says of the "kim" in "<kim>" is said of it.
    pub fn said_runs(&self, range: &Range<usize>, over: &[Range<usize>]) -> Vec<Range<usize>> {
        let runs = self.runs(range, over);
        match runs.is_empty() {
            true => self.runs_of(range, over, |_| true),
            false => runs,
        }
    }

    fn runs_of(
        &self,
        range: &Range<usize>,
        over: &[Range<usize>],
        counts: impl Fn(&Placed) -> bool,
    ) -> Vec<Range<usize>> {
        let mut words: Vec<Range<usize>> = self
            .touched(range)
            .filter(|w| counts(w))
            .map(|w| range.start.max(w.at.start)..range.end.min(w.at.end))
            .collect();
        words.sort_by_key(|at| at.start);
        let mut runs: Vec<Range<usize>> = Vec::new();
        let mut open = false;
        for word in words {
            if over.iter().any(|o| overlap(o, &word)) {
                open = false;
                continue;
            }
            let between = |run: &Range<usize>| {
                (over.iter()).any(|o| run.end <= o.start && o.end <= word.start)
            };
            match runs.last_mut().filter(|run| open && !between(run)) {
                Some(run) => run.end = run.end.max(word.end),
                None => runs.push(word),
            }
            open = true;
        }
        runs
    }

    /// What of `range` beside `over` may be a name of its own: not the words
    /// in lower case, the roles and the titles at the ends of each run.
    pub fn cut_off(&self, range: &Range<usize>, over: &[Range<usize>]) -> Vec<Range<usize>> {
        let runs = self.runs(range, over).into_iter();
        let names = runs.filter_map(|run| {
            let names = (self.touched(&run))
                .filter(|w| !self.is_syntax(&w.at) && !self.is_plain(&w.at, &run));
            let name = names.map(|w| run.start.max(w.at.start)..run.end.min(w.at.end));
            name.reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
        });
        names.collect()
    }

    /// The parts of `found` that are each something to ask about, where no
    /// alias can take the place of all of it: from each word on as many as one
    /// alias can stand for, and none of `places`, where an alias is already.
    /// `one`: whether the words at a range may be one of them. A word that
    /// Markdown cuts in two is one, though no alias fits.
    pub(crate) fn parts(
        &self,
        found: &Range<usize>,
        places: &[Range<usize>],
        one: impl Fn(&Range<usize>) -> bool,
    ) -> Vec<Range<usize>> {
        let taken = |at: &Range<usize>| places.iter().any(|place| overlap(place, at));
        let mut words: Vec<Range<usize>> = (self.touched(found).map(|w| w.at.clone()))
            .filter(|word| !self.is_syntax(word) && !taken(word))
            .collect();
        self.only_words(&mut words, |at| at);
        words.sort_by_key(|at| (at.start, std::cmp::Reverse(at.end)));
        words.dedup_by(|next, last| next.start < last.end);
        let (mut parts, mut rest) = (Vec::new(), &words[..]);
        while let Some(first) = rest.first() {
            let fits = |to: &usize| {
                let range = first.start..rest[to - 1].end;
                one(&range) && self.takes_alias(&range).is_ok() && !taken(&range)
            };
            let to = (1..=rest.len()).rev().find(fits).unwrap_or(1);
            parts.push(first.start..rest[to - 1].end);
            rest = &rest[to..];
        }
        // With the marks that stand at its words: "«Кедр»".
        let bare = |at: Range<usize>| !self.source[at].contains(char::is_whitespace);
        match &parts[..] {
            [one]
                if bare(found.start.min(one.start)..one.start)
                    && bare(one.end..found.end.max(one.end))
                    && self.takes_alias(found).is_ok()
                    && !taken(found) =>
            {
                vec![found.clone()]
            }
            _ => parts,
        }
    }

    /// The name at `range` on each side of a link with one of `places` in its
    /// address: "Ann" and "Lee" of "Ann [Lee](https://x.invalid/PERSON_1)".
    /// Not a lone "A.", a "Ms" or a "Ltd" there; if there is nothing else, or
    /// it is no name, all of it.
    pub(crate) fn sides(
        &self,
        range: &Range<usize>,
        places: &[Range<usize>],
        category: Category,
    ) -> Vec<Range<usize>> {
        let free = |at: &Range<usize>| !places.iter().any(|place| overlap(place, at));
        let whole = |at: &Range<usize>| self.takes_alias(at).ok().filter(free);
        let parts = self.parts(range, places, |at| whole(at).is_some());
        let name = |part: &&Range<usize>| {
            let words = &self.source[(*part).clone()];
            words.contains(char::is_alphabetic)
                && words.chars().filter(|c| c.is_alphanumeric()).count() > 1
                && match category {
                    Category::Person => !Words::of(words).nobody(),
                    _ => !super::firm::only_form(words),
                }
        };
        let names: Vec<_> = parts.iter().filter(name).cloned().collect();
        let of_words = matches!(category, Category::Person | Category::Organization);
        if !of_words || names.is_empty() && free(range) {
            return vec![range.clone()];
        }
        let names = names.into_iter();
        names.map(|part| whole(&part).unwrap_or(part)).collect()
    }

    pub(crate) fn is_syntax(&self, range: &Range<usize>) -> bool {
        self.reading.is_syntax(self.source, range)
    }

    /// Whether what stands around `word` between two blanks of `run` is
    /// [`no_name`].
    fn is_plain(&self, word: &Range<usize>, run: &Range<usize>) -> bool {
        let (word, blank) = (
            run.start.max(word.start)..run.end.min(word.end),
            char::is_whitespace,
        );
        let before = self.source[run.start..word.start].split(blank).next_back();
        let after = self.source[word.end..run.end].split(blank).next();
        let len = |text: Option<&str>| text.map_or(0, str::len);
        let around = word.start - len(before)..word.end + len(after);
        !self.source[..around.start].ends_with('@') && no_name(&self.source[around], self.roles)
    }

    /// Whether the lone word at `range` has an "s" after "the", which
    /// makes a family of it: "The Grants".
    pub(crate) fn family(&self, range: &Range<usize>) -> bool {
        let own = self.by_place.touched(range);
        let [k] = own[..] else { return false };
        let the = k.checked_sub(1).map(|k| &self.words[k]);
        self.words[k].word.gap == Gap::Blank
            && !self.words[k].word.with_s.is_empty()
            && the.is_some_and(|the| the.word.lower == "the" && the.part == self.words[k].part)
    }

    /// The name that the lone word at `range` may be half of: it and the
    /// capitalized word it leans on, before or after it ("Daniel" of Hart in
    /// "Daniel Hart"). A word that only opens the sentence is none, but where
    /// it is replaced itself, or the user cut it off this very place.
    pub(crate) fn half_of(&self, range: &Range<usize>) -> Option<Range<usize>> {
        self.half_near(range, false)
    }

    /// The same, where no name goes on over a line end: "Ms Lee" above
    /// "Managing Director".
    pub(crate) fn half_on_line(&self, range: &Range<usize>) -> Option<Range<usize>> {
        self.half_near(range, true)
    }

    fn half_near(&self, range: &Range<usize>, on_line: bool) -> Option<Range<usize>> {
        let words = |at: &Range<usize>| Words::of(&self.source[at.clone()]).len();
        (self.beside(range, on_line)).filter(|whole| words(whole) > words(range))
    }

    /// `range`, found as a person's name, without what stands before it like a
    /// title: "Sie Hans-Jörg", "30 January Imogen". None if it is no more than
    /// that.
    pub(crate) fn no_name_aside(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let own = self.by_place.touched(range);
        let first = own.iter().position(|&k| !self.is_aside(k));
        match (own.is_empty(), first) {
            (true, _) | (_, Some(0)) => Some(range.clone()),
            (_, first) => Some(self.words[own[first?]].at.start..range.end),
        }
    }

    /// The first name at `range` with the surname after it, over initials, a
    /// patronymic and a surname's small words: "Maeve J. Corrigan" of "Maeve",
    /// and "Persis van der Berg". "Maeve ID" and "Hart Ltd" have none.
    pub(crate) fn with_surname(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let own = self.by_place.touched(range).into_iter();
        let last = own.clone().max()?;
        let lone = own.filter(|k| !self.is_title(*k)).count() == 1;
        if !lone || !self.words[last].word.long {
            return None;
        }
        let near = |k: usize| self.words.get(k).map(|w| &w.word);
        let initial = |k: usize| {
            let dotted = self.source[self.words[k].at.end..].starts_with('.');
            !self.words[k].word.long && (dotted || !letter_word(near, k, false))
        };
        let name = |k: usize| {
            let at = &self.words[k].at;
            let line = self.source[at.start..].lines().next().unwrap_or_default();
            self.words[k].word.letters() > 2
                && self.source[at.clone()].contains(char::is_lowercase)
                && !super::firm::is_form(line)
        };
        // One space, and none after "J.": two columns are two texts.
        let beside = |k: usize| {
            let (one, next) = (&self.words[k - 1], &self.words[k]);
            // A link's target stands elsewhere.
            let gap = (next.part == one.part)
                .then(|| self.source.get(one.at.end..next.at.start))
                .flatten()
                .filter(|gap| !gap.contains(['\n', '\t']));
            let blanks = gap.map(|gap| gap.chars().filter(|c| c.is_whitespace()).count());
            match &next.word.gap {
                Gap::Blank => blanks == Some(1),
                Gap::Mark(mark) => mark == "." && initial(k - 1) && blanks.is_some_and(|n| n < 2),
                _ => false,
            }
        };
        let follows = |k: &usize| {
            let next = &self.words[*k].word;
            beside(*k)
                && next.capital
                && next.lower != "the"
                && !self.is_title(*k)
                && !self.roles.contains(&next.lower)
                && !self.format_ends(k - 1)
                && (initial(*k) || name(*k))
        };
        let small = |k: usize| is_particle(&self.words[k].word.lower);
        let opens = |k: &usize| {
            let next = &self.words[*k].word;
            small(*k)
                && beside(*k)
                && !self.format_ends(k - 1)
                && (next.capital || small(k - 1) || opens_surname(&next.lower))
        };
        let mut end = None;
        for k in (last + 1..self.words.len()).take_while(|k| opens(k) || follows(k)) {
            if !initial(k) && (!small(k) || name(k)) {
                end = Some(k);
                if !small(k) && !patronymic_after_name(&self.words[k].word.lower) {
                    break;
                }
            }
        }
        let near = range.start..self.end_of(&self.words[end?].at);
        self.takes_alias(&near).is_ok().then_some(near)
    }

    /// A name asked about at `range`, with the first name or the patronymic
    /// that it leaves beside it: "Пётр Андреевич Гусев" where only "Андреевич
    /// Гусев" stands there.
    pub(crate) fn with_patronymic(&self, range: &Range<usize>) -> Range<usize> {
        let touched = self.by_place.touched(range);
        let (Some(&first), Some(&last)) = (touched.iter().min(), touched.iter().max()) else {
            return range.clone();
        };
        // The word at `k`, right after the one before it.
        let follows = |k: usize, other: usize| {
            let (Some(one), Some(other)) = (self.words.get(k), self.words.get(other)) else {
                return false;
            };
            one.word.gap == Gap::Blank
                && one.part == other.part
                && (other.word.capital && other.word.long && !other.word.is_title())
                && !self.roles.contains(&other.word.lower)
        };
        let patronymic = |k: usize| woman_by_patronymic(&self.words[k].word.lower).is_some();
        let mut whole = range.clone();
        if first > 0
            && patronymic(first)
            && follows(first, first - 1)
            && !self.format_ends(first - 1)
        {
            whole.start = self.words[first - 1].at.start;
        }
        // "Ильич" too.
        if follows(last + 1, last + 1)
            && patronymic_after_name(&self.words[last + 1].word.lower)
            && !self.format_ends(last)
        {
            whole.end = self.end_of(&self.words[last + 1].at);
        }
        whole
    }

    /// Whether bold, a link or a tag ends between word `k` and the next: what
    /// the rules add to a find never runs past that. "**Neil Hart** Partner".
    fn format_ends(&self, k: usize) -> bool {
        let Some(next) = self.words.get(k + 1) else {
            return false;
        };
        let between = (self.source.get(self.words[k].at.end..next.at.start)).unwrap_or_default();
        let unseen = |c: char| c == '.' || !c.is_whitespace() && !c.is_ascii();
        between.contains("</")
            || between.contains(']')
            || (between.trim_start_matches(unseen)).starts_with(['*', '_', '~', '`', '='])
    }

    /// Whether `whole` has more words than `range`, past the end of a format.
    pub(crate) fn past_format(&self, whole: &Range<usize>, range: &Range<usize>) -> bool {
        let inside = |k: usize, at| self.words.get(k).is_some_and(|w| overlap(&w.at, at));
        (self.by_place.touched(whole).into_iter())
            .filter(|&k| inside(k + 1, whole) && !(inside(k, range) && inside(k + 1, range)))
            .any(|k| self.format_ends(k))
    }

    fn beside(&self, range: &Range<usize>, on_line: bool) -> Option<Range<usize>> {
        let touched = self.by_place.touched(range);
        let mut inside =
            (touched.into_iter().map(|i| (i, &self.words[i]))).filter(|(i, _)| !self.is_title(*i));
        let (i, one) = inside.next()?;
        if inside.any(|(_, w)| w.part == one.part) {
            return None;
        }
        let part_text = (self.reading.parts())
            .find(|(part, _)| *part == one.part)?
            .1;
        let near = |w: &&Placed| {
            w.part == one.part && !(on_line && self.reading.ends_line(self.source, &one.at, &w.at))
        };
        let named = |k: usize| {
            let placed = self.words.get(k).filter(near)?;
            let glued = |k: usize| {
                (self.words.get(k)).is_some_and(|w| match &w.word.gap {
                    Gap::Joined => true,
                    Gap::Mark(mark) => mark.contains(['_', '/', '@', '\\']),
                    _ => false,
                })
            };
            let role = self.roles.contains(&placed.word.lower);
            let the = placed.word.lower == "the";
            let name = placed.word.capital && !self.is_title(k) && !role && !the;
            (name && !glued(k) && !glued(k + 1)).then_some(placed)
        };
        // A place of its own is somebody already, if the other word is free.
        let taken = |w: &Placed| self.named.iter().any(|at| overlap(at, &w.at));
        // "J. L." of a Penrow, on either side.
        let initial = |k: usize| {
            (self.words.get(k))
                .filter(near)
                .filter(|w| w.word.capital && !w.word.long && !taken(w))
                // Those of a name beside it: "Penrow J. L. Penrow".
                .filter(|w| {
                    !(self.found.iter()).any(|at| overlap(at, &w.at) && !overlap(at, range))
                })
        };
        let dotted = |w: &Placed| self.source[w.at.end..].starts_with('.');
        let parted = |w: &Placed| match &w.word.gap {
            Gap::Blank => true,
            Gap::Mark(mark) => mark == ".",
            _ => false,
        };
        if one.word.long {
            let ahead = (0..i)
                .rev()
                .take(2)
                .map_while(|k| initial(k).filter(|w| dotted(w) && parted(&self.words[k + 1])));
            if let Some(first) = ahead.last() {
                return Some(first.at.start..range.end);
            }
            let own = (i + 1..).take(2).filter(|_| !self.next_has_initials(i));
            let after = own.map_while(|k| {
                if self.format_ends(k - 1) {
                    return None;
                }
                let fits = |w: &&Placed| match k == i + 1 {
                    true => w.word.gap == Gap::Blank,
                    false => parted(w),
                };
                initial(k).filter(|w| dotted(w)).filter(fits)
            });
            if let Some(last) = after.last() {
                return Some(range.start..last.at.end + 1);
            }
        }
        // "i told taras Monday" says no longer name, but "xАнна Monday" does.
        let own = one.at.start.max(range.start)..one.at.end;
        if self.source[own].starts_with(char::is_lowercase) {
            return None;
        }
        // No sentence opens with "3Anna" or "Anna3".
        let opens = |w: &Placed| {
            !noted(&self.source[w.at.clone()]) && sentence_start_near(part_text, w.read.start)
        };
        // Whether a name would begin with the letter `k`: "Then A Hart".
        let begins = |k: usize| {
            let ahead = k.checked_sub(1).and_then(named);
            !ahead.is_some_and(|w| self.words[k].word.gap == Gap::Blank && !opens(w))
        };
        let before =
            i.checked_sub(1)
                .and_then(named)
                .filter(|w| match (&one.word.gap, w.word.long) {
                    (Gap::Blank, true) => {
                        !opens(w)
                            || self.named.iter().any(|at| overlap(at, &w.at))
                            || self.corrected.iter().any(|at| overlap(at, range))
                    }
                    // "J Penrow", but no "К Петрову".
                    (Gap::Blank, false) => match dotted(w) {
                        true => !one.word.long,
                        false => {
                            let near = |k: usize| {
                                let placed = self.words.get(k).filter(|w| w.part == one.part);
                                placed.map(|w| &w.word)
                            };
                            !letter_word(near, i - 1, begins(i - 1))
                        }
                    },
                    _ => false,
                });
        let after = named(i + 1)
            .filter(|w| w.word.gap == Gap::Blank && w.word.long)
            .filter(|_| !self.format_ends(i))
            .map(|w| range.start..self.end_of(&w.at));
        if let Some(before) = before.filter(|w| after.is_none() || !taken(w)) {
            // Both letters of "J R Lee".
            let first = i.checked_sub(2).and_then(initial).filter(|w| {
                let row = one.word.long && !before.word.long && before.word.gap == Gap::Blank;
                row && !dotted(before) && !dotted(w)
            });
            return Some(first.unwrap_or(before).at.start..range.end);
        }
        after
    }

    /// Where an alias can take the place of `found`, formatting at its edges
    /// included, or why none can. Before a "1", `ORG_2` would read as `ORG_21`.
    pub(crate) fn takes_alias(&self, found: &Range<usize>) -> Result<Range<usize>, InTextCause> {
        let digit = |at: usize| self.source[at..].starts_with(char::is_numeric);
        (self.reading.replaceable(self.source, found))
            .filter(|at| !(digit(at.end) && crate::runs_on(self.source, at)))
            .ok_or_else(|| self.reading.why_in_text(self.source, found))
    }
}

/// Whether `text`, which stands between two blanks, is no name by itself: only
/// letters in lower case, a role or a title.
pub fn no_name(text: &str, roles: &[String]) -> bool {
    // Georgian and others have one case, which Unicode calls the lower one.
    let cased = |c: char| c < '\u{590}' || ('\u{1e00}'..'\u{2000}').contains(&c);
    let lower =
        |c: char| c.is_lowercase() && cased(c) || is_combining_mark(c) || HYPHENS.contains(&c);
    let word = text.trim_matches(|c: char| !c.is_alphanumeric());
    !text.starts_with('@')
        && (word.chars().all(lower)
            || roles.contains(&word.to_lowercase())
            || Words::of(word).nobody())
}

/// Whether each word of `text` is a role or a title.
pub fn only_roles(text: &str, roles: &[String]) -> bool {
    text.split_whitespace().all(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        roles.contains(&word.to_lowercase()) || Words::of(word).nobody()
    })
}

/// Where the exact check of `text`, with an alias at each of `aliases`, finds
/// one of `known`: which one, and whether a word of it alone.
pub(super) fn exact(
    text: &str,
    aliases: &[Range<usize>],
    known: &[(Rc<Words>, Category)],
) -> Vec<(Range<usize>, usize, bool)> {
    let reading = Reading::with(text, aliases);
    let wordings = known.iter().enumerate().map(|(i, (words, category))| {
        let address = matches!(category, Category::Url | Category::Email);
        let said = if address { &words.written } else { &words.read };
        (i, said.as_str(), *category)
    });
    let whole = wordings::whole_wordings(&reading, text, wordings.clone());
    let lone = wordings::lone_words(&reading, text, wordings);
    (whole.into_iter().map(|(range, i)| (range, i, false)))
        .chain(lone.into_iter().map(|(range, i)| (range, i, true)))
        .collect()
}

fn occurrences(
    words: &[Placed],
    index: &Index,
    name: &Words,
    person: bool,
    stands: impl Fn(&Placed) -> bool,
) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    // Where it stands as it is written: "J. L." after "J. L. Penrow" is no
    // part of that one turned around.
    let mut first = 0;
    for turn in name.turns(person) {
        let want = name.parts(turn);
        let n = want.len();
        let mut starts: Vec<usize> = (want[0].keys().filter_map(|key| index.get(key)))
            .flatten()
            .copied()
            .collect();
        starts.sort_unstable();
        starts.dedup();
        for i in starts.into_iter().filter(|i| i + n <= words.len()) {
            let here = &words[i..i + n];
            let soft =
                name.len() == 1 && (here[0].soft || words.get(i + n).is_some_and(|w| w.soft));
            if (!soft || stands(&here[0]))
                && here[n - 1].part == here[0].part
                && read(&want, turn != 0, |k| &here[k].word, |here, want| {
                    // A firm's name has no "s".
                    here.may_be(want) && (person || !here.with_s.contains(&want.lower))
                })
                && (capitals(&want, |k| &here[k].word)
                    || name.any_case(person, &here[0].word.lower))
                // "и" is no initial of "И. Иванов", nor is "И" of "И Иванов".
                && (want.iter().zip(here)).all(|(w, h)| w.long || !w.capital || h.word.capital)
                && (0..n).all(|k| {
                    let near = |k: usize| here.get(k).map(|placed| &placed.word);
                    want[k].long || !letter_word(near, k, k == 0)
                })
            {
                let at = here[0].at.start..here[n - 1].at.end;
                let next = found[..first].partition_point(|one| one.end <= at.start);
                if !(found[..first].get(next)).is_some_and(|one| overlap(one, &at)) {
                    found.push(at);
                }
            }
        }
        if turn == 0 {
            // `words` may be more than one reading of a text.
            found.sort_by_key(|at| (at.start, at.end));
            first = found.len();
        }
    }
    found
}

/// Whether the words that `here` gives are those of `want`, in any case form;
/// `turned`: a surname that is written first or last here.
fn read<'w>(
    want: &[&Word],
    turned: bool,
    here: impl Fn(usize) -> &'w Word,
    is: impl Fn(&Word, &Word) -> bool,
) -> bool {
    want.iter().enumerate().all(|(k, want_k)| {
        let here = here(k);
        let joined = || {
            let initial = !want_k.long || !want[k - 1].long;
            let comma = initial && matches!(&here.gap, Gap::Mark(mark) if mark == ",");
            turned && (here.gap == Gap::Blank || comma) && !want_k.hyphened()
                || joins(&want_k.gap, &here.gap, initial)
        };
        is(here, want_k) && (k == 0 || joined())
    })
}

/// Whether each word that `want` has with a capital has one here too.
fn capitals<'w>(want: &[&Word], here: impl Fn(usize) -> &'w Word) -> bool {
    (want.iter().enumerate())
        .all(|(k, want)| here(k).capital || !want.capital || k > 0 && want.hyphened())
}

/// `range`, a part of `word`, with what a hyphen makes one name of it:
/// "Smith-Ann" and "AB-12", but not "Finch-owned". A line may end right after
/// the hyphen.
fn hyphened(source: &str, word: &Range<usize>, range: Range<usize>) -> Range<usize> {
    let name = |rest: &str| {
        let parts = rest
            .split(HYPHENS)
            .map(|part| part.trim_start_matches(LINE_START));
        let mut parts = parts.filter(|part| !part.is_empty());
        parts.all(|part| part.starts_with(|c: char| c.is_uppercase() || c.is_numeric()))
    };
    let before = source.get(word.start..range.start).unwrap_or_default();
    let after = source.get(range.end..word.end).unwrap_or_default();
    let ends = before.trim_end_matches(LINE_START).ends_with(HYPHENS);
    let start = match ends && name(before) {
        true => word.start,
        false => range.start,
    };
    match after.starts_with(HYPHENS) && name(after) {
        true => start..word.end,
        false => start..range.end,
    }
}

/// `at` in `source` with all letters of a word that it cuts, but nothing out
/// of `whole`: "Harts" for "Hart", and no "Smith-Jones" for "Smith".
pub(super) fn uncut(source: &str, at: &Range<usize>, whole: &Range<usize>) -> Range<usize> {
    let letter = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    let Range { mut start, mut end } = at.clone();
    if source[at.clone()].starts_with(letter)
        && let Some(before) = source.get(whole.start..at.start)
    {
        start = whole.start + before.trim_end_matches(letter).len();
    }
    if source[at.clone()].ends_with(letter)
        && let Some(after) = source.get(at.end..whole.end)
    {
        end = whole.end - after.trim_start_matches(letter).len();
    }
    start..end
}

/// A decision over words. What is replaced hides all under it, and words left
/// as they are only a name that has each of them.
pub(super) struct Over {
    pub range: Range<usize>,
    pub replaced: bool,
    /// As what the user was asked about words that were left.
    pub left: Option<Category>,
}

/// All that was decided in a document, by where it stands.
pub(super) struct Decisions {
    pub all: Vec<Over>,
    by_place: ByPlace,
}

impl Decisions {
    pub fn of(all: Vec<Over>) -> Self {
        let by_place = ByPlace::of(all.iter().map(|over| &over.range));
        Self { all, by_place }
    }

    /// Those that `range` overlaps.
    pub fn at(&self, range: &Range<usize>) -> impl Iterator<Item = &Over> {
        (self.by_place.touched(range).into_iter()).map(|at| &self.all[at])
    }
}

/// Whether words parted by `here` can be a name written with `wanted`
/// between them; `initial`: one of the two is an initial.
fn joins(wanted: &Gap, here: &Gap, initial: bool) -> bool {
    let mark = |gap: &Gap, of: &[&str]| matches!(gap, Gap::Mark(m) if of.contains(&m.as_str()));
    wanted == here
        || *here == Gap::Blank && mark(wanted, &[",", "."])
        || initial && mark(here, &["."]) && (*wanted == Gap::Blank || mark(wanted, &["."]))
}

/// Each person's own words in `range`, which was found as one person: "Helen
/// and Robert Grant" is two. `cuts` as in [`Text::of`].
pub(super) fn people(source: &str, range: Range<usize>, cuts: &[usize]) -> Vec<Range<usize>> {
    let found = &source[range.clone()];
    if !found.contains('&') && !Words::of(found).words.iter().any(Word::is_and) {
        return vec![range];
    }
    let cuts: Vec<_> = (cuts.iter())
        .filter(|at| range.contains(at))
        .map(|at| at - range.start)
        .collect();
    let text = Text::of(found, &cuts);
    // Each "&" between blanks: "P&P" is one word.
    let ands = |from: usize, to: usize| {
        let gap = found.get(from..to).unwrap_or_default();
        gap.match_indices('&').filter_map(move |(at, _)| {
            let end = at + if gap[at..].starts_with("&amp;") { 5 } else { 1 };
            let blank = |c: char| c.is_whitespace();
            let before = gap[..at].ends_with(blank) || gap[..at].ends_with("&nbsp;");
            let after = gap[end..].starts_with(blank) || gap[end..].starts_with("&nbsp;");
            (before && after).then(|| from + at..from + end)
        })
    };
    let capitals = |word: &Placed| {
        let word = &found[word.at.clone()];
        word == word.to_uppercase()
    };
    let mut joints: Vec<Range<usize>> = Vec::new();
    for [near, one, next] in text.words.array_windows() {
        // Initials are no such word: "Иван И. Петров", "Robert ET Grant", but
        // "ОРЛОВ И ПЕТРОВ".
        let two = capitals(near) && near.word.long && next.word.long;
        let dot = found[one.at.end..].starts_with('.');
        let letters = one.at.len() < 3 && capitals(one) && (dot || !two);
        if one.word.is_and() && !letters {
            joints.push(one.at.clone());
        }
    }
    for [near, one] in text.words.array_windows() {
        joints.extend(ands(near.at.end, one.at.start));
    }
    if joints.is_empty() {
        return vec![range];
    }
    // Not those of a link's target.
    let formatted = text.words.iter().any(|word| word.part == Part::Flow);
    let words = |run: &Range<usize>| {
        let touched = text.by_place.touched(run).into_iter();
        let seen = touched.filter(|k| !formatted || text.words[*k].part == Part::Flow);
        seen.map(|k| &text.words[k].word).collect::<Vec<_>>()
    };
    let runs = text.runs(&(0..found.len()), &joints);
    // No person's name has more than four words.
    let long = |run| (words(run).iter()).filter(|w| !w.is_title_before()).count() > 4;
    if runs.iter().any(long) {
        return vec![range];
    }
    // "Mr" of "Mr and Mrs Grant" is nobody, but "MS" are initials.
    let shout = |run: &Range<usize>| found[run.clone()] == found[run.clone()].to_uppercase();
    let nobody = |k: usize| {
        let own = words(&runs[k]);
        runs.get(k + 1).is_some_and(|next| {
            let titled = words(next).first().is_some_and(|w| w.is_title_before());
            titled && (shout(next) || !shout(&runs[k]))
        }) && match &own[..] {
            [one] => one.is_title_before(),
            all => !all.is_empty() && all.iter().all(|word| word.is_title()),
        }
    };
    (runs.iter().enumerate())
        .filter(|(k, _)| !nobody(*k))
        .map(|(_, run)| range.start + run.start..range.start + run.end)
        .collect()
}

/// Whether `text`, cut off a name of `category`, is nobody's: a title, or the
/// legal form of a firm. The "MS" of "Acme MS" is no title.
pub(super) fn nothing(text: &str, category: Category) -> bool {
    match category {
        Category::Person => Words::of(text).nobody(),
        Category::Organization => super::firm::only_form(text),
        _ => false,
    }
}

/// What is left of what was found at `range` after the text at `typed` was
/// typed in it. "James" is a part of "Daniel James Hart", and "Reed and Nora"
/// makes two names of it, each with its words. Of "Daniel left. Mr Hart", the
/// words on both sides are left. An address or a number stays one: it may have
/// any words in it ("flat 3").
pub(super) fn typed_into(
    source: &str,
    range: Range<usize>,
    typed: &Range<usize>,
    category: Category,
    cuts: &[usize],
) -> Vec<Range<usize>> {
    let person = category == Category::Person;
    // "Elm Row, Ltd" is a firm, too.
    let blank = source[typed.clone()].contains(char::is_whitespace);
    if !person && !(category == Category::Organization && blank) {
        return vec![range];
    }
    let all = match person {
        true => people(source, range, cuts),
        false => vec![range],
    };
    let mut left = Vec::new();
    for one in all {
        let (start, end) = (one.start.max(typed.start), one.end.min(typed.end));
        // "Hart, Daniel" is as much one name as "Hart Daniel".
        let ends = |c: char| c.is_alphanumeric() || matches!(c, '.' | '!' | '?' | '…' | '\n');
        let same = start >= end || !source[start..end].contains(ends);
        if same || part_of_name(source, &one, &(start..end), person) {
            left.push(one);
            continue;
        }
        // Words that it only changed stay: "Dan" with "iela met Mig" typed in it.
        let text = Text::of(source, cuts);
        let cut = |at: usize| (text.words.iter()).find(|w| w.at.start < at && at < w.at.end);
        let typed = cut(start).map_or(start, |word| word.at.end);
        let typed = typed..cut(end).map_or(end, |word| word.at.start).max(typed);
        let sides = text.runs(&one, &[typed]).into_iter();
        left.extend(sides.filter(|side| !nothing(&source[side.clone()], category)));
    }
    left
}

/// Whether the words at `typed` can stand inside the one name that `name` is:
/// no other words, nor a line end or the end of a sentence between two. In a
/// person's name no other mark either, as in "Elm & Sons (UK) Ltd".
fn part_of_name(source: &str, name: &Range<usize>, typed: &Range<usize>, person: bool) -> bool {
    let found = &source[name.clone()];
    let typed = typed.start - name.start..typed.end - name.start;
    let text = Text::of(found, &[]);
    let formatted = text.words.iter().any(|word| word.part == Part::Flow);
    let words: Vec<_> = (text.words.iter())
        .filter(|word| !formatted || word.part == Part::Flow)
        .skip_while(|word| word.word.is_title_before())
        .collect();
    let in_it = |word: &Placed| overlap(&word.at, &typed);
    let small = |word: &Placed| found[word.at.clone()].starts_with(char::is_lowercase);
    let all_small = person && words.iter().all(|word| small(word));
    let of_name = |word: &Placed| {
        !word.word.is_title() && (all_small || !small(word) || is_particle(&word.word.lower))
    };
    let near = |near: &Placed, next: &Placed, gap: Range<usize>| {
        let dot = || matches!(&next.word.gap, Gap::Mark(mark) if mark == ".");
        let blank = matches!(next.word.gap, Gap::Blank | Gap::Joined);
        let marks = match person {
            true => blank || !near.word.long && dot(),
            false => !near.word.long || !found[gap.clone()].contains(['.', '!', '?', ';', ':']),
        };
        marks && !found[gap].contains('\n')
    };
    (!person || words.len() <= 4)
        && words.iter().all(|word| !in_it(word) || of_name(word))
        && (words.windows(2)).all(|two| {
            let gap = two[0].at.end..two[1].at.start.max(two[0].at.end);
            !overlap(&gap, &typed) || near(two[0], two[1], gap)
        })
}

/// The line ends inside a text's paragraphs, looked for once.
pub(super) type Breaks = OnceCell<Vec<Range<usize>>>;

/// `word` of `source` with what goes on in the next line, or began in the one
/// before, where a line ends right after a hyphen: "Smith-" and "Jones", "AB-"
/// and "12". Not over one of `cuts`.
fn over_line(source: &str, word: Range<usize>, cuts: &[usize], breaks: &Breaks) -> Range<usize> {
    // Whether the line end between the two, after a hyphen, is one inside a
    // paragraph, and nothing is cut there.
    let folds = |at: usize, to: usize| {
        let breaks = breaks.get_or_init(|| crate::syntax::folded_breaks(source));
        let fold = breaks.binary_search_by_key(&at, |fold| fold.start);
        !cuts.iter().any(|cut| (at - 1..=to).contains(cut))
            && fold.is_ok_and(|fold| breaks[fold].end == to)
    };
    let cuts_in = |line: Range<usize>| -> Vec<usize> {
        let own = cuts.iter().filter(|cut| line.contains(cut));
        own.map(|cut| cut - line.start).collect()
    };
    let name = |word: &str| word.starts_with(|c: char| c.is_uppercase() || c.is_numeric());
    let Range { mut start, mut end } = word;
    // No name is written over more lines.
    for _ in 0..3 {
        let rest = &source[end..];
        if !rest.starts_with("-\n") && !rest.starts_with("-\r\n") {
            break;
        }
        let next = rest[1..].trim_start_matches(LINE_START);
        let line = next.split(char::is_whitespace).next().unwrap_or_default();
        let next = source.len() - next.len();
        let near = cuts_in(next..next + line.len());
        match tokens(line, &near, Mixed::Sure).first() {
            Some((own, _)) if own.start == 0 && name(line) && folds(end + 1, next) => {
                end = next + own.end;
            }
            _ => break,
        }
    }
    for _ in 0..3 {
        let before = source[..start].trim_end_matches(LINE_START);
        let Some(line) = before.strip_suffix('-').filter(|_| before.len() < start) else {
            break;
        };
        let line = line.rsplit(char::is_whitespace).next().unwrap_or_default();
        let from = before.len() - 1 - line.len();
        let near = cuts_in(from..from + line.len());
        match tokens(line, &near, Mixed::Sure).last() {
            Some((own, _))
                if own.end == line.len()
                    && name(&line[own.clone()])
                    && folds(before.len(), start) =>
            {
                start = from + own.start;
            }
            _ => break,
        }
    }
    start..end
}

/// `range` of `source` widened to whole words, without blanks at its ends.
/// Any other mark there is the scan's to say: "ООО «Кедр»", "(202) 555-0164".
/// `cuts` as in [`Text::of`].
pub(super) fn widened(
    source: &str,
    range: Range<usize>,
    cuts: &[usize],
    breaks: &Breaks,
) -> Range<usize> {
    if crate::mrz::surname_at(source, &range) || crate::mrz::number_at(source, &range) {
        return range;
    }
    let from = source[..range.start]
        .rfind(char::is_whitespace)
        .map_or(0, |i| {
            i + source[i..].chars().next().map_or(1, char::len_utf8)
        });
    let to = source[range.end..]
        .find(char::is_whitespace)
        .map_or(source.len(), |i| range.end + i);
    let near: Vec<usize> = cuts
        .iter()
        .filter(|c| (from..=to).contains(c))
        .map(|c| c - from)
        .collect();
    let mut hit = (tokens(&source[from..to], &near, Mixed::Sure).into_iter())
        .map(|(at, _)| from + at.start..from + at.end)
        .filter(|at| at.start < range.end && range.start < at.end);
    let Some(first) = hit.next() else {
        return range;
    };
    let last = hit.next_back().unwrap_or(first.clone());
    // A whole word, but for "-owned".
    let word = over_line(source, first.start..last.end, cuts, breaks);
    // "Smith-" with "Jones" in the next line is found as "Smith" is.
    let mut range = range;
    if word.start < first.start {
        range.start = range.start.max(first.start);
    }
    if last.end < word.end {
        range.end = range.end.min(last.end);
    }
    let at_hyphen =
        |at: usize| source[..at].ends_with(HYPHENS) || at == first.start && word.start < at;
    let ends = |at: usize| source[at..].starts_with(HYPHENS);
    let widened = hyphened(source, &word, range.clone());
    let (mut start, mut end) = (
        if at_hyphen(range.start) {
            widened.start
        } else {
            first.start.min(range.start)
        },
        if ends(range.end) {
            widened.end
        } else {
            last.end.max(range.end)
        },
    );
    let text = &source[start..end];
    end -= text.len() - text.trim_end().len();
    start += text.trim_end().len() - text.trim().len();
    start..end
}

/// [`widened`], then without what is no word at its ends.
pub(super) fn whole(
    source: &str,
    range: Range<usize>,
    cuts: &[usize],
    breaks: &Breaks,
) -> Range<usize> {
    if crate::mrz::surname_at(source, &range) || crate::mrz::number_at(source, &range) {
        return range;
    }
    let Range { mut start, mut end } = widened(source, range, cuts, breaks);
    let word = |c: char| c.is_alphanumeric();
    start += source[start..end]
        .find(|c| word(c) || "*_[+".contains(c))
        .unwrap_or(0);
    // An accent of its own belongs to the letter before it.
    loop {
        let text = &source[start..end];
        let letter = text.trim_end_matches(is_combining_mark);
        if letter.ends_with(word) {
            return start..end;
        }
        let mark = |c: char| !word(c) && !is_combining_mark(c) && !"*_.)]".contains(c);
        let kept = letter.trim_end_matches(mark);
        end = start + kept.len();
        if kept.len() == letter.len() {
            return start..end;
        }
    }
}
