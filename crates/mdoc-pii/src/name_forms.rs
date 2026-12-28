//! The forms of a known full person name elsewhere in a document: the surname
//! alone (with a title), the first name alone, first name and patronymic, the
//! surname with initials, the whole name in another wording (a case form, a
//! patronymic added), Russian case forms of each (a fixed suffix table, not
//! morphology) and nicknames from [`nicknames`]. A whole name is found before
//! its parts, so it is one proposal. A surname with initials ("Penrow, J. L.",
//! «И. И. Иванов») spreads its surname's forms and other initialled wordings
//! as a full name does (#749).
use super::{
    exact_boundary,
    full_names::{
        TITLES, cyrillic, is_feminine, is_particle, merge_particles, name_words_cased,
        split_full_name_inflected, stands_for_nobody, surname_endings, surname_forms,
    },
    intersects, safe_span, surnames,
    syntax::protected_syntax,
};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    sync::LazyLock,
};
use unicode_normalization::UnicodeNormalization;

/// Nicknames of a lowercase given name, lowercase. Only names already in the
/// document yield them. Data until the rule pack's `variants` section takes
/// it over.
pub(crate) fn nicknames(given: &str) -> &'static [&'static str] {
    const TABLE: &[(&str, &[&str])] = &[
        // Russian
        ("александр", &["саша", "шура"]),
        ("александра", &["саша", "шура"]),
        ("алексей", &["лёша", "леша"]),
        ("анастасия", &["настя"]),
        ("андрей", &["андрюша"]),
        ("анна", &["аня"]),
        ("владимир", &["володя", "вова"]),
        ("галина", &["галя"]),
        ("дмитрий", &["дима"]),
        ("евгений", &["женя"]),
        ("евгения", &["женя"]),
        ("екатерина", &["катя"]),
        ("елена", &["лена"]),
        ("елизавета", &["лиза"]),
        ("иван", &["ваня"]),
        ("ирина", &["ира"]),
        ("константин", &["костя"]),
        ("ксения", &["ксюша"]),
        ("людмила", &["люда"]),
        ("мария", &["маша", "маруся"]),
        ("марина", &["мариша"]),
        ("михаил", &["миша"]),
        ("надежда", &["надя"]),
        ("наталья", &["наташа"]),
        ("николай", &["коля"]),
        ("ольга", &["оля"]),
        ("павел", &["паша"]),
        ("светлана", &["света"]),
        ("сергей", &["серёжа", "сережа"]),
        ("татьяна", &["таня"]),
        ("юлия", &["юля"]),
        // English
        ("alexander", &["alex"]),
        ("anthony", &["tony"]),
        ("benjamin", &["ben"]),
        ("catherine", &["cathy", "kate", "katie"]),
        ("charles", &["charlie", "chuck"]),
        ("christopher", &["chris"]),
        ("daniel", &["dan", "danny"]),
        ("deborah", &["debbie"]),
        ("edward", &["eddie", "ted", "ned"]),
        ("elizabeth", &["liz", "lizzie", "beth", "betty", "eliza"]),
        ("james", &["jim", "jimmy", "jamie"]),
        ("jennifer", &["jen", "jenny"]),
        ("john", &["jack", "johnny"]),
        ("jonathan", &["jon"]),
        ("joseph", &["joe", "joey"]),
        ("katherine", &["kate", "katie", "kathy"]),
        ("margaret", &["maggie", "meg", "peggy"]),
        ("matthew", &["matt"]),
        ("michael", &["mike", "mick"]),
        ("nicholas", &["nick"]),
        ("patricia", &["pat", "patty", "trish"]),
        ("rebecca", &["becky"]),
        ("richard", &["rick", "rich", "dick"]),
        ("robert", &["bob", "bobby", "rob", "robbie"]),
        ("samuel", &["sam"]),
        ("stephen", &["steve"]),
        ("steven", &["steve"]),
        ("susan", &["sue", "susie"]),
        ("thomas", &["tom", "tommy"]),
        ("victoria", &["vicky", "tori"]),
        ("william", &["bill", "billy", "will", "liam"]),
    ];
    TABLE
        .iter()
        .find(|(name, _)| *name == given)
        .map_or(&[], |(_, nicknames)| nicknames)
}

/// Lowercase forms that are also ordinary words: proposed only capitalised
/// mid-sentence, where the capital marks a name.
pub(crate) fn common_word(form: &str) -> bool {
    const WORDS: &[&str] = &[
        // English given names, nicknames and surnames
        "amber",
        "april",
        "art",
        "baker",
        "banks",
        "bell",
        "best",
        "bill",
        "bishop",
        "black",
        "brown",
        "bush",
        "carter",
        "case",
        "chase",
        "chuck",
        "church",
        "cook",
        "cross",
        "dawn",
        "dick",
        "faith",
        "field",
        "fisher",
        "fox",
        "frank",
        "frost",
        "ginger",
        "grace",
        "grant",
        "green",
        "guy",
        "hazel",
        "hill",
        "holly",
        "hope",
        "hunter",
        "iris",
        "ivy",
        "jack",
        "joy",
        "june",
        "king",
        "knight",
        "lamb",
        "lane",
        "law",
        "little",
        "long",
        "love",
        "mark",
        "mason",
        "may",
        "miles",
        "noble",
        "page",
        "park",
        "pat",
        "pearl",
        "penny",
        "porter",
        "price",
        "rich",
        "rob",
        "rose",
        "ruby",
        "short",
        "smith",
        "snow",
        "stone",
        "sue",
        "summer",
        "ward",
        "white",
        "will",
        "wolf",
        "wood",
        "young",
        // Russian given names and their forms
        "ада",
        "аврора",
        "вера",
        "веры",
        "вере",
        "веру",
        "верой",
        "лада",
        "лев",
        "лиана",
        "лилия",
        "лилии",
        "лилию",
        "любовь",
        "мила",
        "мира",
        "миры",
        "мире",
        "миру",
        "надежда",
        "надежды",
        "надежде",
        "надежду",
        "надеждой",
        "роза",
        "розы",
        "розе",
        "розу",
        "розой",
        "роман",
        "романа",
        "роману",
        "романом",
        "романе",
        "слава",
        "славы",
        "славе",
        "славу",
        "славой",
        "света",
        "свете",
        "свету",
    ];
    WORDS.contains(&form)
}

/// The forms of a Russian first name by the surname approach: a fixed table
/// of case endings ("марина" → "марины", "марине", "марину", "мариной").
/// A name in another script stands for itself.
pub(crate) fn given_forms(name: &str) -> Vec<String> {
    with_endings(name, given_endings(name))
}

/// A stem, and the endings of its other forms.
type Endings<'n> = (&'n str, &'static [&'static str]);

fn with_endings(name: &str, (stem, endings): Endings<'_>) -> Vec<String> {
    let forms = endings.iter().map(|ending| format!("{stem}{ending}"));
    std::iter::once(name.to_owned()).chain(forms).collect()
}

/// Whether `word` is `name` or a form of it, without a list of them all.
fn has_ending(word: &str, name: &str, (stem, endings): Endings<'_>) -> bool {
    let ending = word.strip_prefix(stem);
    word == name || ending.is_some_and(|ending| endings.contains(&ending))
}

fn given_endings(name: &str) -> Endings<'_> {
    if !cyrillic(name) {
        return (name, &[]);
    }
    if let Some(stem) = name.strip_suffix("ия") {
        (stem, &["ии", "ию", "ией"])
    } else if let Some(stem) = name.strip_suffix('а') {
        // "и" after г, к, х and hissing consonants; "ей" for "Маришей".
        match stem.ends_with(['г', 'к', 'х', 'ж', 'ш', 'ч', 'щ']) {
            true => (stem, &["и", "е", "у", "ой", "ей"]),
            false => (stem, &["ы", "е", "у", "ой", "ей"]),
        }
    } else if let Some(stem) = name.strip_suffix('я') {
        (stem, &["и", "е", "ю", "ей"])
    } else if let Some(stem) = name.strip_suffix("ий") {
        (stem, &["ия", "ию", "ием", "ии"])
    } else if let Some(stem) = name.strip_suffix(['й', 'ь']) {
        (stem, &["я", "ю", "ем", "е"])
    } else if name.ends_with(|c: char| !"аеёиоуыэюя-".contains(c)) {
        (name, &["а", "у", "ом", "е"])
    } else {
        (name, &[])
    }
}

/// Whether the Russian `word` is `name` in some case: as a given name, a
/// patronymic, or a surname that names its own bearer. What
/// [`given_forms`], [`patronymic_forms`] and [`own_surname_forms`] list, for
/// a name of one word.
pub(crate) fn form_of(word: &str, name: &str) -> bool {
    has_ending(word, name, given_endings(name))
        || has_ending(word, name, patronymic_endings(name))
        || has_ending(word, name, own_surname_endings(name))
}

/// Whether a Russian patronymic, in any case, is a woman's; none for another
/// word.
pub(crate) fn woman_by_patronymic(word: &str) -> Option<bool> {
    patronymic_case(word)
        .filter(|_| patronymic_like(word))
        .map(|(woman, ..)| woman)
}

/// Whether `word`, after a first name, is a Russian patronymic in any case,
/// "ильич" and "кузьмич" too, which may be other words elsewhere.
pub(crate) fn patronymic_after_name(word: &str) -> bool {
    let mut endings = ["ем", "ом", "а", "у", "е"].iter();
    let base = endings
        .find_map(|end| word.strip_suffix(end))
        .unwrap_or(word);
    let short = ["ьич", "мич", "кич", "тич"];
    woman_by_patronymic(word).is_some()
        || cyrillic(word) && short.iter().any(|end| base.ends_with(end))
}

/// A Russian patronymic and its case forms ("сергеевна" → "сергеевны", …).
pub(crate) fn patronymic_forms(word: &str) -> Vec<String> {
    with_endings(word, patronymic_endings(word))
}

fn patronymic_endings(word: &str) -> Endings<'_> {
    if let Some(stem) = word.strip_suffix("на") {
        (stem, &["ны", "не", "ну", "ной"])
    } else if word.ends_with("ич") {
        (word, &["а", "у", "ем", "е"])
    } else {
        (word, &[])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Nominative,
    Genitive,
    Dative,
    Accusative,
    Instrumental,
    Prepositional,
}

/// A patronymic's gender, case and nominative ("мартыновны" → feminine,
/// genitive, "мартыновна"), or `None` for no patronymic.
fn patronymic_case(word: &str) -> Option<(bool, Case, String)> {
    for stem in ["овн", "евн", "ичн"] {
        if let Some(i) = word.rfind(stem) {
            let base = &word[..i + stem.len()];
            let case = match &word[i + stem.len()..] {
                "а" => Case::Nominative,
                "ы" => Case::Genitive,
                "е" => Case::Dative,
                "у" => Case::Accusative,
                "ой" | "ою" => Case::Instrumental,
                _ => return None,
            };
            return Some((true, case, format!("{base}а")));
        }
    }
    for stem in ["ович", "евич", "ич"] {
        if let Some(i) = word.rfind(stem) {
            let base = &word[..i + stem.len()];
            let case = match &word[i + stem.len()..] {
                "" => Case::Nominative,
                "а" => Case::Genitive,
                "у" => Case::Dative,
                "ем" => Case::Instrumental,
                "е" => Case::Prepositional,
                _ => return None,
            };
            return Some((false, case, base.to_owned()));
        }
    }
    None
}

