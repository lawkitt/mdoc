//! Changes to a Project's own fields: its name, the categories it
//! skips and the names the user said are two.
use mdoc_pii::rules::Number;
use mdoc_vault::{Project, Vault, VaultError};

/// One change an app makes to a Project. Each is its own write, made
/// to the record as the Vault holds it under its write lock: a change
/// another window wrote meanwhile stays, though the record is written whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectChange {
    Name(String),
    /// Categories switched off (`skipped`), or back on.
    Skip {
        tokens: Vec<String>,
        skipped: bool,
    },
    /// The names of each pair are two, or mdoc may ask about them again.
    Apart {
        pairs: Vec<(Number, Number)>,
        apart: bool,
    },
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
            Self::Skip { tokens, skipped } => {
                let before = project.skip.len();
                project.skip.retain(|token| !tokens.contains(token));
                if *skipped {
                    project.skip.extend(tokens.iter().cloned());
                }
                project.skip.len() != before
            }
            Self::Apart { pairs, apart } => {
                let before = project.dismissed.len();
                for (a, b) in pairs {
                    match apart {
                        true => project.dismiss(*a, *b),
                        false => project.ask_again(*a, *b),
                    };
                }
                project.dismissed.len() != before
            }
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
