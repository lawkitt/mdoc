//! AI labels: how a document is named to an AI app. The AI sees the first heading of
//! the reviewed text, else "Document N". A stored title is never read: titles
//! come from file names and are never reviewed, so they can hold real names.
//!
//! - The heading is the first non-empty ATX heading of the text as it
//!   leaves, outside fenced code; its markers trimmed and at most
//!   [`MAX_CHARS`] characters, cut where no alias stands ([`place`]). One
//!   that a cut leaves nothing of is passed over.
//! - A document that is not Ready now is "Document N": its text is not
//!   reviewed, so nothing of it names it.
//! - N is its place among the AI project's listed documents, oldest first,
//!   from 1.
//! - A label equal to one issued before it gets " (2)", " (3)" and on,
//!   until no two labels are the same.
use std::{collections::HashSet, ops::Range};

/// The longest label heading, in characters.
pub(crate) const MAX_CHARS: usize = 80;

/// The heading that names `text`.
pub(crate) fn heading(text: &str) -> Option<Range<usize>> {
    crate::parts::headings(text)
        .map(|(_, heading)| heading.range)
        .find(|range| !range.is_empty())
}

/// The label of the `n`th listed document where no heading names it.
pub(crate) fn numbered(n: usize) -> String {
    format!("Document {n}")
}

/// What of `text` a label shows.
pub(crate) fn cut(text: &str) -> &str {
    match text.chars().count() {
        ..=MAX_CHARS => text,
        _ => text[..place(text, MAX_CHARS - 1)].trim_end(),
    }
}

/// Where to cut `text`, which is longer than `max` characters, to keep at
/// most `max`: after a space in the second half, else before the letters and
/// digits that an alias may end in, as text in Japanese or Chinese has no
/// spaces; 0 where that leaves nothing.
pub(crate) fn place(text: &str, max: usize) -> usize {
    let limit = (text.char_indices().nth(max)).map_or(text.len(), |(at, _)| at);
    let kept = &text[..limit];
    let at_space = (kept.rfind(' '))
        .filter(|&at| kept[..at].chars().count() >= max.div_ceil(2))
        .map(|at| at + 1);
    let in_alias = |c: char| c.is_ascii_alphanumeric() || c == '_';
    at_space.unwrap_or_else(|| kept.trim_end_matches(in_alias).len())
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
        let base = heading.unwrap_or_else(|| numbered(n));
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
