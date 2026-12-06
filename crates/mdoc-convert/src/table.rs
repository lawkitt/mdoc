//! An owner's table as its old mapping starts it
//! (docs/specs/names-converter.md, "The table"), and how an old id reads
//! in it.
use crate::{
    Reason,
    old::{Identity, Mapping},
};
use mdoc_pii::{
    Category,
    names::{NameError, NameId},
    restore::parse_alias,
};
use mdoc_vault::{NamesTable, names::Name};
use std::collections::HashMap;

/// The category a token names.
fn category_of(token: &str) -> Option<Category> {
    Category::ALL.into_iter().find(|c| c.token() == token)
}

/// The table `mapping` starts: each identity a name with its id, alias,
/// earlier aliases, category, custom flag, link and wordings in their
/// order, and `given` kept. A forgotten identity is a forgotten name with
/// one erased slot and no link; any other with no wording has no slot.
/// Decision 74 splits a group of several categories, Decision 79 links to
/// the root a member whose links passed through a split one, and an alias
/// two identities held stays with one (Decision 80).
pub(crate) fn table_of(mapping: &Mapping) -> Result<NamesTable, Reason> {
    let mut table = NamesTable::default();
    for (token, number) in &mapping.given {
        if let Some(category) = category_of(token) {
            table.given.push((category, *number));
        }
    }
    for identity in &mapping.identities {
        let category = category_of(&identity.category)
            .ok_or_else(|| Reason::UnknownCategory(identity.category.clone()))?;
        let forgotten = mapping.is_forgotten(identity);
        table.names.push(Name {
            id: identity.id.clone(),
            alias: identity.alias.clone(),
            custom: identity.custom,
            earlier: identity.previous.clone(),
            category,
            wordings: match forgotten {
                true => vec![None],
                false => identity.originals.iter().cloned().map(Some).collect(),
            },
            merged_into: match forgotten {
                true => None,
                false => link(mapping, identity),
            },
            changed: 0,
        });
    }
    one_holder_per_alias(&mut table).map_err(Reason::Names)?;
    Ok(table)
}

/// `identity`'s link in the table: none for a member of another category
/// than its root's (Decision 74); the root for one of its category whose
/// links passed through such a member (Decision 79); else its own.
fn link(mapping: &Mapping, identity: &Identity) -> Option<NameId> {
    let path = mapping.path(identity);
    let root = path.last()?;
    if identity.category != root.category {
        return None;
    }
    match path.iter().any(|on| on.category != root.category) {
        true => Some(root.id.clone()),
        false => identity.merged_into.clone(),
    }
}

/// Decision 80: an alias two identities held stays with the one whose
/// current alias it is, else with the earliest; the others lose it. One
/// that loses its current alias takes the next generated one; when none
/// is left, [`NameError::NoAlias`].
fn one_holder_per_alias(table: &mut NamesTable) -> Result<(), NameError> {
    let mut aliases: Vec<String> = Vec::new();
    for name in &table.names {
        for alias in std::iter::once(&name.alias).chain(&name.earlier) {
            if !aliases.contains(alias) {
                aliases.push(alias.clone());
            }
        }
    }
    let mut lost: Vec<usize> = Vec::new();
    for alias in aliases {
        let holders: Vec<usize> = (0..table.names.len())
            .filter(|&at| {
                let name = &table.names[at];
                name.alias == alias || name.earlier.contains(&alias)
            })
            .collect();
        let Some(&earliest) = holders.first().filter(|_| holders.len() > 1) else {
            continue;
        };
        let keeper = (holders.iter().copied())
            .find(|&holder| table.names[holder].alias == alias)
            .unwrap_or(earliest);
        for holder in holders.into_iter().filter(|&holder| holder != keeper) {
            let name = &mut table.names[holder];
            name.earlier.retain(|held| *held != alias);
            if name.alias == alias && !lost.contains(&holder) {
                lost.push(holder);
            }
        }
    }
    for at in lost {
        let category = table.names[at].category;
        // Past the last number every alias is held or was: the owner stays
        // as stored.
        let alias = (table.next_alias(category)).ok_or(NameError::NoAlias(category))?;
        if let Some((category, number)) = parse_alias(&alias) {
            match table.given.iter_mut().find(|(c, _)| *c == category) {
                Some((_, given)) => *given = (*given).max(number),
                None => table.given.push((category, number)),
            }
        }
        let name = &mut table.names[at];
        name.alias = alias;
        name.custom = false;
    }
    Ok(())
}

/// How an old id reads in the table: its own identity's, else the one it
/// is folded into ("An id `folded` into an identity reads as that
/// identity's").
#[derive(Clone, Debug, Default)]
pub(crate) struct Ids {
    folded: HashMap<String, NameId>,
    own: Vec<NameId>,
}

impl Ids {
    pub fn of(mapping: &Mapping) -> Self {
        let mut folded: HashMap<String, NameId> = HashMap::new();
        for identity in &mapping.identities {
            for id in identity.ids().skip(1) {
                (folded.entry(id.clone())).or_insert_with(|| identity.id.clone());
            }
        }
        // A record left with no wording that a new id replaced gives way to
        // that one (`Mapping::bound`); any other reads as itself.
        let own: Vec<NameId> = (mapping.identities.iter())
            .filter(|i| !(i.originals.is_empty() && folded.contains_key(&i.id)))
            .map(|i| i.id.clone())
            .collect();
        folded.retain(|id, _| !own.contains(id));
        Self { folded, own }
    }

    /// The id `id` reads as; `None` for one the mapping never knew.
    pub fn known(&self, id: &str) -> Option<NameId> {
        match self.own.iter().any(|own| own == id) {
            true => Some(id.to_string()),
            false => self.folded.get(id).cloned(),
        }
    }

    /// [`Self::known`], else `id` itself.
    pub fn read(&self, id: &str) -> NameId {
        self.known(id).unwrap_or_else(|| id.to_string())
    }
}
