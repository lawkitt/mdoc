//! AI labels: how a document is named to an AI app (#1091, "Decided for
//! Milestone 2"; #1164 Decision 22). The AI sees the first heading of the
//! reviewed text, else "Document N". A stored title is never read: titles
//! come from file names and are never reviewed, so they can hold real names.
//!
//! - The heading is the first non-empty ATX heading of the text that just
//!   passed the check, after its note, outside fenced code; its markers
//!   trimmed and at most [`MAX_CHARS`] characters, cut where no alias
//!   stands ([`place`]). One that a cut leaves nothing of is passed over.
//! - A document that is not Ready now is "Document N": its text is not
//!   reviewed, so nothing of it names it.
//! - N is its place among the AI project's listed documents, oldest first,
//!   from 1.
//! - A label equal to one issued before it gets " (2)", " (3)" and on,
//!   until no two labels are the same.
use std::collections::HashSet;

/// The longest label heading, in characters.
pub(crate) const MAX_CHARS: usize = 80;
/// The longest alias a name takes, in characters.
const MAX_ALIAS: usize = 128;

/// The label heading of `body`, the text after the note: its first
/// non-empty heading, cut to [`MAX_CHARS`].
pub(crate) fn heading(body: &str) -> Option<String> {
    crate::parts::headings(body)
        .map(|(_, heading)| heading.text)
        .find(|text| !text.is_empty())
}

/// `text` at most `max` characters: cut at a [`place`], with "…"; empty
/// where the cut leaves nothing.
pub(crate) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    match text[..place(text, max - 1)].trim_end() {
        "" => String::new(),
        kept => format!("{kept}…"),
    }
}

/// Where to cut `text`, which is longer than `max` characters, to keep at
/// most `max`: after a space where one is in the second half, else at the
/// last character that splits no alias (#2066), as text in Japanese or
/// Chinese has no spaces; 0 where there is none.
pub(crate) fn place(text: &str, max: usize) -> usize {
    let limit = (text.char_indices().nth(max)).map_or(text.len(), |(at, _)| at);
    let kept = &text[..limit];
    let at_space = (kept.rfind(' '))
        .filter(|&at| kept[..at].chars().count() >= max.div_ceil(2))
        .map(|at| at + 1);
    at_space.unwrap_or_else(|| {
        std::iter::once(limit)
            .chain(kept.char_indices().rev().map(|(at, _)| at))
            .find(|&at| !splits_alias(text, at))
            .unwrap_or(0)
    })
}

/// Whether a cut of `text` at `at` could split an alias, or leave a part of
/// a word that reads as one ("BUYERS" as `BUYER`). An alias, generated or
/// custom, is ASCII letters, digits, `_` and `-`, and ends where no letter
/// or digit of any script follows: so a cut inside a run of those, or
/// between one and a letter or digit beside it, could, but deep in a word
/// longer than any alias. Told by the characters alone, not by the
/// Project's names.
fn splits_alias(text: &str, at: usize) -> bool {
    let in_alias = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c.is_numeric();
    let in_word = |c: char| c.is_alphanumeric() || in_alias(c);
    let (before, after) = text.split_at(at);
    let (Some(a), Some(b)) = (before.chars().next_back(), after.chars().next()) else {
        return false;
    };
    let word = |c: &char| in_word(*c) && *c != '-';
    let deep = || {
        before.chars().rev().take(MAX_ALIAS).filter(word).count() == MAX_ALIAS
            && after.chars().take(MAX_ALIAS).filter(word).count() == MAX_ALIAS
    };
    in_word(a) && in_word(b) && (in_alias(a) || in_alias(b)) && !deep()
}

/// Labels handed out so far, so that no two are the same.
#[derive(Default)]
pub(crate) struct Labels {
    issued: HashSet<String>,
}

impl Labels {
    /// The label of the `n`th listed document, with `heading` if it is Ready
    /// and has one: " (2)", " (3)" and on until it is one not issued yet.
    pub(crate) fn next(&mut self, n: usize, heading: Option<String>) -> String {
        let base = heading.unwrap_or_else(|| format!("Document {n}"));
        let mut label = base.clone();
        let mut repeat = 1;
        while self.issued.contains(&label) {
            repeat += 1;
            label = format!("{base} ({repeat})");
        }
        self.issued.insert(label.clone());
        label
    }
}