/// One word of a Russian name back in the nominative, by a fixed table of
/// endings for its gender and case; a woman's surname that ends in a
/// consonant ("Таль-Шнейдер") does not decline.
fn decline_back(word: &str, surname: bool, feminine: bool, case: Case) -> String {
    let swap = |pairs: &[(&str, &str)]| {
        pairs.iter().find_map(|(from, to)| {
            word.strip_suffix(from)
                .filter(|stem| stem.chars().count() >= 2)
                .map(|stem| format!("{stem}{to}"))
        })
    };
    let hissing = |stem: &str| stem.ends_with(['г', 'к', 'х', 'ж', 'ш', 'ч', 'щ', 'ц']);
    let soft = |stem: &str| {
        if stem.ends_with(['а', 'е', 'и', 'о', 'у', 'ы', 'э', 'ю', 'я']) {
            format!("{stem}й")
        } else {
            format!("{stem}ь")
        }
    };
    // Beside an ending that others have too ("Берёзой"), only "-ской" counts.
    let shared = ["ской", "цкой", "скою", "цкою"]
        .iter()
        .any(|end| word.ends_with(end));
    let endings: &[&str] = match (feminine, case) {
        (_, Case::Nominative) => &[],
        (true, Case::Accusative) => &["ую", "юю"],
        (true, Case::Instrumental) if !shared => &[],
        (true, _) => &["ой", "ей", "ою", "ею"],
        (false, Case::Genitive | Case::Accusative) => &["ого", "его"],
        (false, Case::Dative) => &["ому", "ему"],
        (false, Case::Instrumental) => &["ым", "им"],
        (false, Case::Prepositional) => &["ом", "ем"],
    };
    let like_adjective = || surnames::adjective_back(word, feminine, endings).filter(|_| surname);
    const FEM_OBLIQUE: [(&str, &str); 5] = [
        ("овой", "ова"),
        ("евой", "ева"),
        ("ёвой", "ёва"),
        ("иной", "ина"),
        ("ыной", "ына"),
    ];
    let declined = match (feminine, case) {
        (_, Case::Nominative) => None,
        (true, Case::Genitive) => swap(&FEM_OBLIQUE)
            .or_else(like_adjective)
            .or_else(|| swap(&[("ии", "ия"), ("ы", "а")]))
            .or_else(|| {
                let stem = word.strip_suffix('и')?;
                Some(format!("{stem}{}", if hissing(stem) { "а" } else { "я" }))
            }),
        (true, Case::Dative | Case::Prepositional) => (swap(&FEM_OBLIQUE).or_else(like_adjective))
            .or_else(|| swap(&[("ии", "ия"), ("ье", "ья"), ("е", "а")])),
        (true, Case::Accusative) => swap(&[
            ("ову", "ова"),
            ("еву", "ева"),
            ("ёву", "ёва"),
            ("ину", "ина"),
            ("ыну", "ына"),
        ])
        .or_else(like_adjective)
        .or_else(|| swap(&[("ию", "ия"), ("у", "а"), ("ю", "я")])),
        (true, Case::Instrumental) => swap(&FEM_OBLIQUE)
            .or_else(like_adjective)
            .or_else(|| swap(&[("ией", "ия"), ("ой", "а")]))
            .or_else(|| {
                let stem = word.strip_suffix("ей")?;
                Some(format!("{stem}{}", if hissing(stem) { "а" } else { "я" }))
            }),
        (false, Case::Genitive | Case::Accusative) => (like_adjective()
            .or_else(|| swap(&[("ия", "ий")])))
        .or_else(|| word.strip_suffix('я').map(soft))
        .or_else(|| swap(&[("а", "")])),
        (false, Case::Dative) => (like_adjective().or_else(|| swap(&[("ию", "ий")])))
            .or_else(|| word.strip_suffix('ю').map(soft))
            .or_else(|| swap(&[("у", "")])),
        (false, Case::Instrumental) => swap(&[
            ("овым", "ов"),
            ("евым", "ев"),
            ("ёвым", "ёв"),
            ("иным", "ин"),
            ("ыным", "ын"),
            ("ием", "ий"),
        ])
        .or_else(like_adjective)
        .or_else(|| word.strip_suffix("ем").map(soft))
        .or_else(|| swap(&[("ом", "")])),
        (false, Case::Prepositional) => {
            like_adjective().or_else(|| swap(&[("ии", "ий"), ("е", "")]))
        }
    };
    declined.unwrap_or_else(|| word.to_owned())
}

/// A Russian full name with an inflected patronymic, back in the nominative
/// ("эльзы-руты мартыновны таль-шнейдер" → "эльза-рута мартыновна
/// таль-шнейдер"); `None` when it has no patronymic or is nominative.
pub(crate) fn nominative(words: &[String]) -> Option<Vec<String>> {
    // Where the layouts put it: first name + patronymic + surname, or
    // surname + first name + patronymic. A surname shaped like one
    // ("Якубович") stands first or last.
    let p = [1, 2].into_iter().chain(0..words.len()).find(|&i| {
        words
            .get(i)
            .is_some_and(|w| patronymic_like(w) && patronymic_case(w).is_some())
    })?;
    let (feminine, case, lemma) = patronymic_case(&words[p])?;
    (case != Case::Nominative).then(|| {
        words
            .iter()
            .enumerate()
            .map(|(i, word)| {
                if i == p {
                    lemma.clone()
                } else {
                    // Beside a patronymic in the middle, or after both names.
                    let surname = if p == 1 { i > p } else { i == 0 };
                    word.split('-')
                        .map(|part| decline_back(part, surname, feminine, case))
                        .collect::<Vec<_>>()
                        .join("-")
                }
            })
            .collect()
    })
}

/// The forms of `surname` that name its own bearer: a feminine surname's
/// masculine forms ("Павлов", "Павловым") name a relative, so they never
/// link to her, though they are still proposed.
pub(crate) fn own_surname_forms(surname: &str) -> Vec<String> {
    // With a particle: the bare surname's own forms, with it and without.
    if let Some((particles, base)) = surname.rsplit_once(' ') {
        let base = own_surname_forms(base);
        let mut forms: Vec<String> = base.iter().map(|f| format!("{particles} {f}")).collect();
        forms.extend(base);
        return forms;
    }
    let mut forms = with_endings(surname, own_surname_endings(surname));
    forms.sort_unstable();
    forms.dedup();
    forms
}

/// Of a surname of one word.
fn own_surname_endings(surname: &str) -> Endings<'_> {
    match surname_endings(surname) {
        (stem, _) if is_feminine(surname) => (stem, &["ой", "у"]),
        all => all,
    }
}

/// A wording read as one of the forms known here.
#[derive(Debug, PartialEq)]
pub(crate) enum Form {
    /// One name word, with a title before it or not.
    Word { word: String, titled: bool },
    /// First name + patronymic ("Марина Сергеевна").
    Patronymic { first: String, patronymic: String },
    /// A surname with initials before or after it ("Павловой М. С.").
    Initials {
        surname: String,
        initials: Vec<char>,
    },
    /// Two or three initials alone, as a signature ("E. N.", "Я. В."): the
    /// first name's and the patronymic's or middle name's, the surname's, or
    /// all three, in order.
    InitialsOnly(Vec<char>),
    /// A whole name in another wording than a known one: a first name and
    /// a surname, with a patronymic between them or not, in either order
    /// ("Лидией Игоревной Брюн", "Лея Аркадьевна Ли-Вельт" beside "Лея
    /// Ли-Вельт"). Two or three lowercase words.
    Whole(Vec<String>),
}

/// `wording` as forms read it: a word split by a line-end hyphen whole
/// ("Верес-\nтова") and a letter written with a combining mark one letter,
/// as NFC writes it ("Арте\u{308}ма" reads "Артёма"; #418). Spans stay the
/// source's, and identity keys keep the wording as written.
fn read_name(wording: &str) -> Cow<'_, str> {
    match crate::view::unwrapped(wording) {
        read if unicode_normalization::is_nfc(&read) => read,
        read => Cow::Owned(read.nfc().collect()),
    }
}

/// `wording` as a [`Form::Whole`]: two or three name words, no initials and
/// no title before them.
fn parse_whole(wording: &str) -> Option<Form> {
    let wording = &read_name(wording);
    let cased = name_words_cased(wording);
    let titled = wording.split_whitespace().count() != cased.len();
    let words = merge_particles(&cased);
    let name = |w: &String| {
        w.chars().filter(|c| c.is_alphabetic()).count() > 1
            && w.chars()
                .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’' | ' '))
    };
    (!titled && (2..=3).contains(&words.len()) && words.iter().all(name))
        .then_some(Form::Whole(words))
}

/// Initials in one word ("м.с", "m"), or `None` for a name word.
fn initials_of(word: &str) -> Option<Vec<char>> {
    let parts: Vec<_> = word.split('.').filter(|p| !p.is_empty()).collect();
    (!parts.is_empty() && parts.iter().all(|p| p.chars().count() == 1))
        .then(|| parts.iter().filter_map(|p| p.chars().next()).collect())
}

pub(crate) fn parse_form(wording: &str) -> Option<Form> {
    // A word split by a line-end hyphen reads whole ("Верес-\nтова"), a
    // decomposed letter as one.
    let wording = &read_name(wording);
    let titled = wording.split_whitespace().next().is_some_and(|first| {
        TITLES.contains(
            &first
                .trim_matches(|c: char| !c.is_alphabetic())
                .to_lowercase()
                .as_str(),
        )
    });
    // As written, so a lowercase particle stays apart from a given name.
    let cased = name_words_cased(wording);
    let words: Vec<String> = cased.iter().map(|w| w.to_lowercase()).collect();
    let parsed: Vec<_> = words.iter().map(|w| initials_of(w)).collect();
    let names: Vec<&String> = cased
        .iter()
        .zip(&parsed)
        .filter(|(_, i)| i.is_none())
        .map(|(w, _)| w)
        .collect();
    if names.iter().any(|w| {
        !w.chars()
            .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
    }) {
        return None;
    }
    let initials: Vec<char> = parsed.iter().flatten().flatten().copied().collect();
    // A particle is part of the surname after it ("де Лаваль").
    let names = merge_particles(&names);
    match (names.as_slice(), initials.len()) {
        ([word], 0) => Some(Form::Word {
            word: word.clone(),
            titled,
        }),
        ([first, second], 0) if !titled && patronymic_like(second) => Some(Form::Patronymic {
            first: first.clone(),
            patronymic: second.clone(),
        }),
        ([], 2..=3) => Some(Form::InitialsOnly(initials)),
        ([surname], 1..=2)
            if parsed.first().is_some_and(Option::is_none)
                || parsed.last().is_some_and(Option::is_none) =>
        {
            Some(Form::Initials {
                surname: surname.clone(),
                initials,
            })
        }
        _ => None,
    }
}

/// A patronymic in any case ("сергеевны", "андреевичу").
pub(crate) fn patronymic_like(word: &str) -> bool {
    let stems = ["овн", "евн", "ичн", "ович", "евич"];
    cyrillic(word)
        && word.char_indices().any(|(i, _)| {
            stems.iter().any(|s| {
                word[i..].starts_with(s)
                    && word[i + s.len()..].chars().count() <= 3
                    && word[..i].chars().count() >= 2
            })
        })
}

/// One person a form may stand for, with the forms of their names.
struct Person {
    owner: u64,
    surname: String,
    /// Given names in order: the first name, then a middle name or patronymic.
    given: Vec<String>,
    /// A full name: its first name, patronymic and bare initials spread
    /// too.
    full: bool,
    /// Its forms are proposed and may join it: a full name, or a surname
    /// with initials ("Penrow, J. L.", "Ivo D. Penrow"), whose surname's
    /// forms spread (#749). Any name blocks a form it fits ("Петров И.И."
    /// beside "Петрова Марина": "Петрову" is either).
    source: bool,
    /// Written with a combining mark ("Арте\u{308}м"), so the same name
    /// composed may be another identity of the same person (#418).
    decomposed: bool,
    /// A surname with initials whose surname the document also writes as
    /// an ordinary word: in lower case, or after "the" ("Суд Н. О." beside
    /// «суд», "U.S. Bank" beside "the Bank"). Its bare surname is no form
    /// of it; its initialled wordings still are (#749).
    ordinary: bool,
    surname_forms: HashSet<String>,
    own_surname_forms: HashSet<String>,
    /// The first name's forms and its nicknames' (full names only).
    first_forms: HashSet<String>,
    patronymic_forms: HashSet<String>,
}
impl Person {
    /// Whether `words` (a [`Form::Whole`]) are this person's first name and
    /// own surname, with their patronymic between them or none; a Russian
    /// name may also put the surname first ("Брюн Лидии Игоревне"). A person
    /// known without a patronymic takes any Russian one there ("Лея
    /// Аркадьевна Ли-Вельт" for "Лея Ли-Вельт"). Each word is this
    /// person's, so two people side by side ("Лидией Игоревной Ренц") are
    /// never one.
    fn named_whole(&self, words: &[String]) -> bool {
        let first = |w: &String| self.first_forms.contains(w);
        let surname = |w: &String| self.own_surname_forms.contains(w);
        let middle = |w: &String| {
            self.patronymic_forms.contains(w) || (self.given.len() == 1 && patronymic_like(w))
        };
        let russian = words.iter().all(|w| cyrillic(w));
        match words {
            [a, b] => first(a) && surname(b) || russian && surname(a) && first(b),
            [a, b, c] => {
                first(a) && middle(b) && surname(c)
                    || russian && surname(a) && first(b) && middle(c)
            }
            _ => false,
        }
    }
    /// `written`: the name came inflected and was read in the nominative.
    /// Its forms are then only the nominative and the words as written: the
    /// case table read backwards is a guess, so "Павлову Дмитрию
    /// Андреевичу" stands for "Павлов" and "Павлову", never for "Павлова",
    /// which is her nominative beside "Павлова Марина Сергеевна".
    fn new(
        owner: u64,
        surname: String,
        given: Vec<String>,
        full: bool,
        written: crate::full_names::Written,
    ) -> Self {
        if let Some((written_surname, written_given)) = written {
            let pair = |base: Option<&String>, as_written: Option<&String>| -> HashSet<String> {
                base.into_iter().chain(as_written).cloned().collect()
            };
            let mut first_forms = pair(given.first(), written_given.first());
            if let Some(first) = given.first() {
                first_forms.extend(nicknames(first).iter().map(|n| (*n).to_owned()));
            }
            let surnames = pair(Some(&surname), Some(&written_surname));
            return Self {
                owner,
                patronymic_forms: pair(given.get(1), written_given.get(1)),
                first_forms,
                own_surname_forms: surnames.clone(),
                surname_forms: surnames,
                surname,
                given,
                full,
                source: true,
                decomposed: false,
                ordinary: false,
            };
        }
        let first_forms = match given.first() {
            Some(first) if full => given_forms(first)
                .into_iter()
                .chain(nicknames(first).iter().flat_map(|n| given_forms(n)))
                .collect(),
            _ => HashSet::new(),
        };
        let patronymic_forms = match given.as_slice() {
            [_, second] if full => patronymic_forms(second).into_iter().collect(),
            _ => HashSet::new(),
        };
        // A woman's surname that ends in a consonant does not decline.
        let feminine = given.get(1).is_some_and(|p| p.ends_with("на"));
        let own_surname_forms = if feminine
            && cyrillic(&surname)
            && surname
                .chars()
                .next_back()
                .is_some_and(|c| !"аеёиоуыэюяйь".contains(c))
        {
            HashSet::from([surname.clone()])
        } else {
            own_surname_forms(&surname).into_iter().collect()
        };
        Self {
            owner,
            surname_forms: surname_forms(&surname).into_iter().collect(),
            own_surname_forms,
            surname,
            given,
            full,
            source: true,
            decomposed: false,
            ordinary: false,
            first_forms,
            patronymic_forms,
        }
    }
}

