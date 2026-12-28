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

/// The script of `letters`, a run of letters of both: that of those which look
/// like none of the other, None if both have such. `alike` where it may be:
/// neither script has such a letter ("TАМАРА"), or what is Cyrillic in a Latin
/// word may be a Russian ending ("Smithу", to Smith).
pub(crate) fn one_script(letters: &str, alike: Option<Script>) -> Option<Script> {
    let letters = || (letters.chars().filter(|c| !is_combining_mark(*c))).map(|c| (c, script(c)));
    let has = |is: Script| letters().any(|(_, script)| script == Some(is));
    if !has(Script::Latin) || !has(Script::Cyrillic) || letters().any(|(_, s)| s.is_none()) {
        return None;
    }
    let own = |is: Script| letters().any(|(c, script)| script == Some(is) && other(c).is_none());
    let ending = || {
        let mut rest = letters().skip_while(|(_, script)| *script == Some(Script::Latin));
        rest.all(|(_, script)| script == Some(Script::Cyrillic))
    };
    match (own(Script::Latin), own(Script::Cyrillic)) {
        (true, false) if ending() => alike.filter(|is| *is == Script::Latin),
        (true, false) => Some(Script::Latin),
        (false, true) => Some(Script::Cyrillic),
        (false, false) => alike,
        (true, true) => None,
    }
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
pub(crate) fn unmixed(text: &str, alike: Option<Script>) -> Cow<'_, str> {
    let mut read = String::new();
    let mut done = 0;
    for run in runs(text) {
        let Some(is) = one_script(&text[run.clone()], alike) else {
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

/// Where the scripts meet inside `word`.
pub(crate) fn seams(word: &str) -> impl Iterator<Item = usize> {
    let letters = || (word.char_indices()).filter_map(|(at, c)| Some((at, script(c)?)));
    (letters().zip(letters().skip(1)))
        .filter(|((_, one), (_, next))| one != next)
        .map(|(_, (at, _))| at)
}
