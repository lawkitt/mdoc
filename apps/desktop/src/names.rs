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

/// `table`'s names as a restore map takes them, like a tab's
/// [`mdoc_pii::Review::known_names`]: one per name with a wording, and each
/// name one of those is merged into on the way to the name it shows as,
/// with the ids merged into it. A token restores to its group's primary
/// wording, and a merged name's wording pseudonymizes to its group's alias.
pub(crate) fn known(table: &mdoc_vault::NamesTable) -> Vec<mdoc_pii::restore::ExportedIdentity> {
    use std::collections::HashSet;
    let live = |name: &&mdoc_vault::names::Name| name.wordings.iter().any(Option::is_some);
    let mut kept: HashSet<&str> = HashSet::new();
    for name in table.names.iter().filter(live) {
        kept.insert(&name.id);
        let mut at = name.merged_into.as_deref();
        while let Some(id) = at.filter(|id| kept.insert(id)) {
            at = table
                .name(id)
                .and_then(|other| other.merged_into.as_deref());
        }
    }
    (table.names.iter())
        .filter(|name| kept.contains(name.id.as_str()))
        .map(|name| mdoc_pii::restore::ExportedIdentity {
            id: name.id.clone(),
            absorbed: (table.names.iter())
                .filter(|other| other.merged_into.as_ref() == Some(&name.id))
                .map(|other| other.id.clone())
                .collect(),
            alias: name.alias.clone(),
            previous: name.earlier.clone(),
            category: name.category,
            custom: name.custom,
            originals: (name.wordings.iter().flatten())
                .map(|w| std::sync::Arc::from(w.as_str()))
                .collect(),
        })
        .collect()
}

/// The identity of `review` that shows name `id`: its door keys each
/// identity by the name it shows. It searches the active identities first,
/// then the identities of the mentions kept as written, so a name whose
/// every mention is kept is still found.
pub(crate) fn identity_of(review: &mdoc_pii::Review, id: &str) -> Option<u64> {
    let kept = (review.kept_mentions().into_iter()).filter_map(|(_, _, identity)| identity);
    (review.active_identities().into_iter().chain(kept))
        .find(|&identity| review.identity(identity).is_some_and(|i| i.key == id))
}