/// The people of a document that forms are matched against, and the
/// initials their names spell.
pub(crate) struct People(Vec<Person>, Vec<Spelling>, HashMap<u64, u64>);

/// The initials one known person name spells, lowercase, for bare initials
/// ("JB", "IDP"): given names then surname, the first name and surname
/// alone where there are more given names, and a Russian name also surname
/// first or as first name and patronymic, as dotted initials read
/// ([`Form::InitialsOnly`]). `full`: the given name is written out, so
/// the initials may be proposed; a surname with initials ("Y. Quill") only
/// makes them ambiguous.
struct Spelling {
    owner: u64,
    wording: String,
    spelled: Vec<Vec<char>>,
    full: bool,
}

impl Spelling {
    fn new(owner: u64, wording: &str) -> Option<Self> {
        let name = read_name(wording);
        let first = |word: &str| {
            // A surname's particles are no initials: "де Лаваль" is "Л".
            word.rsplit(' ').next().and_then(|w| w.chars().next())
        };
        let orders = |given: Vec<char>, surname: char, russian: bool| {
            let mut spelled = vec![given.iter().copied().chain([surname]).collect::<Vec<_>>()];
            if given.len() >= 2 {
                spelled.push(vec![given[0], surname]);
            }
            if russian {
                spelled.push([surname].into_iter().chain(given.iter().copied()).collect());
                if given.len() == 2 {
                    spelled.push(given.clone());
                }
            }
            spelled
        };
        if let Some((surname, given, _)) = split_full_name_inflected(&name) {
            let initials: Vec<char> = given.iter().filter_map(|g| first(g)).collect();
            return Some(Self {
                owner,
                wording: wording.to_owned(),
                spelled: orders(initials, first(&surname)?, cyrillic(&surname)),
                full: true,
            });
        }
        // A first name, middle initials and a surname: "Ivo D. Penrow".
        let words = name_words_cased(&name);
        let named = |w: &String| w.chars().filter(|c| c.is_alphabetic()).count() > 1;
        if let [given, middle @ .., surname] = words.as_slice()
            && !middle.is_empty()
            && named(given)
            && named(surname)
            && middle
                .iter()
                .all(|w| initials_of(&w.to_lowercase()).is_some())
        {
            let initials: Vec<char> = std::iter::once(given.to_lowercase())
                .chain(middle.iter().map(|w| w.to_lowercase()))
                .flat_map(|w| initials_of(&w).unwrap_or_else(|| w.chars().take(1).collect()))
                .collect();
            let surname = surname.to_lowercase();
            return Some(Self {
                owner,
                wording: wording.to_owned(),
                spelled: orders(initials, first(&surname)?, false),
                full: true,
            });
        }
        let Some(Form::Initials { surname, initials }) = parse_form(wording) else {
            return None;
        };
        Some(Self {
            owner,
            wording: wording.to_owned(),
            spelled: orders(initials, first(&surname)?, cyrillic(&surname)),
            full: false,
        })
    }
}

/// Who a form may stand for.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Candidates {
    /// Owners the form names in a matching gender and initials.
    pub(crate) link: BTreeSet<u64>,
    /// Some person has it as a form, whether or not it links.
    pub(crate) proposed: bool,
    /// The one full name it joins.
    pub(crate) target: Option<u64>,
}

/// A surname with initials, as [`Form::Initials`] reads it ("Penrow, J.
/// L.", "И. И. Иванов"), or with a first name and middle initials, the
/// surname first before a comma or last ("VALECROFT, Jorin P.", "Ivo D.
/// Penrow"): the surname and the given names, each initial a letter.
fn initialed_name(wording: &str) -> Option<(String, Vec<String>)> {
    if let Some(Form::Initials { surname, initials }) = parse_form(wording) {
        return Some((surname, initials.iter().map(char::to_string).collect()));
    }
    let cased = name_words_cased(wording);
    let initial = |w: &String| initials_of(&w.to_lowercase()).is_some();
    let named = |w: &String| {
        w.chars().filter(|c| c.is_alphabetic()).count() > 1
            && w.chars()
                .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
    };
    // The surname comes first only with a comma after it.
    let comma = crate::view::unwrapped(wording)
        .split_whitespace()
        .find(|w| {
            !TITLES.contains(
                &w.trim_matches(|c: char| !c.is_alphabetic())
                    .to_lowercase()
                    .as_str(),
            )
        })
        .is_some_and(|w| w.trim_end_matches(['»', '"', '”', '*', '_']).ends_with(','));
    let letters = |words: &[String]| -> Vec<String> {
        words
            .iter()
            .flat_map(|w| initials_of(&w.to_lowercase()).unwrap_or_default())
            .map(String::from)
            .collect()
    };
    let words = merge_particles(&cased);
    let (surname, given, middle) = match words.as_slice() {
        [surname, given, middle @ ..] if comma => (surname, given, middle),
        [given, middle @ .., surname] if !comma => (surname, given, middle),
        _ => return None,
    };
    (!middle.is_empty()
        && named(given)
        && named(&surname.replace(' ', ""))
        && middle.iter().all(initial))
    .then(|| {
        let given = std::iter::once(given.clone()).chain(letters(middle));
        (surname.clone(), given.collect())
    })
}

impl People {
    /// `(owner, wording)` of every known person name: a full name, or a
    /// surname with initials ([`initialed_name`]), whose surname's forms
    /// join it as a full name's do (#749). Two wordings of one surname and
    /// the same initials ("Penrow, J. L.", "J. L. Penrow") are one person.
    pub(crate) fn new<'a>(names: impl IntoIterator<Item = (u64, &'a str)>) -> Self {
        let mut people: Vec<Person> = Vec::new();
        let mut spellings = Vec::new();
        for (owner, wording) in names {
            spellings.extend(Spelling::new(owner, wording));
            if let Some((surname, given, written)) = split_full_name_inflected(&read_name(wording))
            {
                let mut person = Person::new(owner, surname, given, true, written);
                person.decomposed = !unicode_normalization::is_nfc(wording);
                people.push(person);
            } else if let Some((surname, given)) = initialed_name(&read_name(wording)) {
                // Written as initials, each with its period: "C1 Penrow"
                // (a party code) and "P Ossian" only block.
                let initials = given.iter().filter(|g| g.chars().count() == 1).count();
                let source =
                    !wording.contains(char::is_numeric) && wording.matches('.').count() >= initials;
                if !source && !matches!(parse_form(wording), Some(Form::Initials { .. })) {
                    continue;
                }
                let letters = |given: &[String]| -> Vec<Option<char>> {
                    given.iter().map(|g| g.chars().next()).collect()
                };
                let owner = people
                    .iter()
                    .find(|p| {
                        !p.full && p.surname == surname && letters(&p.given) == letters(&given)
                    })
                    .map_or(owner, |p| p.owner);
                let mut person = Person::new(owner, surname, given, false, None);
                person.source = source;
                people.push(person);
            }
        }
        Self(people, spellings, HashMap::new())
    }
    /// These people as `source` reads them: a surname with initials whose
    /// surname is also an ordinary word there, or an institution's
    /// ([`INSTITUTIONS`]), spreads no bare surname ([`Person::ordinary`]).
    pub(crate) fn reading(mut self, source: &str) -> Self {
        let initialled = |p: &Person| p.source && !p.full;
        if !self.0.iter().any(initialled) {
            return self;
        }
        let forms: HashSet<&str> = (self.0.iter().filter(|p| initialled(p)))
            .flat_map(|p| p.surname_forms.iter().map(String::as_str))
            .collect();
        let mut ordinary: HashSet<String> = HashSet::new();
        let mut after_the = false;
        for word in TOKEN.find_iter(source).map(|m| m.as_str()) {
            let lower = word.to_lowercase();
            if forms.contains(lower.as_str()) && (after_the || lower == word) {
                ordinary.insert(lower.clone());
            }
            after_the = lower == "the";
        }
        for person in &mut self.0 {
            person.ordinary = initialled(person)
                && (person.surname_forms.iter().any(|f| ordinary.contains(f))
                    || INSTITUTIONS.contains(&person.surname.as_str()));
        }
        self
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty() && self.1.is_empty()
    }
    pub(crate) fn candidates(&self, form: &Form) -> Candidates {
        let mut found = Candidates::default();
        // Bare initials are a full name's only: a surname with initials
        // ("Y. Quill") blocks them, but never proposes them (#387).
        let initials_only = matches!(form, Form::InitialsOnly(_));
        // A bare surname that is an ordinary word too: no form of a name
        // with initials (#749).
        let word = matches!(form, Form::Word { .. });
        let joins = |p: &Person| p.source && (p.full || !initials_only && !(word && p.ordinary));
        // Names with initials that this form rewords: theirs when no one
        // else's ("J. L. Penrow" of "Penrow, J. L.").
        let mut rewords = BTreeSet::new();
        for person in &self.0 {
            // A name with initials does not block its own form.
            if let Form::Initials { surname, initials } = form
                && !person.full
                && person.surname == *surname
                && person
                    .given
                    .iter()
                    .map(|g| g.chars().next())
                    .eq(initials.iter().map(|c| Some(*c)))
            {
                if person.source {
                    rewords.insert(person.owner);
                }
                continue;
            }
            let (links, proposes) = match form {
                Form::Word { word, titled } => {
                    // "Le" of "Le Bihan" is none.
                    let first = !titled
                        && !stands_for_nobody(word, true)
                        && person.first_forms.contains(word);
                    (
                        first || person.own_surname_forms.contains(word),
                        first || person.surname_forms.contains(word),
                    )
                }
                Form::Patronymic { first, patronymic } => {
                    let both = person.first_forms.contains(first)
                        && person.patronymic_forms.contains(patronymic);
                    (both, both)
                }
                Form::Initials { surname, initials } => {
                    let named = person.surname_forms.contains(surname);
                    // Every initial matches, in order; one that matches a
                    // different given name breaks the link.
                    let matching = initials.len() <= person.given.len()
                        && initials
                            .iter()
                            .zip(&person.given)
                            .all(|(i, name)| name.starts_with(*i));
                    (
                        matching && person.own_surname_forms.contains(surname),
                        named,
                    )
                }
                Form::Whole(words) => {
                    let whole = person.named_whole(words);
                    (whole, whole)
                }
                Form::InitialsOnly(initials) => {
                    let first = |name: &String| name.chars().next();
                    let given: Vec<_> = person.given.iter().map(first).collect();
                    let surname = first(&person.surname);
                    let spelled: Vec<_> = initials.iter().map(|c| Some(*c)).collect();
                    // A name with initials ("Y. Quill") matches too, so it
                    // blocks a link, though it never becomes a target here.
                    let matching = match spelled.as_slice() {
                        [a, b] => {
                            given.len() >= 2 && [given[0], given[1]] == [*a, *b]
                                || given.first() == Some(a) && surname == *b
                        }
                        // A Russian name also surname first: «Ф. Я. В.» (#387).
                        [a, b, c] => {
                            given.len() >= 2
                                && ([given[0], given[1], surname] == [*a, *b, *c]
                                    || cyrillic(&person.surname)
                                        && [surname, given[0], given[1]] == [*a, *b, *c])
                        }
                        _ => false,
                    };
                    (matching, matching)
                }
            };
            if links {
                found.link.insert(person.owner);
            }
            found.proposed |= joins(person) && (proposes || links);
        }
        if found.link.is_empty() && !rewords.is_empty() {
            found.link = rewords;
            found.proposed = true;
        }
        // Bare initials join a full name only (#387).
        found.target = self.one_target(&found.link, joins);
        found
    }
    /// The name a form linking `link` joins, of those `joins` lets it: its
    /// one owner's, or,
    /// when every owner is one full name that only its letters' writing
    /// told apart (detected with decomposed letters and composed: two
    /// identities, one name; #418), the first of them. Namesakes written
    /// alike stay apart.
    fn one_target(&self, link: &BTreeSet<u64>, joins: impl Fn(&Person) -> bool) -> Option<u64> {
        let joins = &joins;
        let named = |owner: u64| self.0.iter().filter(move |p| p.owner == owner && joins(p));
        // Names merged into one are one: the name they show as, when it is
        // one of them.
        let shown = |owner: &u64| self.2.get(owner).copied().unwrap_or(*owner);
        let shows: BTreeSet<u64> = link.iter().map(shown).collect();
        if link.len() > 1
            && let [group] = shows.iter().copied().collect::<Vec<_>>()[..]
        {
            return (link.get(&group).into_iter().chain(link))
                .copied()
                .find(|owner| named(*owner).next().is_some());
        }
        let mut owners = link.iter().copied();
        let first = owners.next()?;
        let rest: Vec<u64> = owners.collect();
        named(first)
            .any(|person| {
                let same = |p: &Person| p.surname == person.surname && p.given == person.given;
                rest.is_empty()
                    || rest.iter().all(|&other| named(other).any(same))
                        && link
                            .iter()
                            .any(|&owner| named(owner).any(|p| same(p) && p.decomposed))
            })
            .then_some(first)
    }
    /// Who bare initials ("jb", lowercase) may stand for: every person
    /// whose name spells them. Proposed when a written-out name spells
    /// them; joined to the one candidate when it is a full name.
    pub(crate) fn spelled(&self, initials: &[char]) -> Candidates {
        let mut found = Candidates::default();
        for spelling in &self.1 {
            if spelling.spelled.iter().any(|s| s.as_slice() == initials) {
                found.link.insert(spelling.owner);
                found.proposed |= spelling.full;
            }
        }
        found.target = self.one_target(&found.link, |p| p.source && p.full);
        found
    }
    /// The written-out names that spell bare initials ("jb", lowercase).
    fn spellers(&self, initials: &[char]) -> Vec<&str> {
        self.1
            .iter()
            .filter(|s| s.full && s.spelled.iter().any(|s| s.as_slice() == initials))
            .map(|s| s.wording.as_str())
            .collect()
    }
}

