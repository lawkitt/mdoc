//! The words of a person's full name, and its Russian forms.

/// Lowercase courtesy titles that precede a name and never identify anyone.
pub(crate) const TITLES: [&str; 7] = ["mr", "mrs", "ms", "miss", "mx", "dr", "prof"];
/// Whitespace-separated name words, lowercased, without titles or edge
/// punctuation: "Ms. O'Neil," → `["o'neil"]`.
pub(crate) fn name_words(value: &str) -> Vec<String> {
    name_words_cased(value)
        .into_iter()
        .map(|w| w.to_lowercase())
        .collect()
}
/// [`name_words`] as written, so a lowercase particle ("де") can be told
/// from a given name ("Van Morrison"). A word split by a line-end hyphen is
/// one word ("Верес-\nтова" is "Верестова").
pub(crate) fn name_words_cased(value: &str) -> Vec<String> {
    crate::view::unwrapped(&crate::view::wording(value))
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_owned())
        .filter(|w| !w.is_empty() && !TITLES.contains(&w.to_lowercase().as_str()))
        .collect()
}
/// Lowercase Cyrillic, with hyphens, and spaces inside a surname with a
/// particle ("де лаваль").
pub(crate) fn cyrillic(word: &str) -> bool {
    word.chars()
        .all(|c| matches!(c, 'а'..='я' | 'ё' | '-' | ' '))
}
/// Lowercase particles that belong to the surname after them ("де Лаваль",
/// "van der Berg", "ибн Рушд"): the rule pack's PERSON particles (#403).
const PARTICLES: [&str; 37] = [
    "de",
    "van",
    "von",
    "der",
    "den",
    "da",
    "di",
    "du",
    "del",
    "della",
    "le",
    "la",
    "dos",
    "das",
    "ter",
    "ten",
    "bin",
    "ibn",
    "al",
    "фон",
    "ван",
    "де",
    "дер",
    "ден",
    "да",
    "ди",
    "дю",
    "дель",
    "делла",
    "ла",
    "ля",
    "ле",
    "эль",
    "бен",
    "бин",
    "ибн",
    "аль",
];
/// A particle as written: lowercase only, so "Van" in "Van Morrison" is a
/// given name.
pub(crate) fn is_particle(word: &str) -> bool {
    PARTICLES.contains(&word)
}
/// Name words as written, lowercased, with each run of lowercase particles
/// joined to the word after it: `["Генриетта", "Яновна", "де", "Лаваль"]` →
/// `["генриетта", "яновна", "де лаваль"]`.
pub(crate) fn merge_particles<S: AsRef<str>>(words: &[S]) -> Vec<String> {
    let mut merged = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for word in words {
        let word = word.as_ref();
        pending.push(word.to_lowercase());
        if !is_particle(word) {
            merged.push(pending.join(" "));
            pending.clear();
        }
    }
    merged.extend(pending);
    merged
}
pub(crate) fn patronymic(word: &str) -> bool {
    ["ович", "евич", "овна", "евна", "ична"]
        .iter()
        .any(|s| word.ends_with(s))
}
/// How surely a Russian word is a surname: 2 for endings first names almost
/// never have, 1 for "-ина" (Петрова Ирина, Ирина Пушкина), 0 otherwise.
fn russian_surname_score(word: &str) -> u8 {
    const STRONG: [&str; 10] = [
        "ов", "ев", "ёв", "ова", "ева", "ёва", "ский", "ская", "цкий", "цкая",
    ];
    if STRONG.iter().any(|s| word.ends_with(s)) {
        2
    } else if ["ин", "ын", "ина", "ына"].iter().any(|s| word.ends_with(s)) {
        1
    } else {
        0
    }
}
/// The surname and given names of a full person name, or `None` when the
/// wording is not one (a single word, initials) or the surname is ambiguous.
pub(crate) fn split_full_name(value: &str) -> Option<(String, Vec<String>)> {
    split_full_name_inflected(value).map(|(surname, given, _)| (surname, given))
}
/// A full name's surname and given names as the document wrote them.
pub(crate) type Written = Option<(String, Vec<String>)>;
/// [`split_full_name`], in the nominative when the name came inflected
/// ("Эльзе-Руте Мартыновне Таль-Шнейдер"), with the words as written then.
pub(crate) fn split_full_name_inflected(value: &str) -> Option<(String, Vec<String>, Written)> {
    let mut words = name_words(value);
    let full = |w: &String| {
        w.chars().filter(|c| c.is_alphabetic()).count() > 1
            && w.chars()
                .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
    };
    if !(2..=4).contains(&words.len()) || !words.iter().all(full) {
        return None;
    }
    // A lowercase particle is part of the surname after it.
    words = merge_particles(&name_words_cased(value));
    if words.len() < 2 {
        return None;
    }
    let last = words.len() - 1;
    let russian = words.iter().all(|w| cyrillic(w));
    // An inflected name with a patronymic is read in the nominative
    // ("Павлову Дмитрию Андреевичу": Павлов Дмитрий Андреевич).
    let nominative = (russian && words.len() >= 3)
        .then(|| crate::name_forms::nominative(&words))
        .flatten();
    let mut written = None;
    if let Some(nominative) = nominative {
        written = Some(std::mem::replace(&mut words, nominative));
    }
    // Still inflected, or first name + patronymic, which has no surname.
    if russian
        && words
            .iter()
            .any(|w| crate::name_forms::patronymic_like(w) && (!patronymic(w) || words.len() == 2))
    {
        return None;
    }
    let surname = if !russian {
        last
    } else if words.len() == 3 && patronymic(&words[2]) && !patronymic(&words[1]) {
        0
    } else if words.len() == 3 && patronymic(&words[1]) {
        2
    } else if words.len() == 2 {
        // "Петров Иван" or "Иван Петров"; "Ирина Пушкина" is left unsplit.
        match russian_surname_score(&words[0]).cmp(&russian_surname_score(&words[1])) {
            std::cmp::Ordering::Greater => 0,
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Equal if russian_surname_score(&words[1]) == 0 => 1,
            std::cmp::Ordering::Equal => return None,
        }
    } else {
        last
    };
    let written = written.map(|mut written| (written.remove(surname), written));
    let surname = words.remove(surname);
    (surname.chars().count() >= 3).then_some((surname, words, written))
}
/// Lowercase wordings that stand for `surname` alone: itself and, for a
/// Russian surname, its conservative case forms ("раман" → "рамана",
/// "раману"). Some forms are shared with relatives ("петрова"), so a form
/// links only when one full name fits.
pub(crate) fn surname_forms(surname: &str) -> Vec<String> {
    // With a particle: its forms with the particle and without it ("де
    // Лаваль", "Лаваль").
    if let Some((particles, base)) = surname.rsplit_once(' ') {
        let base = surname_forms(base);
        let mut forms: Vec<String> = base.iter().map(|f| format!("{particles} {f}")).collect();
        forms.extend(base);
        forms.sort_unstable();
        forms.dedup();
        return forms;
    }
    let mut forms = vec![surname.to_owned()];
    if cyrillic(surname) {
        let mut decline = |stem: &str, endings: &[&str]| {
            forms.extend(endings.iter().map(|e| format!("{stem}{e}")));
        };
        if let Some(stem) = surname
            .strip_suffix("ий")
            .filter(|s| s.ends_with("ск") || s.ends_with("цк"))
        {
            decline(stem, &["ого", "ому", "им", "ом"]);
        } else if let Some(stem) = surname
            .strip_suffix("ая")
            .filter(|s| s.ends_with("ск") || s.ends_with("цк"))
        {
            decline(stem, &["ой", "ую"]);
        } else if ["ова", "ева", "ёва", "ина", "ына"]
            .iter()
            .any(|s| surname.ends_with(s))
        {
            // A feminine nominative, or the genitive of "Петров".
            let stem = surname.strip_suffix('а').unwrap();
            decline(stem, &["ой", "у", "", "ым", "е"]);
        } else if surname
            .chars()
            .next_back()
            .is_some_and(|c| !"аеёиоуыэюяйь-".contains(c))
        {
            let instrumental = if ["ов", "ев", "ёв", "ин", "ын"]
                .iter()
                .any(|s| surname.ends_with(s))
            {
                "ым"
            } else {
                "ом"
            };
            decline(surname, &["а", "у", instrumental, "е"]);
        }
    }
    forms.sort_unstable();
    forms.dedup();
    forms
}
