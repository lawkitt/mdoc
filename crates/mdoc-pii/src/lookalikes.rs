//! Letters that look alike in Latin and in Cyrillic: nobody sees which one a
//! text has.
use std::{borrow::Cow, ops::Range};
use unicode_normalization::char::is_combining_mark;

/// Each such letter, Latin and Cyrillic.
pub const LOOKALIKES: [(char, char); 20] = [
    ('A', 'А'),
    ('B', 'В'),
    ('C', 'С'),
    ('E', 'Е'),
    ('H', 'Н'),
    ('K', 'К'),
    ('M', 'М'),
    ('O', 'О'),
    ('P', 'Р'),
    ('T', 'Т'),
    ('X', 'Х'),
    ('Y', 'У'),
    ('a', 'а'),
    ('c', 'с'),
    ('e', 'е'),
    ('k', 'к'),
    ('o', 'о'),
    ('p', 'р'),
    ('x', 'х'),
    ('y', 'у'),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    Latin,
    Cyrillic,
}

/// Which of the two scripts a letter is of.
pub(crate) fn script(c: char) -> Option<Script> {
    match c {
        '\u{0400}'..='\u{052F}' => Some(Script::Cyrillic),
        c if !c.is_alphabetic() => None,
        c if c.is_ascii() || matches!(c, '\u{00C0}'..='\u{024F}') => Some(Script::Latin),
        _ => None,
    }
}

/// The letter that looks like `c` in the other script.
fn other(c: char) -> Option<char> {
    LOOKALIKES.iter().find_map(|&(latin, cyrillic)| match c {
        c if c == latin => Some(cyrillic),
        c if c == cyrillic => Some(latin),
        _ => None,
    })
}

/// How a word of letters of both scripts reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mixed {
    /// As one word where its letters say of which script.
    Sure,
    /// As one word also where they may.
    Whole,
    /// As it is written: parted where the scripts meet.
    Written,
}

/// The script of `letters`, a run of letters of both: that of those which look
/// like none of the other, None if both have such. [`Mixed::Whole`] ones also
/// have one where neither script has such a letter ("TАМАРА", which is
/// Cyrillic or Latin), and where what is Cyrillic in a Latin word may be a
/// Russian ending ("Smithу", to Smith).
pub(crate) fn one_script(letters: &str, mixed: Mixed) -> Option<Script> {
    let letters = || (letters.chars().filter(|c| !is_combining_mark(*c))).map(|c| (c, script(c)));
    let has = |is: Script| letters().any(|(_, script)| script == Some(is));
    if mixed == Mixed::Written
        || !has(Script::Latin)
        || !has(Script::Cyrillic)
        || letters().any(|(_, s)| s.is_none())
    {
        return None;
    }
    let own = |is: Script| letters().any(|(c, script)| script == Some(is) && other(c).is_none());
    let ending = || {
        let mut rest = letters().skip_while(|(_, script)| *script == Some(Script::Latin));
        rest.all(|(_, script)| script == Some(Script::Cyrillic))
    };
    let whole = mixed == Mixed::Whole;
    match (own(Script::Latin), own(Script::Cyrillic)) {
        (true, false) => (whole || !ending()).then_some(Script::Latin),
        (false, true) => Some(Script::Cyrillic),
        (false, false) => whole.then_some(Script::Cyrillic),
        (true, true) => None,
    }
}

/// Whether `letters` read as one word of either script: "TАМАРА".
pub(crate) fn either(letters: &str, mixed: Mixed) -> bool {
    mixed == Mixed::Whole
        && letters
            .chars()
            .all(|c| is_combining_mark(c) || other(c).is_some())
        && one_script(letters, mixed).is_some()
}

/// The runs of letters in `text`.
fn runs(text: &str) -> impl Iterator<Item = Range<usize>> {
    let letter = |c: char| c.is_alphabetic() || is_combining_mark(c);
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find(letter)?;
        let end = text[start..].find(|c| !letter(c));
        from = end.map_or(text.len(), |end| start + end);
        Some(start..from)
    })
}

/// `text` with each word of both scripts in [`one_script`]: "Cмирнова" with a
/// Latin "C" as "Смирнова".
pub(crate) fn unmixed(text: &str, mixed: Mixed) -> Cow<'_, str> {
    let mut read = String::new();
    let mut done = 0;
    for run in runs(text) {
        let Some(is) = one_script(&text[run.clone()], mixed) else {
            continue;
        };
        read += &text[done..run.start];
        read.extend(text[run.clone()].chars().map(|c| match script(c) {
            Some(own) if own != is => other(c).unwrap_or(c),
            _ => c,
        }));
        done = run.end;
    }
    match done {
        0 => Cow::Borrowed(text),
        _ => Cow::Owned(read + &text[done..]),
    }
}

/// `word`, which is Cyrillic, in Latin letters, if each looks like one.
pub(crate) fn as_latin(word: &str) -> Option<String> {
    let latin = |c: char| match script(c) {
        Some(Script::Cyrillic) => other(c),
        _ => Some(c),
    };
    word.chars().map(latin).collect()
}

/// Whether `text` has a word of both scripts.
pub(crate) fn mixed(text: &str) -> bool {
    let has = |run: &str, is: Script| run.chars().any(|c| script(c) == Some(is));
    runs(text).any(|run| {
        let run = &text[run];
        has(run, Script::Latin) && has(run, Script::Cyrillic)
    })
}