/// A name word in the source. A combining mark belongs to its letter
/// ("Арте\u{308}ма"); forms read the word composed ([`read_name`]).
static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"\p{L}[\p{L}\p{M}]*(?:['’-]\p{Lu}[\p{L}\p{M}]*)*").expect("name token")
});

/// Whether the text before `start` on its line ends a sentence: a line
/// start, a list marker, a table cell or sentence punctuation.
/// A courtesy title before a surname, in any case; lowercase "miss" is the
/// verb ("a near miss").
pub(crate) fn is_title(word: &str) -> bool {
    word != "miss" && TITLES.contains(&word.to_lowercase().as_str())
}

/// Whether `marker` numbers a paragraph: "4.", "4.1", "(a)" and "a)". A bare
/// "4" may be a part of what follows: "4 Grant Road".
fn paragraph_number(marker: &str) -> bool {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let level = marker.strip_suffix('.').unwrap_or(marker);
    let bracketed = marker.strip_suffix(')').is_some_and(|n| {
        let n = n.strip_prefix('(').unwrap_or(n);
        let mut letters = n.chars();
        digits(n) || letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
    });
    bracketed
        || level.contains('.') && level.split('.').all(digits)
        || digits(level) && marker != level
}

pub(crate) fn sentence_start(source: &str, start: usize) -> bool {
    let line = &source[source[..start].rfind('\n').map_or(0, |i| i + 1)..start];
    let before = line.trim_end_matches(|c: char| c.is_whitespace() || "*_\"'«“„‘([".contains(c));
    // "Mr. Hill": a title's period ends no sentence.
    let titled = before.strip_suffix('.').is_some_and(|b| {
        let word = b
            .rsplit(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or_default();
        is_title(word)
    });
    if titled {
        return false;
    }
    let marker = before.trim_start();
    marker.is_empty()
        || matches!(marker, "-" | "+" | ">")
        || marker.trim_start_matches('#').is_empty()
        || paragraph_number(marker)
        || before.ends_with(['.', '!', '?', '…', '|'])
}

/// Whether `range` touches `_`, `/`, `@` or `\\`: part of an identifier, a
/// path or an address ("x.invalid/Alice_Morgan").
pub(crate) fn glued(source: &str, range: &Range<usize>) -> bool {
    glue(source, range) != (false, false)
}
/// [`glued`], at its start and at its end.
pub(crate) fn glue(source: &str, range: &Range<usize>) -> (bool, bool) {
    let glue = |c: Option<char>| c.is_some_and(|c| "_/@\\".contains(c));
    (
        glue(source[..range.start].chars().next_back()),
        glue(source[range.end..].chars().next()),
    )
}

/// Lowercase nouns that name an institution or an office, which a model's
/// surname with initials may be ("Суд Н. О.", "U.S. Bank", "J. P. State")
/// while the bare word names the institution: their bare forms are no
/// form of it (#749). mdoc-pii has no rule pack, so the list
/// lives here; a document that writes the word in lower case or after
/// "the" says the same of any word ([`People::reading`]).
#[rustfmt::skip]
const INSTITUTIONS: &[&str] = &[
    "суд", "банк", "государство", "прокуратура", "администрация", "министерство",
    "court", "bank", "state", "crown", "judge", "times", "council", "city", "county",
    "government", "ministry", "treasury",
];

/// Upper-case words of two or three letters that are abbreviations, never a
/// person's initials, though a name's letters may spell them: US state and
/// territory codes, countries, legal forms, post-nominals and titles, court
/// and agency abbreviations, letter and document marks, currencies, and
/// their Russian counterparts. mdoc-pii has no rule pack, so the
/// list lives here; a word missing from it is still held back by the
/// position [`bare_initials_at`] asks of all bare initials.
#[rustfmt::skip]
const ABBREVIATIONS: &[&str] = &[
    // US states, DC and territories.
    "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "FL", "GA", "HI", "ID", "IL", "IN", "IA",
    "KS", "KY", "LA", "ME", "MD", "MA", "MI", "MN", "MS", "MO", "MT", "NE", "NV", "NH", "NJ",
    "NM", "NY", "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD", "TN", "TX", "UT", "VT",
    "VA", "WA", "WV", "WI", "WY", "DC", "PR", "GU", "VI", "AS", "MP",
    // Countries and unions.
    "US", "USA", "UK", "GB", "EU", "UN", "UAE", "NZ", "AU", "RF",
    // Legal forms.
    "LLC", "LLP", "LP", "LTD", "INC", "PLC", "PC", "NA", "AG", "SA", "SE", "BV", "SPA",
    // Post-nominals, titles and roles.
    "KC", "QC", "JP", "MBE", "OBE", "CBE", "KBE", "ESQ", "PHD", "DDS", "RN", "CPA", "CEO",
    "CFO", "COO", "CTO", "CIO", "VP", "SVP", "EVP", "GC", "LJ", "LJJ", "MR", "JJ", "DJ", "HHJ",
    "SJ", "CJ", "MRS", "DR", "MX", "HON",
    // Courts, agencies and law reports.
    "IRS", "FBI", "CIA", "SEC", "DOJ", "DOL", "EPA", "FDA", "FTC", "FCC", "DOT", "DHS", "NHS",
    "CPS", "QB", "KB", "CH", "CL", "AC", "WLR", "ALL", "ER", "UKSC", "SCT", "CIR", "APP",
    // Letter, document and date marks.
    "RE", "CC", "BCC", "FYI", "NB", "PS", "PPS", "TBD", "TBA", "OK", "AKA", "FKA", "DBA", "NDA",
    "SOW", "MOU", "LOI", "PO", "POA", "ATM", "PIN", "API", "URL", "PDF", "DOC", "FAQ", "ISO",
    "AM", "PM", "AD", "BC", "CE", "BCE", "DOB", "SSN", "EIN", "TIN", "VAT", "GST", "HR", "IT",
    "TV", "IP", "GDP", "CPI", "NO", "TEL", "FAX", "REF", "ENC", "ATTN", "VS", "ET",
    // Currencies.
    "USD", "EUR", "GBP", "RUB", "CAD", "AUD", "JPY", "CHF", "CNY",
    // Russian.
    "РФ", "ООО", "ОАО", "ЗАО", "ПАО", "АО", "НКО", "АНО", "ИП", "ИНН", "КПП", "БИК", "МВД",
    "ФНС", "ФСБ", "ГК", "УК", "ТК", "НК", "ЖК", "СК", "АПК", "ГПК", "ВС", "КС", "ЕС", "США",
    "ДТП", "ЧП", "МО", "ГУ", "СО", "ОВД", "ФЗ", "ПФР", "ФСС", "ЦБ", "РТ", "РБ", "КБК", "НДС",
    "ТН", "ТТН", "АЗС", "ЭДО", "ЭЦП", "ЭП", "КЭП", "НЭП", "ПЭП", "ИО", "СНТ", "ТСЖ", "ЖСК",
    "ГСК", "ФИО", "ПО", "ОКС",
];

/// A whole word of two or three capital letters, undotted ("JB", "IDP",
/// "ЯВР"), as lowercase initials: an abbreviation ([`ABBREVIATIONS`]) or a
/// Roman numeral made of I, V and X ("II", "XIV") is none.
pub(crate) fn bare_initials(word: &str) -> Option<Vec<char>> {
    let letters: Vec<char> = word.chars().collect();
    ((2..=3).contains(&letters.len())
        && letters.iter().all(|c| c.is_uppercase())
        && !letters.iter().all(|c| matches!(c, 'I' | 'V' | 'X'))
        && !ABBREVIATIONS.contains(&word))
    .then(|| letters.iter().flat_map(|c| c.to_lowercase()).collect())
}

/// Whether `range` of `source` holds bare initials on their own
/// ([`bare_initials`]): a whole word of two or three capitals, undotted,
/// that is no abbreviation or Roman numeral, not glued into an identifier
/// ([`initials_glued`]: "JB-104", "ЯВР.pdf"). Where they stand, and which
/// other abbreviations rule them out there, is the caller's to judge: the
/// detector reads them after a person's role («потерпевший КЛМ», #491).
pub fn lone_initials(source: &str, range: &Range<usize>) -> bool {
    source.get(range.clone()).is_some_and(|word| {
        let whole = !source[..range.start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            && !source[range.end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
        whole && bare_initials(word).is_some() && !initials_glued(source, range)
    })
}

/// Whether bare initials at `range` end a letter's reference line: a
/// slash and the typist's initials in lower case, which end the line
/// ("IDP/ms"). Only the signer's initials are a name; the typist's stay
/// unmarked, as GUIDE has no case for them (#387). "GP/LP" and "KYC/AML"
/// are no reference line.
pub(crate) fn reference_initials(source: &str, range: &Range<usize>) -> bool {
    let Some(rest) = source[range.end..].strip_prefix('/') else {
        return false;
    };
    let typist = rest.chars().take_while(char::is_ascii_lowercase).count();
    let line_end = rest[typist..].split('\n').next().unwrap_or_default();
    bare_initials(&source[range.clone()]).is_some()
        && (1..=3).contains(&typist)
        && line_end.chars().all(|c| c == ' ' || c == '\t' || c == '\r')
        && !source[..range.start]
            .chars()
            .next_back()
            .is_some_and(|c| "_/@\\".contains(c) || c.is_alphanumeric())
}

/// Whether bare initials at `range` are glued into an identifier: a path,
/// an address or a reference ([`glued`]) unless a reference line's
/// ([`reference_initials`]), or a hyphen or period with a letter or digit
/// beyond it ("JB-104", "JB.pdf", "2-EH"). A sentence's period ("EH.")
/// is none.
pub(crate) fn initials_glued(source: &str, range: &Range<usize>) -> bool {
    let mut after = source[range.end..].chars();
    let mut before = source[..range.start].chars().rev();
    let joined = |mark: Option<char>, next: Option<char>| {
        mark.is_some_and(|c| c == '-' || c == '.') && next.is_some_and(char::is_alphanumeric)
    };
    glued(source, range) && !reference_initials(source, range)
        || joined(after.next(), after.next())
        || joined(before.next(), before.next())
}

/// The text of `range`'s line before and after it.
fn line_around<'a>(source: &'a str, range: &Range<usize>) -> (&'a str, &'a str) {
    let line_start = source[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |i| range.end + i);
    (
        &source[line_start..range.start],
        &source[range.end..line_end],
    )
}

/// Whether `range` is one of a run of capital words ("SEE JB REPORT"), as
/// an all-caps heading or an abbreviation's expansion writes them: no
/// initials there.
fn in_capitals(source: &str, range: &Range<usize>) -> bool {
    let (before, after) = line_around(source, range);
    let capital_word = |word: Option<&str>| {
        word.is_some_and(|w| {
            let w = w.trim_matches(|c: char| !c.is_alphanumeric());
            w.chars().count() > 1 && w.chars().all(char::is_uppercase)
        })
    };
    capital_word(
        before
            .strip_suffix(' ')
            .and_then(|b| b.split(' ').next_back()),
    ) || capital_word(after.strip_prefix(' ').and_then(|a| a.split(' ').next()))
}

/// Table headers, as [`header_name`](crate::view::header_name) writes them
/// without a final period, that make a column one of people's initials:
/// "Lead", "Initials", "Подпись", "Исп.".
const INITIALS_HEADERS: &[&str] = &[
    "lead",
    "leads",
    "lead instructor",
    "instructor",
    "instructors",
    "teacher",
    "tutor",
    "trainer",
    "by",
    "initials",
    "signed",
    "signed by",
    "signature",
    "approved by",
    "checked by",
    "reviewed by",
    "prepared by",
    "reviewer",
    "author",
    "owner",
    "assignee",
    "responsible",
    "who",
    "подпись",
    "подписи",
    "исполнитель",
    "исполнители",
    "исп",
    "преподаватель",
    "ответственный",
    "отв",
    "инициалы",
    "проверил",
    "утвердил",
    "согласовал",
    "составил",
    "автор",
    "кто",
];

/// Table cells of bare initials that a column places as a person's: under
/// a header of [`INITIALS_HEADERS`], or where every other cell of the
/// column is a known name's initials too ("| JB |" over "| EH |"). A
/// "Country" column's "FR" beside "DE" is not (#387).
fn initials_cells(source: &str, people: &People) -> Vec<Range<usize>> {
    use crate::view::{cells, header_name, tables};
    let known = |text: &str| bare_initials(text).is_some_and(|i| people.spelled(&i).proposed);
    let mut out = Vec::new();
    for table in tables(source) {
        let (_, header) = table.header;
        let rows: Vec<Vec<Range<usize>>> = table
            .rows
            .iter()
            .map(|&(start, line)| {
                cells(line)
                    .into_iter()
                    .map(|cell| {
                        let text = &line[cell.clone()];
                        let lead = text.len() - text.trim_start().len();
                        // A blank cell ("|   |") trims to nothing at its lead,
                        // not to a range that ends before it starts.
                        let end = text.trim_end().len().max(lead);
                        start + cell.start + lead..start + cell.start + end
                    })
                    .collect()
            })
            .collect();
        for (column, title) in table.columns.iter().enumerate() {
            let title = header_name(&header[title.clone()]);
            let labelled = INITIALS_HEADERS.contains(&title.trim_end_matches('.'));
            let column: Vec<&Range<usize>> =
                rows.iter().filter_map(|row| row.get(column)).collect();
            for cell in &column {
                if !known(&source[(*cell).clone()]) {
                    continue;
                }
                let others: Vec<&str> = column
                    .iter()
                    .filter(|other| other != &cell)
                    .map(|other| &source[(*other).clone()])
                    .filter(|text| !matches!(*text, "" | "-" | "–" | "—"))
                    .collect();
                if labelled || !others.is_empty() && others.iter().all(|text| known(text)) {
                    out.push((*cell).clone());
                }
            }
        }
    }
    out
}

/// Whether bare initials at `range` stand where a person's initials do
/// and an abbreviation seldom does: a cell [`initials_cells`] places, a
/// reference line ([`reference_initials`]), a line of their own right after
/// a signature block that names the person, or after an "initials" label.
fn bare_initials_at(
    source: &str,
    range: &Range<usize>,
    people: &People,
    cells: &[Range<usize>],
) -> bool {
    let (before, after) = line_around(source, range);
    let alone = before
        .chars()
        .all(|c| c.is_whitespace() || "*_>".contains(c))
        && after.chars().all(|c| c.is_whitespace() || "*_".contains(c));
    // The block before: up to four lines, back to a blank one.
    let block: Vec<&str> = source[..range.start - before.len()]
        .lines()
        .rev()
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| !line.trim().is_empty())
        .take(4)
        .collect();
    let signed = bare_initials(&source[range.clone()]).is_some_and(|initials| {
        let names = people.spellers(&initials);
        block
            .iter()
            .any(|line| names.iter().any(|name| line.contains(name)))
    });
    let label = before
        .trim_end()
        .trim_end_matches(':')
        .trim_end()
        .to_lowercase();
    let labelled = ["initials", "инициалы"]
        .iter()
        .any(|word| label.ends_with(word));
    cells.contains(range) || reference_initials(source, range) || alone && signed || labelled
}

/// Whether `range` can be proposed: plain text outside protected syntax and
/// existing mentions, whole words, and not glued to `_`, `/`, `@` or `\`,
/// where it is part of an identifier, a path or an address
/// ("x.invalid/Alice_Morgan").
fn usable_span(
    source: &str,
    range: &Range<usize>,
    protected: &[Range<usize>],
    covered: &[Range<usize>],
) -> bool {
    let text = &source[range.clone()];
    // A line break only where a line-end hyphen splits a word in it.
    !glued(source, range)
        && safe_span(&crate::view::unwrapped(text))
        && !intersects(protected, range)
        && !intersects(covered, range)
        && exact_boundary(source, range, text)
}

/// Spans of forms in `source`, outside `covered` and protected syntax, with
/// whether each is an ordinary word too. Longer forms win at each place. A
/// whole name may take in parts of `covered` that are outside `fixed` and
/// lie inside it: a model's "Брюн" in "Лидией Игоревной Брюн" (#391). Both
/// are sorted and merged, `fixed` within `covered`.
fn find_forms(
    source: &str,
    people: &People,
    covered: &[Range<usize>],
    fixed: &[Range<usize>],
) -> Vec<(Range<usize>, bool, bool)> {
    find_forms_with(source, people, covered, fixed, false)
}

/// [`find_forms`], and with `bare` bare initials too: a whole word of two
/// or three capitals that spells a known name's initials ("JB" of "Jorin
/// Brindle", "IDP" of "Ivo D. Penrow"; [`People::spelled`]) and is no
/// abbreviation ([`bare_initials`]). Codes and acronyms spell names too
/// ("CPR", "KYC", "WL"), so initials count only where they stand
/// ([`bare_initials_at`]: a column of initials, a reference line, a line
/// of their own after the person's signature, an "initials" label), and
/// never glued into a code ([`initials_glued`]). Elsewhere a token is a
/// person only as a repeat of the same wording found so, the same
/// person's: one person's initials never make another's. A reference
/// line's typist ("IDP/ms") stays outside the span.
fn find_forms_with(
    source: &str,
    people: &People,
    covered: &[Range<usize>],
    fixed: &[Range<usize>],
    bare: bool,
) -> Vec<(Range<usize>, bool, bool)> {
    let protected = protected_syntax(source);
    // A word split by a line-end hyphen is one token, as the view reads it:
    // "Верес-\nтова Дарья Ильинична" is a whole name (#388).
    let mut tokens: Vec<Range<usize>> = Vec::new();
    for found in TOKEN.find_iter(source) {
        match tokens.last_mut() {
            Some(last)
                if crate::view::line_end_hyphen(&source[last.end..])
                    .is_some_and(|len| last.end + len == found.start()) =>
            {
                last.end = found.end();
            }
            _ => tokens.push(found.range()),
        }
    }
    let capital = |k: usize| {
        tokens.get(k).is_some_and(|r| {
            source[r.clone()]
                .chars()
                .next()
                .is_some_and(char::is_uppercase)
        })
    };
    let blank = |from: usize, to: usize| {
        from <= to && source[from..to].chars().all(|c| c == ' ' || c == '\t')
    };
    // A surname's particle, as read: "v-\nan der Berg" has "van".
    let particle = |t: &Range<usize>| is_particle(&crate::view::unwrapped(&source[t.clone()]));
    // An initial: one capital letter and its period.
    // Letters as forms read them: a letter and its combining marks are one.
    let letters = |k: usize| read_name(&source[tokens[k].clone()]).chars().count();
    let initial =
        |k: usize| capital(k) && letters(k) == 1 && source[tokens[k].end..].starts_with('.');
    // A name word: a capital and more letters.
    let word = |k: usize| capital(k) && letters(k) > 1;
    // Bare initials of a known name where initials stand; their repeats
    // elsewhere are the same wording's mentions, the same person's.
    let cells = if bare {
        initials_cells(source, people)
    } else {
        Vec::new()
    };
    let spelled: Vec<usize> = if bare {
        tokens
            .iter()
            .enumerate()
            .filter(|(_, range)| {
                let text = &source[(*range).clone()];
                bare_initials(text).is_some_and(|initials| people.spelled(&initials).proposed)
                    && !initials_glued(source, range)
                    && safe_span(text)
                    && !intersects(&protected, range)
                    && !intersects(covered, range)
                    && exact_boundary(source, range, text)
                    && !in_capitals(source, range)
                    && bare_initials_at(source, range, people, &cells)
            })
            .map(|(k, _)| k)
            .collect()
    } else {
        Vec::new()
    };
    let mut found = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let start = tokens[i].start;
        if spelled.contains(&i) {
            found.push((tokens[i].clone(), false, false));
            i += 1;
            continue;
        }
        // Candidate spans at `i`, longest first, each with the token after it.
        // `true`: a surname after a title, which stays outside the span.
        let mut tries: Vec<(Range<usize>, usize, bool)> = Vec::new();
        if initial(i) {
            // Initials before the surname: "М. С. Павлова", "M. Bennett".
            let last = if initial(i + 1) && blank(tokens[i].end + 1, tokens[i + 1].start) {
                i + 1
            } else {
                i
            };
            // The surname may carry particles: "Г. Я. де Лаваль".
            let mut surname = last + 1;
            while surname < last + 3
                && tokens.get(surname).is_some_and(particle)
                && tokens.get(surname + 1).is_some_and(|next| {
                    tokens[surname].end < next.start && blank(tokens[surname].end, next.start)
                })
            {
                surname += 1;
            }
            if word(surname) && blank(tokens[last].end + 1, tokens[last + 1].start) {
                tries.push((start..tokens[surname].end, surname + 1, false));
            }
            // Initials alone, as a signature: "E. N.", "Я. В.". The whole
            // run or nothing: "J. S. X." is not "J. S." with a stray "X.".
            let mut run = i;
            while run < i + 3
                && initial(run + 1)
                && blank(tokens[run].end + 1, tokens[run + 1].start)
            {
                run += 1;
            }
            // Right after a name word they are that name's initials
            // ("Ветлин Н. О."), not a signature of their own.
            let after_name = i > 0
                && word(i - 1)
                && blank(tokens[i - 1].end, start)
                && (intersects(covered, &tokens[i - 1])
                    || parse_form(&source[tokens[i - 1].clone()])
                        .is_some_and(|form| people.candidates(&form).proposed));
            if (1..=2).contains(&(run - i)) && !after_name {
                tries.push((start..tokens[run].end + 1, run + 1, false));
            }
        } else {
            // A surname with its particles: "де Лаваль", "van der Berg".
            let mut last = i;
            while last < i + 2
                && particle(&tokens[last])
                && tokens.get(last + 1).is_some_and(|next| {
                    tokens[last].end < next.start && blank(tokens[last].end, next.start)
                })
            {
                last += 1;
            }
            if last > i && word(last) {
                // With initials after it first: "де Лаваль Г. Я.".
                if initial(last + 1)
                    && tokens[last].end < tokens[last + 1].start
                    && blank(tokens[last].end, tokens[last + 1].start)
                {
                    if initial(last + 2) && blank(tokens[last + 1].end + 1, tokens[last + 2].start)
                    {
                        tries.push((start..tokens[last + 2].end + 1, last + 3, false));
                    }
                    tries.push((start..tokens[last + 1].end + 1, last + 2, false));
                }
                tries.push((start..tokens[last].end, last + 1, false));
            }
            // As read, so a title split over lines stays a title.
            let title = crate::view::unwrapped(&source[tokens[i].clone()]);
            // Lowercase "miss" is the verb.
            let titled = is_title(&title);
            // A whole name, before its parts: "Лидией Игоревной Брюн", not
            // "Лидией Игоревной" and "Брюн" (#391).
            // The surname may carry particles: "Генриетта Яновна де Лаваль".
            let spaced = |k: usize| {
                tokens.get(k + 1).is_some_and(|next| {
                    tokens[k].end < next.start && blank(tokens[k].end, next.start)
                })
            };
            let surname_from = |k: usize| {
                let mut last = k;
                while last < k + 2 && tokens.get(last).is_some_and(particle) && spaced(last) {
                    last += 1;
                }
                word(last).then_some(last)
            };
            if word(i)
                && spaced(i)
                && let Some(second) = surname_from(i + 1)
            {
                if second == i + 1
                    && spaced(i + 1)
                    && let Some(third) = surname_from(i + 2)
                {
                    tries.push((start..tokens[third].end, third + 1, false));
                }
                // "Генриетта де Лаваль"; two plain words are tried below.
                if second > i + 1 {
                    tries.push((start..tokens[second].end, second + 1, false));
                }
            }
            // Initials after it: "Павловой М. С.", "Павлова М.С.".
            if word(i)
                && initial(i + 1)
                && tokens[i].end < tokens[i + 1].start
                && blank(tokens[i].end, tokens[i + 1].start)
            {
                if initial(i + 2) && blank(tokens[i + 1].end + 1, tokens[i + 2].start) {
                    tries.push((start..tokens[i + 2].end + 1, i + 3, false));
                }
                tries.push((start..tokens[i + 1].end + 1, i + 2, false));
            }
            // After a comma: "Penrow, J. K.", so it is no bare "Penrow" of
            // "Penrow, J. L." (#749).
            if word(i)
                && initial(i + 1)
                && source[tokens[i].end..].starts_with(',')
                && tokens[i].end + 1 < tokens[i + 1].start
                && blank(tokens[i].end + 1, tokens[i + 1].start)
            {
                if initial(i + 2) && blank(tokens[i + 1].end + 1, tokens[i + 2].start) {
                    tries.push((start..tokens[i + 2].end + 1, i + 3, false));
                }
                tries.push((start..tokens[i + 1].end + 1, i + 2, false));
            }
            // A title in any case and a surname ("Ms Raman", "dr. Raman"):
            // the surname alone, the title outside the span as the guide
            // keeps it; or first name + patronymic.
            if (titled || word(i)) && word(i + 1) {
                let gap =
                    tokens[i].end + usize::from(titled && source[tokens[i].end..].starts_with('.'));
                if gap < tokens[i + 1].start && blank(gap, tokens[i + 1].start) {
                    if titled {
                        tries.push((tokens[i + 1].clone(), i + 2, true));
                    } else {
                        tries.push((start..tokens[i + 1].end, i + 2, false));
                    }
                }
            }
            if word(i) {
                tries.push((tokens[i].clone(), i + 1, false));
            }
        }
        let accepted = tries.into_iter().find_map(|(range, next, after_title)| {
            let text = &source[range.clone()];
            // After a title the word is a surname, never a first name.
            let form = match parse_form(text).or_else(|| parse_whole(text))? {
                Form::Word { word, .. } if after_title => Form::Word { word, titled: true },
                _ if after_title => return None,
                form => form,
            };
            let usable = if matches!(form, Form::Whole(_)) {
                usable_span(source, &range, &protected, fixed)
                    && covered
                        .iter()
                        .filter(|c| c.start < range.end && range.start < c.end)
                        .all(|c| range.start <= c.start && c.end <= range.end)
                    && people.candidates(&form).proposed
                    // The wording is proposed wherever it appears: never
                    // across what stays as it is, such as a kept "Брюн".
                    && source.match_indices(text).all(|(at, _)| {
                        let found = at..at + text.len();
                        fixed.iter().all(|f| {
                            *f == found || f.end <= found.start || found.end <= f.start
                        })
                    })
            } else {
                usable_span(source, &range, &protected, covered)
                    && people.candidates(&form).proposed
            };
            let common = matches!(&form, Form::Word { word, .. } if common_word(word));
            (usable && !(common && !after_title && sentence_start(source, range.start)))
                .then_some((range, common, next, after_title))
        });
        match accepted {
            Some((range, common, next, after_title)) => {
                found.push((range, common, after_title));
                i = next;
            }
            None => i += 1,
        }
    }
    found
}

