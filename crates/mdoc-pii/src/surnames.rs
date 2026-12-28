//! The case forms of Russian surnames by the kinds of their endings: like an
//! adjective ("Толстой", "Толстого"), and like a noun, some of which lose a
//! vowel ("Кравец", "Кравца"). A word is read back to the surnames it may be a
//! form of.

use std::{collections::HashMap, sync::LazyLock};

/// A kind of surname. All its words are a stem that ends in one of `after`,
/// and an ending.
struct Kind {
    /// The ending of its basic form.
    basic: &'static str,
    after: &'static [&'static str],
    /// The end of the stem that the other forms have in place of `basic`.
    stem: &'static str,
    /// Of one person.
    cases: &'static [&'static str],
    /// Of a family.
    plural: &'static [&'static str],
}

const ANY: &[&str] = &[""];
/// Before these an "ы" is an "и".
const BACK: &[&str] = &["г", "к", "х"];
const HISSING: &[&str] = &["ж", "ш", "ч", "щ"];
const BACK_HISSING: &[&str] = &["г", "к", "х", "ж", "ш", "ч", "щ"];
const HARD: &[&str] = &[
    "б", "в", "д", "з", "л", "м", "н", "п", "р", "с", "т", "ф", "ц",
];
/// Before the endings of "Синий", "Рыжий" and "Лисий".
const SOFT: &[&str] = &[
    "б", "в", "д", "ж", "з", "л", "м", "н", "п", "р", "с", "т", "ф", "ц", "ч", "ш", "щ",
];
const CONSONANTS: &[&str] = &[
    "б", "в", "г", "д", "ж", "з", "й", "к", "л", "м", "н", "п", "р", "с", "т", "ф", "х", "ц", "ч",
    "ш", "щ",
];
const VOWELS: &[&str] = &["а", "е", "ё", "и", "о", "у", "ы", "э", "ю", "я"];
/// Those of men that women have with an "а".
const MENS: &[&str] = &["ов", "ев", "ёв", "ин", "ын"];

const HARD_CASES: &[&str] = &["а", "у", "ом", "ем", "е"];
const HARD_PLURAL: &[&str] = &["ы", "и", "ов", "ев", "ам", "ами", "ах"];
const SOFT_CASES: &[&str] = &["я", "ю", "ем", "ём", "е"];
const SOFT_PLURAL: &[&str] = &["и", "ей", "ев", "ям", "ями", "ях"];

const fn kind(
    basic: &'static str,
    after: &'static [&'static str],
    stem: &'static str,
    cases: &'static [&'static str],
    plural: &'static [&'static str],
) -> Kind {
    Kind {
        basic,
        after,
        stem,
        cases,
        plural,
    }
}

