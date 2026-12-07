//! A Project's names as the names list reads and changes them: through the
//! door (`mdoc_pii::names`, docs/specs/names.md, The door), the Project's
//! table in the Vault behind it, and the list's rows, computed from the
//! door's names: unused (Decision 34), duplicates (Decisions 25, 75) and
//! merged names with Unmerge (Decision 48).
pub(crate) mod list;
#[cfg(test)]
mod tests;

pub(crate) use mdoc_pii::names::{NameError, NameId, Names};

/// `names` one per group, as a door gives them: each shown name not
/// forgotten, its wordings followed by those of the names merged into it.
/// A group with no wording is none.
pub(crate) fn groups(names: &[mdoc_pii::names::NameView]) -> Vec<mdoc_pii::names::NameView> {
    let shown = |name: &mdoc_pii::names::NameView| {
        let mut at = name;
        for _ in 0..names.len() {
            match (at.merged_into.as_deref()).and_then(|id| names.iter().find(|n| n.id == id)) {
                Some(into) => at = into,
                None => break,
            }
        }
        at.id.clone()
    };
    let mut groups: Vec<_> = (names.iter())
        .filter(|name| name.merged_into.is_none() && !name.forgotten)
        .cloned()
        .collect();
    for name in names.iter().filter(|name| name.merged_into.is_some()) {
        let root = shown(name);
        if let Some(group) = groups.iter_mut().find(|group| group.id == root) {
            group.wordings.extend(name.wordings.iter().cloned());
        }
    }
    groups.retain(|group| !group.wordings.is_empty());
    groups
}

/// A name of a review's door as the tests read it: its id, alias,
/// category and earlier aliases, the ids merged into it and its wordings.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Held {
    pub id: String,
    pub alias: String,
    pub category: mdoc_pii::Category,
    pub previous: Vec<String>,
    pub absorbed: Vec<String>,
    pub originals: Vec<std::sync::Arc<str>>,
}

/// The names `review`'s door holds that restore: each not forgotten whose
/// group holds a wording (tests).
#[cfg(test)]
pub(crate) fn held(review: &mdoc_pii::Review) -> Vec<Held> {
    let door = review.names();
    let names = door.names();
    let worded = |name: &mdoc_pii::names::NameView| {
        let root = door
            .shown(&name.id)
            .map_or_else(|| name.id.clone(), |shown| shown.id);
        (names.iter()).any(|other| {
            !other.wordings.is_empty()
                && door
                    .shown(&other.id)
                    .map_or_else(|| other.id.clone(), |s| s.id)
                    == root
        })
    };
    (names.iter())
        .filter(|name| !name.forgotten && worded(name))
        .map(|name| Held {
            id: name.id.clone(),
            alias: name.alias.clone(),
            category: name.category,
            previous: name.earlier.clone(),
            absorbed: (names.iter())
                .filter(|other| other.merged_into.as_ref() == Some(&name.id))
                .map(|other| other.id.clone())
                .collect(),
            originals: (name.wordings.iter()).map(|(_, w)| w.clone()).collect(),
        })
        .collect()
}

/// The identity of `review` called `alias`, one with mentions first, then
/// one whose mentions are kept as written (tests).
#[cfg(test)]
pub(crate) fn called(review: &mdoc_pii::Review, alias: &str) -> Option<u64> {
    let kept = (review.kept_mentions().into_iter()).filter_map(|(_, _, identity)| identity);
    (review.active_identities().into_iter().chain(kept))
        .find(|&identity| review.identity(identity).is_some_and(|i| i.alias == alias))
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
