//! The names list's rows, computed from the door's names: one row per group
//! that shows, with its linked names, whether any document uses it
//! (Decision 34), and the groups apart from it that hold one of its
//! wordings (Decision 25), whatever their category (Decision 75).
use mdoc_pii::names::{NameId, NameView};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The name the group shows as; the row's actions pass it.
    pub(crate) name: NameView,
    /// The names linked into it, each with its Separate (Decision 48).
    pub(crate) members: Vec<NameView>,
    /// No document of the owner refers to any name of the group.
    pub(crate) unused: bool,
    pub(crate) duplicates: Vec<Duplicate>,
}

/// Another group that shows apart and holds `wording` too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Duplicate {
    pub(crate) other: NameView,
    pub(crate) wording: Arc<str>,
}

impl Row {
    /// The group's wordings, the shown name's first.
    pub(crate) fn wordings(&self) -> impl Iterator<Item = &Arc<str>> {
        std::iter::once(&self.name)
            .chain(&self.members)
            .flat_map(|n| n.wordings.iter().map(|(_, w)| w))
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &NameId> {
        std::iter::once(&self.name.id).chain(self.members.iter().map(|m| &m.id))
    }
}

/// The rows of `names`, in creation order of the names they show as;
/// forgotten names have none.
pub(crate) fn rows(names: &[NameView], in_use: &HashSet<NameId>) -> Vec<Row> {
    let by_id: HashMap<&str, &NameView> = names.iter().map(|n| (n.id.as_str(), n)).collect();
    let shown = |name: &NameView| -> String {
        let mut at = name;
        let mut seen = HashSet::new();
        while !at.forgotten
            && let Some(next) = at.merged_into.as_deref().and_then(|id| by_id.get(id))
            && seen.insert(at.id.as_str())
        {
            at = next;
        }
        at.id.clone()
    };
    let mut rows: Vec<Row> = (names.iter())
        .filter(|n| !n.forgotten && shown(n) == n.id)
        .map(|root| Row {
            name: root.clone(),
            members: (names.iter())
                .filter(|n| n.id != root.id && !n.forgotten && shown(n) == root.id)
                .cloned()
                .collect(),
            unused: false,
            duplicates: Vec::new(),
        })
        .collect();
    for row in &mut rows {
        let used = row.ids().any(|id| in_use.contains(id));
        row.unused = !used;
    }
    let heads: Vec<NameView> = rows.iter().map(|r| r.name.clone()).collect();
    let wordings: Vec<Vec<Arc<str>>> = (rows.iter())
        .map(|r| r.wordings().cloned().collect())
        .collect();
    for (i, row) in rows.iter_mut().enumerate() {
        row.duplicates = (wordings.iter().enumerate())
            .filter(|(j, _)| *j != i)
            .filter_map(|(j, theirs)| {
                let wording = wordings[i].iter().find(|w| theirs.contains(w))?;
                Some(Duplicate {
                    other: heads[j].clone(),
                    wording: wording.clone(),
                })
            })
            .collect();
    }
    rows
}
