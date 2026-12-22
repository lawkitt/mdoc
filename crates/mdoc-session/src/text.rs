//! Shared records: a byte range in a document's text, and a reply restored
//! in place, which the session and the Vault's replies both give.
#[cfg(test)]
use std::collections::HashMap;

#[cfg(test)]
use mdoc_pii::names::NameView;
#[cfg(test)]
use mdoc_pii::restore::RestoreMap;
use mdoc_pii::restore::RestoredText;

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
}

/// A reply restored in place: the restored text, where restored
/// values and unresolved alias-shaped tokens sit in it, and the counts for
/// "N values restored · M unrecognised".
#[derive(Clone, Debug, PartialEq)]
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
    /// `reply` restored from a table's names. An alias as written names
    /// the name whose alias it is, even where it also reads as another's
    /// generated alias (`PERSON-2` custom for one, `PERSON_2` for another),
    /// and stays as written when that name is forgotten; any other token
    /// reads as the map reads it.
    #[cfg(test)]
    pub(crate) fn of_names(names: Vec<NameView>, reply: &str) -> Self {
        let mut spelled: HashMap<String, String> = HashMap::new();
        for name in &names {
            (spelled.entry(name.alias.clone())).or_insert_with(|| name.id.clone());
        }
        let map = RestoreMap::from_names(names);
        let at: HashMap<&str, usize> = (map.names().iter().enumerate())
            .map(|(index, identity)| (identity.id.as_str(), index))
            .collect();
        let read: Vec<_> = (map.tokens(reply).into_iter())
            .map(|token| {
                let index = match reply.get(token.range.clone()).and_then(|t| spelled.get(t)) {
                    Some(id) => at.get(id.as_str()).copied(),
                    None => token.identity,
                };
                (token.range, index)
            })
            .collect();
        Self::from_restored(map.restore_read(reply, &read), !map.is_empty())
    }

    /// A restoration already made; `restorable` as for [`Self::of`].
    pub(crate) fn from_restored(restored: RestoredText, restorable: bool) -> Self {
        Self {
            restored: restored
                .restored
                .iter()
                .map(|(r, _)| TextRange::of(r))
                .collect(),
            unresolved: restored.unresolved.iter().map(TextRange::of).collect(),
            values: restored.values as u64,
            unrecognised: restored
                .unresolved
                .iter()
                .filter_map(|range| restored.text.get(range.clone()))
                .collect::<std::collections::HashSet<_>>()
                .len() as u64,
            restorable,
            text: restored.text,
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
