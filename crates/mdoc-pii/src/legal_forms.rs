//! The legal forms of firms: the one list that detection and the rules read.

/// Each form in short, and spelled out where that is the same form.
const FORMS: &[(&str, Option<&str>)] = &[
    ("Ltd", Some("limited")),
    ("Inc", Some("incorporated")),
    ("Corp", Some("corporation")),
    ("Co", Some("company")),
    ("LLC", None),
    ("LLP", None),
    ("PLC", None),
    ("GmbH", None),
    ("AG", None),
    ("SA", None),
    ("BV", None),
    ("ООО", Some("общество с ограниченной ответственностью")),
    ("ОАО", Some("открытое акционерное общество")),
    ("ЗАО", Some("закрытое акционерное общество")),
    ("ПАО", Some("публичное акционерное общество")),
    ("АО", Some("акционерное общество")),
    ("НКО", None),
    ("ИП", None),
];

/// Whether `word` is a form in short: "ltd" too, but not "ооо".
pub fn is_short(word: &str) -> bool {
    FORMS
        .iter()
        .any(|(short, _)| short.eq_ignore_ascii_case(word))
}

/// Whether the lowercase `word` is a form spelled out in one word: "limited".
pub fn is_spelled(word: &str) -> bool {
    FORMS.iter().any(|(_, spelled)| *spelled == Some(word))
}

/// The form that `words` start with, or end with: which one, and how many
/// words it has. A Latin one needs a capital, "the Elm Row company", unless
/// it is no other word: "Elm Row plc".
pub(crate) fn form_at(words: &[String], end: bool) -> Option<(usize, usize)> {
    let edge = |n: usize| match end {
        true => words.len().checked_sub(n).map(|from| &words[from..]),
        false => words.get(..n),
    };
    let capital = |word: &str| word.starts_with(char::is_uppercase);
    let one = |word: &str| {
        let lower = word.to_lowercase();
        let is = |form: &(&str, Option<&str>)| {
            form.0.eq_ignore_ascii_case(word) || form.1 == Some(lower.as_str())
        };
        let only_form = is_short(word) && word.chars().count() > 2;
        FORMS
            .iter()
            .position(is)
            .filter(|_| capital(word) || only_form)
    };
    // The longest first: "публичное акционерное общество" is no "АО".
    let spelled = |(at, (_, spelled)): (usize, &(&str, Option<&str>))| {
        let form: Vec<&str> = spelled.as_ref()?.split(' ').collect();
        let here = edge(form.len()).filter(|_| form.len() > 1)?;
        let same = here
            .iter()
            .zip(&form)
            .all(|(word, form)| case_of(word, form));
        same.then_some((at, form.len()))
    };
    let longest = (FORMS.iter().enumerate())
        .filter_map(spelled)
        .max_by_key(|(_, words)| *words);
    longest.or_else(|| Some((one(&edge(1)?[0])?, 1)))
}

/// Whether `word` is the Russian `form` in some case: "обществом".
fn case_of(word: &str, form: &str) -> bool {
    let letters = form.chars().count();
    let stem: String = form.chars().take(letters.saturating_sub(2)).collect();
    match letters > 3 {
        true => word.to_lowercase().starts_with(&stem) && word.chars().count() <= letters + 2,
        false => word.to_lowercase() == form,
    }
}
