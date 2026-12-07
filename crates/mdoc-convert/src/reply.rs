//! What an old reply's tokens and a Project's dismissed hints name, as
//! ids of the owner's table (docs/specs/names-converter.md).
use crate::{
    old::{self, Mapping, Reply},
    table::Ids,
};
use mdoc_pii::{
    Category,
    names::NameId,
    restore::{ExportedIdentity, RestoreMap},
};
use mdoc_vault::NamesTable;
use std::{ops::Range, sync::Arc};

/// A reply's alias tokens, each with the name it reads; `None`: it names
/// no one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyNames {
    pub reply: String,
    pub tokens: Vec<(Range<usize>, Option<NameId>)>,
}

/// The name a binding's identity id is in `table`: the identity of that
/// id, else the one it is folded into, else (the mapping gone, on a retry)
/// the id itself; `None` when the table has none.
fn bound(id: &str, ids: &Ids, table: &NamesTable) -> Option<NameId> {
    Some(ids.read(id)).filter(|id| table.name(id).is_some())
}

/// `reply`'s tokens with their names: those it saved, through their
/// bindings, or, saved since #1595, through the id each names; for one
/// saved without tokens, its text read once, alias by
/// alias, against its bindings, as v0.4.0 restored it.
pub(crate) fn reply_names(
    reply: &Reply,
    mapping: &Mapping,
    ids: &Ids,
    table: &NamesTable,
) -> ReplyNames {
    let named = |binding: Option<usize>| {
        let binding = reply.bindings.get(binding?)?;
        bound(&binding.identity, ids, table)
    };
    let tokens = match &reply.tokens {
        Some(tokens) => (tokens.iter())
            .map(|token| {
                let name = match &token.name {
                    Some(id) => bound(id, ids, table),
                    None => named(token.binding),
                };
                (token.start..token.end, name)
            })
            .collect(),
        None => {
            // One entry per binding whose group holds a wording, its alias
            // its only one: as the old reader, with the wordings of the
            // group the bound identity shows as (`export_of`), a merged
            // one's included. A binding to a forgotten name gives the
            // matcher no wording to read a zone's check digit by: its alias
            // is matched as written.
            let mut entered: Vec<usize> = Vec::new();
            let entries = (reply.bindings.iter().enumerate())
                .filter_map(|(at, binding)| {
                    let identity =
                        (ids.known(&binding.identity)).and_then(|id| mapping.identity(&id));
                    let originals: Vec<Arc<str>> = (identity.into_iter())
                        .flat_map(|i| mapping.group_wordings(i))
                        .map(Arc::from)
                        .collect();
                    if originals.is_empty() {
                        return None;
                    }
                    let category = identity
                        .and_then(|i| Category::ALL.into_iter().find(|c| c.token() == i.category))
                        .unwrap_or(Category::Person);
                    entered.push(at);
                    Some(ExportedIdentity {
                        id: binding.identity.clone(),
                        absorbed: Vec::new(),
                        alias: binding.alias.clone(),
                        previous: Vec::new(),
                        category,
                        custom: binding.custom,
                        originals,
                    })
                })
                .collect();
            let map = RestoreMap::new(entries);
            (map.tokens(&reply.markdown).into_iter())
                .map(|token| {
                    let binding = match token.identity {
                        Some(entry) => entered.get(entry).copied(),
                        None => (reply.bindings.iter())
                            .position(|b| b.alias == reply.markdown[token.range.clone()]),
                    };
                    (token.range, named(binding))
                })
                .collect()
        }
    };
    ReplyNames {
        reply: reply.id.clone(),
        tokens,
    }
}

/// A Project's dismissed hints as pairs of ids: each wording read as the
/// name whose primary wording it was, a merged one's included; a pair that
/// names no two names is dropped, so no wording stays. Pairs stored by id
/// stay, once each.
pub(crate) fn hint_ids(
    hints: &[(String, String)],
    stored: &[(String, String)],
    mapping: &Mapping,
    table: &NamesTable,
) -> Vec<(NameId, NameId)> {
    // The one name whose own primary wording it is, merged or not, as a
    // name keeps its own wordings; else the group whose primary wording it
    // is: its root's first, as `export_of` read it.
    let primary_of = |wording: &str| -> Option<NameId> {
        let own: Vec<&old::Identity> = (mapping.identities.iter())
            .filter(|i| i.originals.first().is_some_and(|first| first == wording))
            .collect();
        let found = match own.as_slice() {
            [one] => *one,
            _ => (mapping.identities.iter())
                .filter(|i| mapping.root(i).id == i.id)
                .filter(|root| !mapping.is_forgotten(root))
                .find(|root| mapping.group_wordings(root).first() == Some(&wording))?,
        };
        table.name(&found.id).map(|name| name.id.clone())
    };
    let mut pairs: Vec<(NameId, NameId)> = Vec::new();
    let mut add = |pair: (NameId, NameId)| {
        let (a, b) = (&pair.0, &pair.1);
        let seen = (pairs.iter()).any(|(x, y)| (x == a && y == b) || (x == b && y == a));
        if a != b && !seen {
            pairs.push(pair);
        }
    };
    for pair in stored {
        add(pair.clone());
    }
    for (a, b) in hints {
        if let (Some(a), Some(b)) = (primary_of(a), primary_of(b)) {
            add((a, b));
        }
    }
    pairs
}
