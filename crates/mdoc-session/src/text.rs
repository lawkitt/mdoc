//! Shared records: a byte range in a document's text, and a reply restored
//! in place, which the session and the Vault's replies both give.
use mdoc_pii::rules::Reply;
use mdoc_vault::Known;
use std::{collections::BTreeSet, ops::Range};

/// A byte range in UTF-8 text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub start: u64,
    pub end: u64,
}

impl TextRange {
    pub fn of(range: &std::ops::Range<usize>) -> Self {
        Self {
            start: range.start as u64,
            end: range.end as u64,
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

/// A reply restored in place: the restored text, where restored
/// values and unresolved alias-shaped tokens sit in it, and the counts for
/// "N values restored · M unrecognised".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestoredReply {
    pub text: String,
    pub restored: Vec<TextRange>,
    pub unresolved: Vec<TextRange>,
    /// Distinct identities restored.
    pub values: u64,
    /// Distinct unresolved tokens.
    pub unrecognised: u64,
    /// Whether the mapping had identities to restore: Copy and Share are
    /// off without them.
    pub restorable: bool,
}

impl RestoredReply {
    /// `reply` as the user reads it by `known`. Copy and Share follow the
    /// names, so one that says none of them can still be copied.
    pub fn of(known: &mut Known, reply: &Reply) -> Self {
        let project = known.project();
        let restorable = project.names.iter().next().is_some();
        let given = &reply.state.text;
        let voices = project.voices(reply);
        let values: BTreeSet<_> = (voices.iter())
            .map(|voice| project.names.root(voice.number))
            .collect();
        let mut parts: Vec<(Range<usize>, Option<String>)> = (voices.into_iter())
            .map(|voice| (voice.range, Some(voice.words)))
            .collect();
        parts.extend(project.unread(reply).into_iter().map(|range| (range, None)));
        parts.sort_by_key(|(range, _)| range.start);
        let unread: BTreeSet<&str> = (parts.iter())
            .filter(|(_, words)| words.is_none())
            .map(|(range, _)| &given[range.clone()])
            .collect();
        let (values, unrecognised) = (values.len() as u64, unread.len() as u64);
        let (mut text, mut last) = (String::new(), 0);
        let (mut restored, mut unresolved) = (Vec::new(), Vec::new());
        for (range, words) in parts {
            text.push_str(&given[last..range.start]);
            let start = text.len();
            text.push_str(words.as_deref().unwrap_or(&given[range.clone()]));
            let ranges = match words {
                Some(_) => &mut restored,
                None => &mut unresolved,
            };
            ranges.push(TextRange::of(&(start..text.len())));
            last = range.end;
        }
        text.push_str(&given[last..]);
        Self {
            text,
            restored,
            unresolved,
            values,
            unrecognised,
            restorable,
        }
    }
}

/// One replacement: the byte range it replaces and the new text. A change's
/// edits are sorted, don't overlap, and are in the offsets of the text
/// before any of them applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorEdit {
    pub range: TextRange,
    pub text: String,
}