/// [`sentence_start`], which looks at the whole line before `start`, where
/// that is as long as a paragraph: only its end and a list's marker count.
pub(crate) fn sentence_start_near(text: &str, start: usize) -> bool {
    let from = text.floor_char_boundary(start.saturating_sub(256));
    sentence_start(&text[from..], start - from)
}

/// Spans of the forms of full person names `names` in `source`, found as
/// for a name in the document: the user's Always list proposes
/// a listed person's forms where the full name never appears, so no
/// identity carries a form's context. A form that is also an ordinary word
/// ("Hill") is left out: without the review's mid-sentence restriction it
/// would spread to the word itself.
pub fn person_forms_in(source: &str, names: &[&str]) -> Vec<Range<usize>> {
    let people = People::new(names.iter().enumerate().map(|(i, n)| (i as u64, *n))).reading(source);
    if people.is_empty() {
        return Vec::new();
    }
    find_forms(source, &people, &[], &[])
        .into_iter()
        .filter(|(_, common, _)| !common)
        .map(|(range, ..)| range)
        .collect()
}

/// Bare initials in `source` that spell one of the full person names
/// `names` and stand where initials do ([`find_forms_with`]): "ЯВР" in an
/// "Исполнитель" column beside «Яков Викторович Ростов» (#387). The
/// detector reads a model's organization there as the person.
pub fn placed_initials(source: &str, names: &[&str]) -> Vec<Range<usize>> {
    let people = People::new(names.iter().enumerate().map(|(i, n)| (i as u64, *n))).reading(source);
    if people.is_empty() {
        return Vec::new();
    }
    find_forms_with(source, &people, &[], &[], true)
        .into_iter()
        .map(|(range, ..)| range)
        .filter(|range| bare_initials(&source[range.clone()]).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::full_names::split_full_name;

    fn form(wording: &str) -> Form {
        parse_form(wording).unwrap_or_else(|| panic!("{wording} is no form"))
    }
    fn people(names: &[&str]) -> People {
        People::new(names.iter().enumerate().map(|(i, n)| (i as u64 + 1, *n)))
    }
    /// The full name a form joins, by its 1-based place in `names`.
    fn target(names: &[&str], wording: &str) -> Option<u64> {
        people(names).candidates(&form(wording)).target
    }

    #[test]
    fn a_form_with_one_candidate_joins_it() {
        let names = ["Павлова Марина Сергеевна", "Шахова Ирина Олеговна"];
        for wording in [
            "Павлова",
            "Павловой",
            "Павлову",
            "Марина",
            "Марине",
            "Маришей",
            "Марина Сергеевна",
            "Марины Сергеевны",
            "Павловой М. С.",
            "М.С. Павлова",
            "Павлова М.",
        ] {
            assert_eq!(target(&names, wording), Some(1), "{wording}");
        }
        assert_eq!(target(&names, "Ирину"), Some(2));
        let names = ["Maya Bennett"];
        for wording in ["Bennett", "Ms Bennett", "Maya", "M. Bennett"] {
            assert_eq!(target(&names, wording), Some(1), "{wording}");
        }
        assert_eq!(target(&["Elizabeth Moore"], "Liz"), Some(1));
        // A title goes with a surname, not a first name.
        assert_eq!(target(&names, "Ms Maya"), None);
    }

    #[test]
    fn two_candidates_or_another_gender_keep_a_form_apart() {
        // Relatives sharing a surname.
        let family = ["Maya Bennett", "Daniel Bennett"];
        let both = people(&family).candidates(&form("Ms Bennett"));
        assert_eq!(
            (both.link.len(), both.target, both.proposed),
            (2, None, true)
        );
        // "Петрова" is her name and his genitive.
        assert_eq!(target(&["Петров Иван", "Петрова Марина"], "Петрова"), None);
        // A masculine form names her relative: proposed, never linked to her.
        let he = people(&["Павлова Марина Сергеевна"]).candidates(&form("Павлов"));
        assert_eq!((he.target, he.proposed), (None, true));
        assert_eq!(target(&["Павлова Марина Сергеевна"], "Павловым"), None);
        // A first name two people share; a surname that is another's first name.
        assert_eq!(target(&["Paul Smith", "Paul Jones"], "Paul"), None);
        assert_eq!(target(&["Paul Smith", "James Paul"], "Paul"), None);
        // A relative named by initials is a candidate too; alone, his
        // surname's forms are his (#749).
        assert_eq!(
            target(&["Петров И.И.", "Петрова Марина Сергеевна"], "Петрову"),
            None
        );
        assert_eq!(target(&["Петров И.И."], "Петрову"), Some(1));
    }

    #[test]
    fn every_initial_must_match_and_a_different_one_breaks_the_link() {
        let names = ["Павлова Марина Сергеевна"];
        let other = people(&names).candidates(&form("Павлова А. С."));
        assert_eq!(
            (other.target, other.proposed),
            (None, true),
            "proposed apart"
        );
        assert_eq!(target(&names, "Павлова М. А."), None);
        assert_eq!(
            target(&names, "Павлова С."),
            None,
            "the first initial first"
        );
        // Namesakes with the same initials.
        let names = ["Павлова Марина Сергеевна", "Павлова Мария Степановна"];
        assert_eq!(target(&names, "Павлова М.С."), None);
        assert_eq!(target(&names, "Павлова М."), None);
        assert_eq!(
            target(&["Maya Bennett", "Daniel Bennett"], "D. Bennett"),
            Some(2)
        );
    }

    /// #749: a surname with initials, in either order, with a comma or
    /// not, or with a first name and a middle initial, is a source of its
    /// surname's forms, as a whole name is.
    #[test]
    fn a_surname_with_initials_spreads_its_surname() {
        let named = |wording: &str| initialed_name(wording);
        let read = |surname: &str, given: &[&str]| {
            Some((
                surname.to_owned(),
                given.iter().map(|g| (*g).to_owned()).collect(),
            ))
        };
        assert_eq!(named("Penrow, J. L."), read("penrow", &["j", "l"]));
        assert_eq!(named("И. И. Иванов"), read("иванов", &["и", "и"]));
        assert_eq!(
            named("VALECROFT, Jorin P."),
            read("valecroft", &["jorin", "p"])
        );
        assert_eq!(named("Ivo D. Penrow"), read("penrow", &["ivo", "d"]));
        // A whole name, or a first name first and a comma: none.
        for wording in [
            "Jorin Valecroft",
            "VALECROFT Jorin P.",
            "Jorin, P. Valecroft",
        ] {
            assert_eq!(named(wording), None, "{wording}");
        }
        for (name, initials) in [
            ("Penrow, J. L.", ["J. Penrow", "Penrow J. L."]),
            ("J. L. Penrow", ["J. Penrow", "Penrow J. L."]),
            ("Penrow J. L.", ["J. Penrow", "J. L. Penrow"]),
            ("J.L. Penrow", ["J. Penrow", "Penrow J. L."]),
            ("Ivo D. Penrow", ["I. Penrow", "Penrow I. D."]),
        ] {
            for wording in ["Penrow", "Mr Penrow"].into_iter().chain(initials) {
                assert_eq!(target(&[name], wording), Some(1), "{name}: {wording}");
            }
            // Another initial: proposed apart.
            let other = people(&[name]).candidates(&form("K. Penrow"));
            assert_eq!((other.target, other.proposed), (None, true), "{name}");
        }
        assert_eq!(target(&["VALECROFT, Jorin P."], "VALECROFT"), Some(1));
        assert_eq!(target(&["VALECROFT, Jorin P."], "J. P. Valecroft"), Some(1));
        // The first name is no initial's: it does not spread.
        assert_eq!(target(&["VALECROFT, Jorin P."], "Jorin"), None);
        for name in ["Иванов, И. И.", "Иванов И. И.", "И. И. Иванов"] {
            for wording in [
                "Иванов",
                "Иванова",
                "Иванову",
                "Ивановым",
                "Иванове",
                "Иванову И. И.",
            ] {
                assert_eq!(target(&[name], wording), Some(1), "{name}: {wording}");
            }
        }
        // Two people with one surname: the bare surname is either, so it is
        // proposed and joins neither; initials tell them apart.
        let names = ["Иванов И. И.", "Иванов П. С."];
        let either = people(&names).candidates(&form("Иванов"));
        assert_eq!(
            (either.link.len(), either.target, either.proposed),
            (2, None, true)
        );
        assert_eq!(target(&names, "Иванову И. И."), Some(1));
        assert_eq!(target(&names, "П. С. Иванов"), Some(2));
        // A full name and a surname with initials: either too.
        assert_eq!(target(&["Ivo Penrow", "K. Penrow"], "Penrow"), None);
        // Two wordings of one surname and initials are one person.
        assert_eq!(
            target(&["Penrow, J. L.", "J. L. Penrow"], "Penrow"),
            Some(1)
        );
        // Initials alone stay a full name's (#387): blocked, never proposed.
        for initials in ["J. L.", "J. P."] {
            let found = people(&["Penrow, J. L."]).candidates(&form(initials));
            assert_eq!((found.target, found.proposed), (None, false), "{initials}");
        }
        assert_eq!(
            people(&["Penrow, J. L."]).spelled(&['j', 'l', 'p']),
            Candidates {
                link: BTreeSet::from([1]),
                ..Candidates::default()
            }
        );
        // No period, or a code for an initial: it only blocks.
        for name in ["P Ossian", "C1 Ossian"] {
            let found = people(&[name]).candidates(&form("Ossian"));
            assert_eq!((found.target, found.proposed), (None, false), "{name}");
            assert_eq!(target(&[name, "Paul Ossian"], "Ossian"), None, "{name}");
        }
    }

    /// #749 review: a surname with initials whose surname is also an
    /// ordinary word of the document ("Суд Н. О.", "U.S. Bank") spreads
    /// no bare surname, and "Penrow, J. K." is read whole.
    #[test]
    fn a_surname_with_initials_spreads_no_ordinary_word() {
        let read = |name: &str, source: &str| people(&[name]).reading(source);
        // «Суд» is a word of the document: lower case, or after "the".
        let source = "Подпись: Суд Н. О.\n\nСуд установил. Суду представлены документы. \
            Решение суда.";
        let sud = read("Суд Н. О.", source);
        for word in ["Суд", "Суду", "Судом"] {
            let found = sud.candidates(&form(word));
            assert_eq!((found.target, found.proposed), (None, false), "{word}");
        }
        // Its initialled wordings still spread.
        for wording in ["Суду Н. О.", "Н. О. Суд"] {
            assert_eq!(sud.candidates(&form(wording)).target, Some(1), "{wording}");
        }
        for (name, source, word) in [
            ("U.S. Bank", "Paid by U.S. Bank. The Bank refused.", "Bank"),
            (
                "N. Y. Times",
                "Quoted in N. Y. Times. The Times ran it.",
                "Times",
            ),
            ("J. P. State", "The State argued.", "State"),
            ("Crown, A. B.", "the Crown argued.", "Crown"),
            ("Judge, A. B.", "The Judge ruled.", "Judge"),
            ("Банк И. И.", "Кредит выдал банк.", "Банк"),
        ] {
            let found = read(name, source).candidates(&form(word));
            assert_eq!((found.target, found.proposed), (None, false), "{name}");
        }
        // A name whose surname is no word there spreads it; a whole name's
        // surname stays a form of it (its first name says it is a name).
        let source = "As Penrow showed, the J. L. Penrow survey held.";
        assert_eq!(
            read("Penrow, J. L.", source)
                .candidates(&form("Penrow"))
                .target,
            Some(1)
        );
        let whole = people(&["Иван Суд"]).reading("Решение суда.");
        assert_eq!(whole.candidates(&form("Суд")).target, Some(1));
        // A surname with initials after a comma is one form, so "Penrow,
        // J. K." is no bare "Penrow" of J. L.
        let source = "Penrow, J. K. witnessed. Penrow agreed.";
        let found: Vec<_> = find_forms(source, &read("Penrow, J. L.", source), &[], &[])
            .into_iter()
            .map(|(range, ..)| &source[range])
            .collect();
        assert_eq!(found, ["Penrow, J. K.", "Penrow"]);
        assert_eq!(target(&["Penrow, J. L."], "Penrow, J. K."), None);
        assert_eq!(target(&["John Smith"], "Smith, J."), Some(1));
    }

    /// #749: a surname with initials proposes its surname as a whole name
    /// does: an ordinary word only capitalised mid-sentence, never inside
    /// another span.
    #[test]
    fn a_surname_with_initials_proposes_where_a_whole_name_would() {
        let found = |name: &str, source: &str, covered: &[Range<usize>]| -> Vec<String> {
            let people = people(&[name]);
            find_forms(source, &people, covered, &[])
                .into_iter()
                .map(|(range, ..)| source[range].to_owned())
                .collect()
        };
        let source = "As Penrow showed, the J. L. Penrow survey held.";
        assert_eq!(
            found("Penrow, J. L.", source, &[]),
            ["Penrow", "J. L. Penrow"]
        );
        // Inside an organization's span: nothing.
        let source = "Penrow Holdings pays. Penrow agrees.";
        let company = 0.."Penrow Holdings".len();
        assert_eq!(found("Penrow, J. L.", source, &[company]), ["Penrow"]);
        // An ordinary word starts no sentence as a name.
        let ordinary = |name: &str| {
            let source = "Smith left. Then Smith agreed and a smith came.";
            find_forms(source, &people(&[name]), &[], &[])
                .into_iter()
                .map(|(range, common, _)| (range.start, common))
                .collect::<Vec<_>>()
        };
        assert_eq!(ordinary("Smith, J."), ordinary("John Smith"));
        assert_eq!(ordinary("Smith, J."), [(17, true)]);
    }

    #[test]
    fn initials_alone_name_the_one_person_they_fit() {
        assert_eq!(form("E. N."), Form::InitialsOnly(vec!['e', 'n']));
        assert_eq!(form("Я.В."), Form::InitialsOnly(vec!['я', 'в']));
        assert_eq!(parse_form("E."), None, "one initial is too little");
        // First name and surname, first name and patronymic, or all three.
        assert_eq!(target(&["Ysolde Qhenn"], "Y. Q."), Some(1));
        let names = ["Яромир Всеволодович Фьорд-Лукин", "Шахова Ирина Олеговна"];
        assert_eq!(target(&names, "Я. В."), Some(1));
        assert_eq!(target(&names, "Я. Ф."), Some(1));
        assert_eq!(target(&names, "Я. В. Ф."), Some(1));
        assert_eq!(target(&names, "И. О."), Some(2));
        // Out of order or another person's: nothing.
        assert_eq!(target(&names, "В. Я."), None);
        let other = people(&names).candidates(&form("Y. Q."));
        assert_eq!((other.target, other.proposed), (None, false));
        // Two people with the same initials, or one named by initials
        // only: proposed apart.
        let both = people(&["Yara Quill", "Ysolde Qhenn"]).candidates(&form("Y. Q."));
        assert_eq!((both.target, both.proposed), (None, true));
        let abbreviated = people(&["Ysolde Qhenn", "Y. Quill"]).candidates(&form("Y. Q."));
        assert_eq!((abbreviated.target, abbreviated.proposed), (None, true));
        // A third initial that does not fit breaks the match.
        assert_eq!(target(&["John Smith"], "J. S. X."), None);
    }

    /// #387: two or three capitals spell a known name's initials in order,
    /// never an abbreviation or a Roman numeral; Russian also surname first.
    #[test]
    fn bare_initials_spell_a_known_name() {
        assert_eq!(bare_initials("JB"), Some(vec!['j', 'b']));
        assert_eq!(bare_initials("ЯВР"), Some(vec!['я', 'в', 'р']));
        for word in [
            "J", "JBEH", "Jb", "NY", "LLC", "USA", "ID", "II", "XIV", "ООО", "РФ",
        ] {
            assert_eq!(bare_initials(word), None, "{word}");
        }
        let spelled = |names: &[&str], initials: &str| {
            let found = people(names).spelled(&bare_initials(initials).unwrap());
            (found.proposed, found.target)
        };
        assert_eq!(spelled(&["Jorin Brindle"], "JB"), (true, Some(1)));
        assert_eq!(spelled(&["Jorin Brindle"], "BJ"), (false, None));
        // A middle initial: all of them, or the first name and surname.
        // Such a name is no target, so the initials stay apart.
        assert_eq!(spelled(&["Ivo D. Penrow"], "IDP"), (true, None));
        let first_and_surname = people(&["Ivo D. Penrow"]).spelled(&['i', 'p']);
        assert!(first_and_surname.proposed);
        assert_eq!(spelled(&["Ivo D. Penrow"], "DP"), (false, None));
        let russian = ["Яков Викторович Ростов"];
        for initials in ["ЯВР", "РЯВ", "ЯВ", "ЯР"] {
            assert_eq!(spelled(&russian, initials), (true, Some(1)), "{initials}");
        }
        assert_eq!(spelled(&russian, "ВЯР"), (false, None));
        // Surname first only in Russian.
        assert_eq!(spelled(&["Edda Mae Hollin"], "HEM"), (false, None));
        // Two people, or one known by initials too: proposed, joined to neither.
        assert_eq!(spelled(&["Jorin Brindle", "Jana Bell"], "JB"), (true, None));
        assert_eq!(spelled(&["Jorin Brindle", "J. Bell"], "JB"), (true, None));
        // A surname with initials alone proposes nothing.
        assert_eq!(spelled(&["J. Bell"], "JB"), (false, None));
        // Dotted initials surname first, in Russian only.
        assert_eq!(target(&russian, "Р. Я. В."), Some(1));
        assert_eq!(target(&["Edda Mae Hollin"], "H. E. M."), None);
    }

    /// #387: bare initials count only where initials stand: a table column
    /// of people's initials, a reference line, a line of their own after a
    /// signature naming the person, an "initials" label. Elsewhere, glued
    /// into a code, in a run of capitals or as a slash pair, never.
    #[test]
    fn bare_initials_are_found_where_initials_stand() {
        let names = [
            "Jorin Brindle",
            "Edda Hollin",
            "Ivo D. Penrow",
            "Felix Roth",
        ];
        let found = |source: &str| -> Vec<String> {
            find_forms_with(source, &people(&names), &[], &[], true)
                .into_iter()
                .map(|(r, ..)| source[r].to_owned())
                .filter(|text| bare_initials(text).is_some())
                .collect()
        };
        // A column of known initials, or under a person's header.
        let table = "| Week | Code |\n|---|---|\n| 1 | JB |\n| 2 | EH |\n";
        assert_eq!(found(table), ["JB", "EH"]);
        // Blank cells, of spaces or a no-break space, neither panic nor
        // count as another value in the column.
        let blank = "| Week | Code | Note |\n|---|---|---|\n| 1 | JB |   |\n| 2 | EH |\u{a0}|\n|   | EH | |\n";
        assert_eq!(found(blank), ["JB", "EH", "EH"]);
        let gap = "| Week | Code |\n|---|---|\n| 1 | JB |\n| 2 |   |\n| 3 | EH |\n";
        assert_eq!(found(gap), ["JB", "EH"]);
        assert_eq!(found("| Week | Lead |\n|---|---|\n| 1 | JB |\n"), ["JB"]);
        assert_eq!(found("| Этап | Исп. |\n|---|---|\n| 1 | JB |\n"), ["JB"]);
        // A country column, a lone row, a code beside a known pair.
        let country =
            "| Director | Country |\n|---|---|\n| Felix Roth | FR |\n| Jorin Brindle | DE |\n";
        assert!(found(country).is_empty());
        assert!(found("| 1 | JB |\n").is_empty());
        let mixed = "| Week | Code |\n|---|---|\n| 1 | JB |\n| 2 | ZZ |\n";
        assert!(found(mixed).is_empty());
        // A reference line ends with the typist's lowercase initials.
        assert_eq!(found("Yours. IDP/ms"), ["IDP"]);
        assert_eq!(found("Yours.\n\nEH/ms\n"), ["EH"]);
        assert!(found("The GP/LP split. IDP/LP rules. IDP/ms apply").is_empty());
        // A line of its own right after a signature naming the person.
        assert_eq!(found("Edda Hollin checked.\n\nEH\n"), ["EH"]);
        assert!(found("Signed\n\nEH\n").is_empty());
        assert!(found("Jorin Brindle checked.\n\nEH\n").is_empty());
        // An "initials" label.
        assert_eq!(found("Lead initials: EH"), ["EH"]);
        // Prose, glue, capitals.
        for source in [
            "EH agreed with JB.",
            "per IDP today",
            "SEE IDP REPORT",
            "Initials: JB-104",
            "Initials: JB.pdf",
            "files/IDP/x and EH_2",
        ] {
            assert!(found(source).is_empty(), "{source}");
        }
        // Off unless asked: the Always list's forms take no bare initials.
        assert!(
            find_forms(table, &people(&names), &[], &[])
                .iter()
                .all(|(r, ..)| r.len() != 2)
        );
    }

    #[test]
    fn initials_alone_are_found_with_their_last_period() {
        let names = ["Ysolde Qhenn", "Яромир Всеволодович Фьорд-Лукин"];
        let source = "Signed Y. Q. on the sheet; подпись Я. В. в журнале; \
            clause A. B. and Y. alone stay; so do Y. Q. X. and Y. Q. Z. W.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["Y. Q.", "Я. В."]);
        // After a surname they are its initials, not a signature.
        let names = ["Надир Оскарович Ветлин"];
        let source = "Заявитель: Ветлин Н. О.";
        let covered = [Range {
            start: source.find("Ветлин").unwrap(),
            end: source.find(" Н.").unwrap(),
        }];
        assert!(find_forms(source, &people(&names), &covered, &covered).is_empty());
    }

    /// #388: a word split by a line-end hyphen is one name word, so the
    /// whole name around it is found; a capital after the hyphen is a
    /// compound's next part, never the same word.
    #[test]
    fn a_word_split_by_a_line_end_hyphen_is_one_name_word() {
        let names = ["Дарья Ильинична Верестова"];
        assert_eq!(
            form("Верес-\nтова"),
            Form::Word {
                word: "верестова".into(),
                titled: false
            }
        );
        assert_eq!(target(&names, "Верес-\nтова"), Some(1));
        let source = "Приняла: Верес-\n  това Дарья Ильинична. Санкт-\nПетербург, Дарья -\nИльинична, Верестова\nДарья.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(
            found,
            [
                "Верес-\n  това Дарья Ильинична",
                "Дарья",
                "Верестова",
                "Дарья"
            ]
        );
        let whole = parse_whole("Верес-\nтова Дарья Ильинична").unwrap();
        assert_eq!(people(&names).candidates(&whole).target, Some(1));
        // A title split over lines stays a title, outside the span.
        let source = "Later M-\nr Paul signed.";
        let found: Vec<_> = find_forms(source, &people(&["James Paul"]), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["Paul"]);
        // So does a particle: the whole name is one form.
        let source = "Signed by Ludwig v-\nan der Berg.";
        let found: Vec<_> = find_forms(source, &people(&["Ludwig van der Berg"]), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["Ludwig v-\nan der Berg"]);
    }

    #[test]
    fn inflected_full_names_read_in_the_nominative() {
        let nominative_of = |name: &str| {
            let words: Vec<String> = name.split(' ').map(str::to_lowercase).collect();
            nominative(&words).map(|w| w.join(" "))
        };
        for (inflected, base) in [
            (
                "Эльзы-Руты Мартыновны Таль-Шнейдер",
                "эльза-рута мартыновна таль-шнейдер",
            ),
            (
                "Эльзе-Руте Мартыновне Таль-Шнейдер",
                "эльза-рута мартыновна таль-шнейдер",
            ),
            ("Марину Сергеевну Павлову", "марина сергеевна павлова"),
            ("Петровой Анной Игоревной", "петрова анна игоревна"),
            ("Павлову Дмитрию Андреевичу", "павлов дмитрий андреевич"),
            ("Сергеем Ивановичем Петровым", "сергей иванович петров"),
            ("Чайковского Ивана Петровича", "чайковский иван петрович"),
            ("Дмитрии Игоревиче Орлове", "дмитрий игоревич орлов"),
            ("Дарьи Ивановны Петровой", "дарья ивановна петрова"),
            ("Дарье Ивановне Петровой", "дарья ивановна петрова"),
            // A surname shaped like a patronymic, first or last.
            ("Якубович Анны Сергеевны", "якубович анна сергеевна"),
            ("Анны Сергеевны Якубович", "анна сергеевна якубович"),
            ("Якубовича Антона Сергеевича", "якубович антон сергеевич"),
        ] {
            assert_eq!(
                nominative_of(inflected).as_deref(),
                Some(base),
                "{inflected}"
            );
        }
        assert_eq!(
            nominative_of("Павлова Марина Сергеевна"),
            None,
            "nominative"
        );
        assert_eq!(nominative_of("Maya Bennett"), None);
    }

    #[test]
    fn a_name_known_only_inflected_counts_for_its_nominative_and_written_forms() {
        // The Russian demo: her husband only in the dative. "Павлова" is her
        // nominative and only a guessed case of his; "Павлову" is written
        // for him and is her accusative, so either.
        let names = ["Павлова Марина Сергеевна", "Павлову Дмитрию Андреевичу"];
        assert_eq!(target(&names, "Павлова"), Some(1));
        let both = people(&names).candidates(&form("Павлову"));
        assert_eq!((both.link.len(), both.target), (2, None));
        // Alone, it is the one candidate.
        assert_eq!(target(&["Павлову Дмитрию Андреевичу"], "Павлов"), Some(1));
        // Relatives sharing a surname, one only inflected: no link.
        let names = ["Петров Иван Иванович", "Петрова Антона Сергеевича"];
        for form in ["Петров", "Петрова"] {
            assert_eq!(target(&names, form), None, "{form}");
        }
        let names = ["Эльзы-Руты Мартыновны Таль-Шнейдер"];
        assert_eq!(target(&names, "Таль-Шнейдер"), Some(1));
        // A woman's consonant surname does not decline: "Таль-Шнейдера" is
        // someone else's.
        assert_eq!(target(&names, "Таль-Шнейдера"), None);
    }

    #[test]
    fn a_particle_belongs_to_the_surname() {
        assert_eq!(
            split_full_name("Генриетта Яновна де Лаваль"),
            Some((
                "де лаваль".into(),
                vec!["генриетта".into(), "яновна".into()]
            ))
        );
        assert_eq!(
            split_full_name("Ludwig van der Berg"),
            Some(("van der berg".into(), vec!["ludwig".into()]))
        );
        assert_eq!(
            form("де Лаваль"),
            Form::Word {
                word: "де лаваль".into(),
                titled: false
            }
        );
        let names = ["Генриетта Яновна де Лаваль"];
        for wording in ["де Лаваль", "Лаваль", "Г. Я. де Лаваль"] {
            assert_eq!(target(&names, wording), Some(1), "{wording}");
        }
        // A capitalised "Van" is a given name, not a particle.
        assert_eq!(
            split_full_name("Van Morrison"),
            Some(("morrison".into(), vec!["van".into()]))
        );
        // A feminine surname with a particle keeps its own forms bare too.
        let names = ["Мария де Молина"];
        for wording in ["Молина", "Молиной", "де Молиной"] {
            assert_eq!(target(&names, wording), Some(1), "{wording}");
        }
        assert_eq!(target(&names, "Молиным"), None, "a relative's form");
        // Initials after the surname with a particle break a wrong link.
        let names = ["Генриетта Яновна де Лаваль"];
        let source = "Подписал де Лаваль И. И.; подписала де Лаваль Г. Я.; Г. Я. де Лаваль.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(
            found,
            ["де Лаваль И. И.", "де Лаваль Г. Я.", "Г. Я. де Лаваль"]
        );
        assert_eq!(target(&names, "де Лаваль И. И."), None);
        assert_eq!(target(&names, "де Лаваль Г. Я."), Some(1));
        let source =
            "Заказ записан на фамилию де Лаваль; Лаваль согласна; Ludwig met van der Berg.";
        let names = ["Генриетта Яновна де Лаваль", "Ludwig van der Berg"];
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["де Лаваль", "Лаваль", "Ludwig", "van der Berg"]);
    }

    #[test]
    fn ordinary_words_count_only_capitalised_mid_sentence() {
        let names = ["Rose Hill"];
        let found = |source: &str| -> Vec<String> {
            find_forms(source, &people(&names), &[], &[])
                .into_iter()
                .map(|(r, ..)| source[r].to_owned())
                .collect()
        };
        assert_eq!(found("We met Rose. Rose agreed; a rose."), ["Rose"]);
        assert_eq!(
            found("- Rose left\n1. Rose\n| Rose |"),
            Vec::<String>::new()
        );
        // A title marks a surname wherever it stands, and stays outside the
        // span (guide rule 1); a title's period ends no sentence.
        assert_eq!(found("Call Ms Hill. Hill agreed."), ["Hill"]);
        assert_eq!(found("Mr. Hill agreed."), ["Hill"]);
        assert!(!sentence_start("Mr. Hill", 4));
        assert!(sentence_start("**Rose**", 2));
        assert!(!sentence_start("said “Rose", 6 + "“".len()));
        // A name that is no ordinary word counts anywhere.
        let names = ["Павлова Марина Сергеевна"];
        let source = "Марина ушла. Мира нет.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, common, _)| (&source[r], common))
            .collect();
        assert_eq!(found, [("Марина", false)]);
    }

    /// A known person's first name, patronymic and surname side by side are
    /// one proposal, not its parts (#391); two people, a role word, a list,
    /// a sentence's end or a table cell between them keep them apart.
    #[test]
    fn a_whole_name_is_one_form() {
        let found = |names: &[&str], source: &str| -> Vec<String> {
            find_forms(source, &people(names), &[], &[])
                .into_iter()
                .map(|(r, ..)| source[r].to_owned())
                .collect()
        };
        let notary = ["Лидия Игоревна Брюн", "Елена Борисовна Ренц"];
        assert_eq!(
            found(
                &notary,
                "Удостоверено мною, Лидией Игоревной Брюн. Брюн Лидии Игоревне"
            ),
            ["Лидией Игоревной Брюн", "Брюн Лидии Игоревне"]
        );
        // A patronymic the known name lacks joins it too.
        assert_eq!(
            found(
                &["Лея Ли-Вельт"],
                "Уважаемая госпожа Лея Аркадьевна Ли-Вельт!"
            ),
            ["Лея Аркадьевна Ли-Вельт"]
        );
        assert_eq!(
            found(&["Лея Ли-Вельт"], "Письмо Лее Ли-Вельт"),
            ["Лее Ли-Вельт"]
        );
        assert_eq!(
            found(&["Maya Bennett"], "Dear Maya Bennett-Smith"),
            ["Maya"]
        );
        // Two people side by side.
        assert_eq!(
            found(&notary, "Лидией Игоревной Ренц и Еленой Брюн"),
            ["Лидией Игоревной", "Ренц", "Еленой", "Брюн"]
        );
        // A role word, a list, a sentence's end, a line and a table cell.
        assert_eq!(found(&notary, "Нотариус Брюн"), ["Брюн"]);
        assert_eq!(
            found(
                &notary,
                "Лидия, Брюн. Лидия. Брюн\nЛидия\nБрюн | Лидия | Брюн |"
            ),
            [
                "Лидия",
                "Брюн",
                "Лидия",
                "Брюн",
                "Лидия",
                "Брюн",
                "Лидия",
                "Брюн"
            ]
        );
        // A patronymic that is not the person's.
        assert_eq!(found(&notary, "Лидия Петровна Брюн"), ["Лидия", "Брюн"]);
        // A whole name joins its person; an English middle name is not
        // guessed, and a title is never part of it.
        let whole = |names: &[&str], wording: &str| {
            people(names)
                .candidates(&parse_whole(wording).unwrap())
                .target
        };
        assert_eq!(whole(&notary, "Лидией Игоревной Брюн"), Some(1));
        assert_eq!(whole(&["Лея Ли-Вельт"], "Ли-Вельт Лея Аркадьевна"), Some(1));
        assert_eq!(whole(&notary, "Еленой Брюн"), None);
        assert_eq!(whole(&["Maya Bennett"], "Maya Rose Bennett"), None);
        // Surname first only in Russian: "Hill Grant" is not Grant Hill.
        assert_eq!(whole(&["Grant Hill"], "Hill Grant"), None);
        assert_eq!(whole(&["Grant Hill"], "Grant Hill"), Some(1));
        // A surname's particles belong to it.
        let lavalle = ["Генриетта Яновна де Лаваль"];
        assert_eq!(
            found(
                &lavalle,
                "Подписала Генриеттой Яновной де Лаваль; Генриетта де Лаваль"
            ),
            ["Генриеттой Яновной де Лаваль", "Генриетта де Лаваль"]
        );
        assert_eq!(parse_whole("Ms Maya Bennett"), None);
        assert_eq!(parse_whole("Maya R. Bennett"), None);
    }

    /// A known full name again in each case, his and hers, is one form
    /// that joins the person (#418); a different first name, or a
    /// patronymic and surname without one, is not that person whole.
    #[test]
    fn a_full_name_in_any_case_joins_it() {
        let found = |names: &[&str], source: &str| -> Vec<String> {
            find_forms(source, &people(names), &[], &[])
                .into_iter()
                .map(|(r, ..)| source[r].to_owned())
                .collect()
        };
        let whole = |names: &[&str], wording: &str| {
            people(names)
                .candidates(&parse_whole(wording).unwrap())
                .target
        };
        let names = ["Артём Антонович Зайцев", "Анна Петровна Иванова"];
        for wording in [
            "Артёма Антоновича Зайцева",
            "Артёму Антоновичу Зайцеву",
            "Артёмом Антоновичем Зайцевым",
            "Артёме Антоновиче Зайцеве",
        ] {
            assert_eq!(whole(&names, wording), Some(1), "{wording}");
            let source = format!("Заявление {wording} принято.");
            assert_eq!(found(&names, &source), [wording]);
        }
        for wording in [
            "Анны Петровны Ивановой",
            "Анне Петровне Ивановой",
            "Анну Петровну Иванову",
            "Анной Петровной Ивановой",
        ] {
            assert_eq!(whole(&names, wording), Some(2), "{wording}");
            let source = format!("Заявление {wording} принято.");
            assert_eq!(found(&names, &source), [wording]);
        }
        // Another first name is another person: never Артём whole.
        assert_eq!(whole(&names, "Ивана Антоновича Зайцева"), None);
        let found_ivan = found(&names, "Заявление Ивана Антоновича Зайцева принято.");
        assert!(
            !found_ivan.iter().any(|f| f.contains("Ивана")),
            "{found_ivan:?}"
        );
        assert_eq!(whole(&names, "Антоновича Зайцева"), None);
    }

    /// A letter written with a combining mark reads as the one letter, as
    /// NFC writes it (#418): "Арте\u{308}ма Антоновича Заи\u{306}цева" is
    /// Артём Антонович Зайцев in the genitive, and its span stays the
    /// source's, marks included.
    #[test]
    fn decomposed_letters_read_as_one() {
        assert_eq!(read_name("Арте\u{308}ма Заи\u{306}цева"), "Артёма Зайцева");
        assert_eq!(read_name("q\u{308}"), "q\u{308}", "no such letter");
        let names = ["Артём Антонович Зайцев"];
        assert_eq!(target(&names, "Заи\u{306}цев"), Some(1));
        assert_eq!(target(&names, "Арте\u{308}ма Антоновича"), Some(1));
        let source = "Обращение Арте\u{308}ма Антоновича Заи\u{306}цева принято.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["Арте\u{308}ма Антоновича Заи\u{306}цева"]);
        // The known name decomposed, its form composed.
        let decomposed = ["Арте\u{308}м Антонович Заи\u{306}цев"];
        let source = "Обращение Артёма Антоновича Зайцева принято.";
        let found: Vec<_> = find_forms(source, &people(&decomposed), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(found, ["Артёма Антоновича Зайцева"]);
    }

    #[test]
    fn longer_forms_win_at_each_place() {
        let names = ["Павлова Марина Сергеевна"];
        let source = "Павловой М. С. и М.С. Павлова; Марина Сергеевна, Марине и Павловой.";
        let found: Vec<_> = find_forms(source, &people(&names), &[], &[])
            .into_iter()
            .map(|(r, ..)| &source[r])
            .collect();
        assert_eq!(
            found,
            [
                "Павловой М. С.",
                "М.С. Павлова",
                "Марина Сергеевна",
                "Марине",
                "Павловой"
            ]
        );
    }
}
