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
pub fn carried(
    table: &NamesTable,
    text: &str,
    shown: &[(Range<usize>, NameId)],
    placed: &HashSet<String>,
) -> Vec<HandedAlias> {
    table.handed_aliases(text, shown, placed)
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
/// nothing leaves.
pub fn clipboard(
    table: &NamesTable,
    text: &str,
    placed: &HashSet<String>,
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
            let aliases = carried(table, &replaced, &shown, placed);
            Ok(Replaced {
                count: shown.len(),
                text: replaced,
                aliases,
            })
        }
        left => Err(left),
    }
}
