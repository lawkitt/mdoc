//! A Project's names as the names list reads and changes them: through the
//! door (`mdoc_pii::names`, docs/specs/names.md, The door), the Project's
//! table in the Vault behind it, and the list's rows, computed from the
//! door's names: unused (Decision 34), duplicates (Decisions 25, 75) and
//! merged names with Unmerge (Decision 48).
pub(crate) mod list;
#[cfg(test)]
mod tests;

pub(crate) use mdoc_pii::names::{NameError, NameId, Names};
