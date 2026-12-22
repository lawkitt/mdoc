//! Changes to a Project's own fields: its name, its lists, the categories it
//! skips and the merge hints dismissed in it.
use mdoc_store::lists::ListChanges;
use mdoc_vault::{Project, Vault, VaultError};

/// One change an app makes to a Project. Each is its own write, made
/// to the record as the Vault holds it under its write lock: a change
/// another window wrote meanwhile stays, though the record is written whole
/// (names-actions.md, Ordering).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectChange {
    Name(String),
    /// A member's Keeps and marks since its last save.
    Lists(ListChanges),
    /// The Project page's Remove on an Always (`always`) or Never entry.
    Unlist {
        always: bool,
        wording: String,
    },
    /// Forget's wordings leave the Always and Never lists too (#1743
    /// item 7).
    Forget(Vec<String>),
    /// A category switched off (`skipped`), or back on.
    Skip {
        token: String,
        skipped: bool,
    },
    /// A merge hint a member dismissed, by its two names' ids.
    DismissHint(String, String),
}

impl ProjectChange {
    /// Make the change to `project`. Returns whether it changed.
    pub fn apply(&self, project: &mut Project) -> bool {
        match self {
            Self::Name(name) => {
                let changed = project.name != *name;
                project.name.clone_from(name);
                changed
            }
            Self::Lists(changes) => project.lists.apply(changes),
            Self::Unlist {
                always: true,
                wording,
            } => project.lists.remove_always(wording),
            Self::Unlist {
                always: false,
                wording,
            } => project.lists.remove_never(wording),
            Self::Forget(wordings) => wordings.iter().fold(false, |changed, wording| {
                let always = project.lists.remove_always(wording);
                project.lists.remove_never(wording) | always | changed
            }),
            Self::Skip { token, skipped } => {
                if project.skip.contains(token) == *skipped {
                    return false;
                }
                match skipped {
                    true => project.skip.push(token.clone()),
                    false => project.skip.retain(|s| s != token),
                }
                true
            }
            Self::DismissHint(from, into) => project.dismiss_hint(from, into),
        }
    }
}

/// Make `change` to Project `id` on the record read under the write lock:
/// what another window changed meanwhile stays. Its record as the Vault
/// holds it now (`None`: it is gone), and why the change was not written: a
/// change that failed is left out of the record, so it can be made again.
pub fn change(
    vault: &Vault,
    id: &str,
    change: &ProjectChange,
) -> (Option<Project>, Option<VaultError>) {
    match vault.update_project(id, |stored| {
        change.apply(stored);
    }) {
        Ok(stored) => (Some(stored), None),
        Err(VaultError::NotFound { .. }) => (None, None),
        Err(error) => (vault.project(id).ok(), Some(error)),
    }
}