/// Like an adjective, a man's: genitive, dative, instrumental and
/// prepositional. The likelier basic form of a case is first.
const HIS: [Kind; 5] = [
    kind(
        "ый",
        HARD,
        "",
        &["ого", "ому", "ым", "ом"],
        &["ые", "ых", "ыми"],
    ),
    kind(
        "ий",
        BACK,
        "",
        &["ого", "ому", "им", "ом"],
        &["ие", "их", "ими"],
    ),
    kind(
        "ий",
        SOFT,
        "",
        &["его", "ему", "им", "ем"],
        &["ие", "их", "ими"],
    ),
    kind(
        "ой",
        HARD,
        "",
        &["ого", "ому", "ым", "ом"],
        &["ые", "ых", "ыми"],
    ),
    kind(
        "ой",
        BACK_HISSING,
        "",
        &["ого", "ому", "им", "ом"],
        &["ие", "их", "ими"],
    ),
];
/// A woman's: genitive, dative, instrumental and prepositional are one.
const HERS: [Kind; 4] = [
    kind(
        "ая",
        HARD,
        "",
        &["ой", "ою", "ую"],
        &["ые", "ых", "ым", "ыми"],
    ),
    kind(
        "ая",
        BACK,
        "",
        &["ой", "ою", "ую"],
        &["ие", "их", "им", "ими"],
    ),
    kind(
        "ая",
        HISSING,
        "",
        &["ей", "ею", "ую"],
        &["ие", "их", "им", "ими"],
    ),
    kind(
        "яя",
        &["н"],
        "",
        &["ей", "ею", "юю"],
        &["ие", "их", "им", "ими"],
    ),
];
/// What [`super::full_names::surname_endings`] and the given names' endings
/// leave out.
const NOUNS: [Kind; 38] = [
    // "Лисий", "Лисьего".
    kind(
        "ий",
        SOFT,
        "ь",
        &["его", "ему", "им", "ем"],
        &["и", "их", "ими"],
    ),
    kind("", MENS, "", &[], &["ы", "ых", "ыми"]),
    kind("а", MENS, "", &["ою"], &["ы", "ых", "ым", "ыми"]),
    kind("", &["ц", "ж", "ш", "ч", "щ"], "", &["ем"], &["ей", "ев"]),
    kind("", HARD, "", &[], &["ы", "ов", "ам", "ами", "ах"]),
    kind("", BACK_HISSING, "", &[], &["и", "ов", "ам", "ами", "ах"]),
    kind("а", CONSONANTS, "", &["ою", "ею"], &["ам", "ами", "ах"]),
    kind("я", ANY, "", &["ею"], &["ям", "ями", "ях"]),
    kind(
        "ь",
        CONSONANTS,
        "",
        &["ью"],
        &["и", "ей", "ям", "ями", "ях"],
    ),
    kind(
        "й",
        &["а", "е", "о", "у", "ю", "я"],
        "",
        &[],
        &["и", "ев", "ям", "ями", "ях"],
    ),
    // These lose a vowel.
    kind("ец", CONSONANTS, "ц", HARD_CASES, HARD_PLURAL),
    kind("лец", ANY, "льц", HARD_CASES, HARD_PLURAL),
    kind("ец", VOWELS, "йц", HARD_CASES, HARD_PLURAL),
    kind("яц", VOWELS, "йц", HARD_CASES, HARD_PLURAL),
    kind("ок", CONSONANTS, "к", HARD_CASES, HARD_PLURAL),
    kind("ек", CONSONANTS, "к", HARD_CASES, HARD_PLURAL),
    kind("ёк", CONSONANTS, "к", HARD_CASES, HARD_PLURAL),
    kind("ек", CONSONANTS, "ьк", HARD_CASES, HARD_PLURAL),
    kind("ёк", CONSONANTS, "ьк", HARD_CASES, HARD_PLURAL),
    kind("ек", VOWELS, "йк", HARD_CASES, HARD_PLURAL),
    kind("ёк", VOWELS, "йк", HARD_CASES, HARD_PLURAL),
    kind("ел", CONSONANTS, "л", HARD_CASES, HARD_PLURAL),
    kind("ёл", CONSONANTS, "л", HARD_CASES, HARD_PLURAL),
    kind("ол", CONSONANTS, "л", HARD_CASES, HARD_PLURAL),
    kind("ер", CONSONANTS, "р", HARD_CASES, HARD_PLURAL),
    kind("ёр", CONSONANTS, "р", HARD_CASES, HARD_PLURAL),
    kind("ор", CONSONANTS, "р", HARD_CASES, HARD_PLURAL),
    kind("лев", ANY, "льв", HARD_CASES, HARD_PLURAL),
    kind("лоб", ANY, "лб", HARD_CASES, HARD_PLURAL),
    kind("ей", CONSONANTS, "ь", SOFT_CASES, SOFT_PLURAL),
    kind("ень", CONSONANTS, "н", SOFT_CASES, SOFT_PLURAL),
    kind("онь", CONSONANTS, "н", SOFT_CASES, SOFT_PLURAL),
    kind("ель", CONSONANTS, "л", SOFT_CASES, SOFT_PLURAL),
    kind("оль", CONSONANTS, "л", SOFT_CASES, SOFT_PLURAL),
    kind("оть", CONSONANTS, "т", SOFT_CASES, SOFT_PLURAL),
    kind("еть", CONSONANTS, "т", SOFT_CASES, SOFT_PLURAL),
    kind("овь", CONSONANTS, "в", &["и"], &[]),
    kind("ень", VOWELS, "йн", SOFT_CASES, SOFT_PLURAL),
];

impl Kind {
    /// `word` without `ending`, if that is a stem of this kind.
    fn stem_of<'w>(&self, word: &'w str, ending: &str) -> Option<&'w str> {
        let stem = word.strip_suffix(ending)?.strip_suffix(self.stem)?;
        self.fits(stem).then_some(stem)
    }

    fn fits(&self, stem: &str) -> bool {
        (self.after == ANY || stem.chars().count() > usize::from(self.stem.is_empty()))
            && self.after.iter().any(|end| stem.ends_with(end))
    }
}

