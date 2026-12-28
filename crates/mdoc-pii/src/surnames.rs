//! The case forms of Russian surnames by the kinds of their endings: like an
//! adjective ("Толстой", "Толстого"), and like a noun, some of which lose a
//! vowel ("Кравец", "Кравца"). A word is read back to the surnames it may be a
//! form of.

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
    kind("ая", HARD, "", &["ой", "ую"], &["ые", "ых", "ым", "ыми"]),
    kind("ая", BACK, "", &["ой", "ую"], &["ие", "их", "им", "ими"]),
    kind("ая", HISSING, "", &["ей", "ую"], &["ие", "их", "им", "ими"]),
    kind("яя", &["н"], "", &["ей", "юю"], &["ие", "их", "им", "ими"]),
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
    kind("а", MENS, "", &[], &["ы", "ых", "ым", "ыми"]),
    kind("", &["ц", "ж", "ш", "ч", "щ"], "", &["ем"], &["ей", "ев"]),
    kind("", HARD, "", &[], &["ы", "ов", "ам", "ами", "ах"]),
    kind("", BACK_HISSING, "", &[], &["и", "ов", "ам", "ами", "ах"]),
    kind("а", CONSONANTS, "", &[], &["ам", "ами", "ах"]),
    kind("я", ANY, "", &[], &["ям", "ями", "ях"]),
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

fn kinds() -> impl Iterator<Item = &'static Kind> {
    HIS.iter().chain(&HERS).chain(&NOUNS)
}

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
/// and those whose family it may be.
pub(crate) fn basic(word: &str) -> (Vec<String>, Vec<String>) {
    let of = |which: fn(&Kind) -> &'static [&'static str]| {
        let mut found: Vec<String> = Vec::new();
        for kind in kinds() {
            for ending in which(kind) {
                let Some(stem) = kind.stem_of(word, ending) else {
                    continue;
                };
                let surname = format!("{stem}{}", kind.basic);
                if surname != word && !found.contains(&surname) {
                    found.push(surname);
                }
            }
        }
        found
    };
    (of(|kind| kind.cases), of(|kind| kind.plural))
}

/// The surname like an adjective that `word` is most likely another case of.
/// Beside an ending that others have too ("Берёзой"), only the most common
/// ones count.
pub(crate) fn adjective_back(word: &str, woman: bool, instrumental: bool) -> Option<String> {
    let kinds: &[Kind] = if woman { &HERS } else { &HIS };
    let shared = |ending: &str| instrumental && ["ой", "ей", "ем"].contains(&ending);
    kinds.iter().find_map(|kind| {
        let of = |ending: &&str| {
            let stem = kind.stem_of(word, ending)?;
            (stem.chars().count() > 1
                && (!shared(ending) || ["ск", "цк"].iter().any(|end| stem.ends_with(end))))
            .then(|| format!("{stem}{}", kind.basic))
        };
        kind.cases.iter().find_map(of)
    })
}

/// Whether two words are two people's own names, or one's and a family's:
/// "Толстой" and "Толстая", "Иванова" and "Ивановы". "Бельской" is mostly
/// "Бельская", as "Петровой" is "Петрова".
pub(crate) fn two_own(one: &str, other: &str) -> bool {
    let common = |a: &str, b: &str| {
        a.strip_suffix("ой").is_some_and(|stem| {
            b.strip_suffix("ая") == Some(stem)
                && !["ск", "цк"].iter().any(|end| stem.ends_with(end))
        }) || a.strip_suffix('ы').is_some_and(|stem| {
            b.strip_suffix('а') == Some(stem) && MENS.iter().any(|end| stem.ends_with(end))
        })
    };
    common(one, other) || common(other, one)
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
