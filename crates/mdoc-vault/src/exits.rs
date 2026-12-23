//! What leaves at an exit, as a pure function of a table (#1955 decisions
//! 7, 8 and 11; docs/specs/names-replies.md, What was handed out): the
//! aliases a text carries, and Replace Known Names in Clipboard's text.
//! [`crate::Vault::exit`] runs them under the write lock and records what
//! they give; a document not saved yet runs them over its own table and
//! keeps the record for its first save.
use crate::{
    names::{NamesTable, TableReplies},
    records::HandedAlias,
};
use mdoc_pii::{
    names::NameId,
    restore::{Marks, RestoreMap, unmarked},
};
use std::{collections::HashSet, ops::Range};

/// The aliases `text` carries, each once in the order it gives them, with
/// the name each reads in `table`: those at `shown`, the replaced
/// occurrences and the name each stands for, then each other alias of a
/// name written out exactly and `placed`, one the document's own review
/// shows (`mdoc_pii::Review::placed_aliases`). What an exit's record holds.
///
/// `before`: what the document's exits before this one handed out. An alias
/// of no one's by which one of them named the person who has it still, or
/// had it before a rename and no other name ever did, means them, as after
/// a cut and a paste of it: left out. Told as the text leaves, never at a
/// later write, which another exit may come before.
pub fn carried<'a>(
    table: &NamesTable,
    text: &str,
    shown: &[(Range<usize>, NameId)],
    placed: &HashSet<String>,
    before: impl IntoIterator<Item = &'a HandedAlias>,
) -> Vec<HandedAlias> {
    let mut handed = table.handed_aliases(text, shown, placed);
    // Forgotten names hold theirs too, and merged ones.
    let only = |id: &str, alias: &str| {
        let mut holders = (table.names.iter())
            .filter(|name| name.alias == alias || name.earlier.iter().any(|held| held == alias));
        holders.next().is_some_and(|name| name.id == id) && holders.next().is_none()
    };
    let named: HashSet<&str> = (before.into_iter())
        .filter(|was| {
            (was.name.as_deref().and_then(|id| table.name(id))).is_some_and(|name| {
                !name.forgotten && (name.alias == was.alias || only(&name.id, &was.alias))
            })
        })
        .map(|was| was.alias.as_str())
        .collect();
    handed.retain(|alias| alias.name.is_some() || !named.contains(alias.alias.as_str()));
    handed
}

/// An exit of a document not saved yet, kept for its first save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    /// The Project the document was in as the text left; `None` for none,
    /// whichever it has joined since: an alias of its own table then is not
    /// one of that Project's (reader AA on #2027, AA5).
    pub project: Option<String>,
    pub aliases: Vec<HandedAlias>,
}

/// What Replace Known Names in Clipboard gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub text: String,
    /// How many wordings it replaced.
    pub count: usize,
    pub aliases: Vec<HandedAlias>,
}

/// Replace Known Names in Clipboard over `table` (#1955 Q3): `text` with
/// each wording `table` knows replaced by its name's alias, and the aliases
/// it carries, those it wrote and those `placed` in the document; or, while
/// a known word stays written out that no replacement covers, how many, and
/// nothing leaves. `before` as [`carried`] takes it.
pub fn clipboard<'a>(
    table: &NamesTable,
    text: &str,
    placed: &HashSet<String>,
    before: impl IntoIterator<Item = &'a HandedAlias>,
) -> Result<Replaced, usize> {
    let map = RestoreMap::from_names(table.views());
    let (replaced, at) = map.pseudonymized(text);
    let marks = Marks {
        replaced: (at.iter())
            .map(|(range, wording, _)| (range.clone(), wording.as_str()))
            .collect(),
        excused: Vec::new(),
    };
    match unmarked(&replaced, &map, &marks) {
        0 => {
            let shown: Vec<(Range<usize>, NameId)> =
                (at.into_iter()).map(|(range, _, id)| (range, id)).collect();
            let aliases = carried(table, &replaced, &shown, placed, before);
            Ok(Replaced {
                count: shown.len(),
                text: replaced,
                aliases,
            })
        }
        left => Err(left),
    }
}