/// The surnames that `word` (lowercase Cyrillic) may be such a case form of,
/// and those whose family it may be. In small letters it is neither one like
/// an adjective ("белого") nor a family but "ивановы": those are words of
/// their own.
pub(crate) fn basic(word: &str, capital: bool) -> (Vec<String>, Vec<String>) {
    let (mut cases, mut family) = (Vec::new(), Vec::new());
    let ends = word.chars().next_back();
    for (kind, ending, one) in ends.and_then(|c| ENDINGS.get(&c)).into_iter().flatten() {
        let own = match one {
            true => !like_adjective(kind.basic),
            false => kind.after == MENS,
        };
        if !capital && !own {
            continue;
        }
        let Some(stem) = kind.stem_of(word, ending) else {
            continue;
        };
        let found = if *one { &mut cases } else { &mut family };
        let surname = format!("{stem}{}", kind.basic);
        if surname != word && !found.contains(&surname) {
            found.push(surname);
        }
    }
    (cases, family)
}

type Ending = (&'static Kind, &'static str, bool);
/// Each kind's endings by their last letter, and whether each is a case of one
/// person.
static ENDINGS: LazyLock<HashMap<char, Vec<Ending>>> = LazyLock::new(|| {
    let mut all: HashMap<char, Vec<Ending>> = HashMap::new();
    for kind in HIS.iter().chain(&HERS).chain(&NOUNS) {
        let cases = kind.cases.iter().map(|ending| (kind, *ending, true));
        for ending in cases.chain(kind.plural.iter().map(|ending| (kind, *ending, false))) {
            let last = ending.1.chars().next_back();
            all.entry(last.expect("no case is empty"))
                .or_default()
                .push(ending);
        }
    }
    all
});

/// The surname like an adjective that `word`, which has one of `endings`, is
/// most likely a case of.
pub(crate) fn adjective_back(word: &str, woman: bool, endings: &[&str]) -> Option<String> {
    let kinds: &[Kind] = if woman { &HERS } else { &HIS };
    kinds.iter().find_map(|kind| {
        let mut own = kind.cases.iter().filter(|ending| endings.contains(ending));
        let stem = own.find_map(|ending| kind.stem_of(word, ending))?;
        (stem.chars().count() > 1).then(|| format!("{stem}{}", kind.basic))
    })
}

/// Letters of the Latin script, also those of Vietnamese ("ễ").
static LATIN: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^[\p{Latin}\p{M}'-]+$").expect("a valid pattern"));

/// What `word` (lowercase) with a capital may be a German genitive or an
/// English family of: "Müllers", "Dietzens", "Harrises".
pub(crate) fn without_s(word: &str) -> Vec<String> {
    let hissing = |stem: &str| stem.ends_with(['s', 'x', 'z', 'ß']);
    let of = |ending: &str| {
        let stem = word.strip_suffix(ending)?;
        (hissing(stem) != (ending == "s") && stem.chars().count() > 1).then(|| stem.to_owned())
    };
    match word.ends_with('s') && LATIN.is_match(word) {
        true => ["s", "es", "ens"].into_iter().filter_map(of).collect(),
        false => Vec::new(),
    }
}

/// Whether two words are two people's own names: "Толстой" and "Толстая".
/// "Бельской" is mostly "Бельская", as "Петровой" is "Петрова".
pub(crate) fn two_own(one: &str, other: &str) -> bool {
    let common = |a: &str, b: &str| {
        a.strip_suffix("ой").is_some_and(|stem| {
            b.strip_suffix("ая") == Some(stem)
                && !["ск", "цк"].iter().any(|end| stem.ends_with(end))
        })
    };
    common(one, other) || common(other, one)
}

/// Whether `word` may name a family like "Ивановы" or "Ильины"; "Марины" and
/// "Вовы" may too.
pub(crate) fn may_be_family(word: &str) -> bool {
    word.strip_suffix('ы').is_some_and(like_ivanov)
}

/// Whether `word` ends as few other words than surnames and adjectives do.
pub(crate) fn own_kind(word: &str) -> bool {
    like_adjective(word) || like_ivanov(word)
}

pub(crate) fn like_ivanov(word: &str) -> bool {
    MENS.iter().any(|end| word.ends_with(end))
}

/// Whether `word` has the basic ending of a surname like an adjective.
pub(crate) fn like_adjective(word: &str) -> bool {
    of_woman(word).is_some()
}

/// Whether `surname`, if it is like an adjective, is a woman's.
pub(crate) fn of_woman(surname: &str) -> Option<bool> {
    let of = |kinds: &[Kind]| kinds.iter().any(|kind| surname.ends_with(kind.basic));
    match (of(&HERS), of(&HIS)) {
        (true, _) => Some(true),
        (_, his) => his.then_some(false),
    }
}
