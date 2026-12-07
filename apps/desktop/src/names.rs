//! A Project's names as the names list reads and changes them: through the
//! door (`mdoc_pii::names`, docs/specs/names.md, The door), the Project's
//! table in the Vault behind it, and the list's rows, computed from the
//! door's names: unused (Decision 34), duplicates (Decisions 25, 75) and
//! merged names with Unmerge (Decision 48).
pub(crate) mod list;
#[cfg(test)]
mod tests;

pub(crate) use mdoc_pii::names::{NameError, NameId, Names};

/// `table`'s names, one per group as [`mdoc_vault::NamesTable::exported`]
/// gives them, each with the ids of the names merged into it: an open
/// member follows a merge by them.
pub(crate) fn exported(table: &mdoc_vault::NamesTable) -> Vec<mdoc_pii::restore::ExportedIdentity> {
    let mut groups = table.exported();
    for group in &mut groups {
        group.absorbed = (table.names.iter())
            .filter(|name| !name.forgotten() && name.id != group.id)
            .filter(|name| table.shown_id(&name.id) == Some(group.id.as_str()))
            .map(|name| name.id.clone())
            .collect();
    }
    groups
}

/// The identity of `review` that shows name `id`, one with mentions
/// first: its door keys each identity by the name it shows.
pub(crate) fn identity_of(review: &mdoc_pii::Review, id: &str) -> Option<u64> {
    (review.active_identities().into_iter())
        .find(|&identity| review.identity(identity).is_some_and(|i| i.key == id))
}
