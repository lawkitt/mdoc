//! A Project's names list through the Vault's table (#1642): every name by
//! id, and the list's actions, each one transaction of the table's door
//! for no document (docs/specs/names.md, The door). A refused action
//! changes nothing and says why.
use super::Vault;
use crate::{
    CoreError,
    document_session::{Category, is_session_key},
};
use mdoc_pii::names::{NameError, NameView, Names};
use mdoc_vault::{Owner, VaultError, VaultNames};
use std::sync::Arc;

/// One name of a Project's table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableName {
    pub id: String,
    pub alias: String,
    pub category: Category,
    /// The alias was chosen, not given.
    pub custom: bool,
    /// The wordings it stands for, not erased, the first one restore puts
    /// back first; none once forgotten.
    pub wordings: Vec<String>,
    /// The name it is linked into, which it shows as (Decision 15).
    pub merged_into: Option<String>,
    pub forgotten: bool,
}

impl From<NameView> for TableName {
    fn from(name: NameView) -> Self {
        // One an Undo handed back is nobody's (Q5 on #1961).
        let wordings = (name.wordings.iter())
            .filter(|(id, _)| name.held(id) != Some(mdoc_pii::names::Held::TakenBack))
            .map(|(_, wording)| wording.to_string())
            .collect();
        Self {
            id: name.id,
            alias: name.alias,
            category: name.category.into(),
            custom: name.custom,
            wordings,
            merged_into: name.merged_into,
            forgotten: name.forgotten,
        }
    }
}

/// Why the names refused an action: it changed nothing. Named apart from
/// the app's own `NameRefusal`, which Swift's tests would find ambiguous.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TableRefusal {
    /// Another name holds the alias, or held it (Decision 27).
    #[error("{alias} is another name's alias, given to it or used before.")]
    AliasHeld { alias: String, by: String },
    #[error("An alias starts with a letter and holds only letters, digits, - and _.")]
    InvalidAlias,
    /// A custom alias that reads as a generated one, or holds one.
    #[error("An alias may not look like one mdoc gives, such as PERSON_1 or NAME_P1.")]
    GeneratedAlias,
    /// Merge across categories: `category` is the other name's.
    #[error("That name's category is another one.")]
    OtherCategory { category: Category },
    /// The name changed under the action: merged, forgotten, gone or in
    /// one group already.
    #[error("That name changed meanwhile.")]
    Changed,
    /// The Project is gone.
    #[error("This Project is no longer in the Vault.")]
    Gone,
    /// Reading or writing the table failed.
    #[error("{message}")]
    Store { message: String },
}

impl From<NameError> for TableRefusal {
    fn from(error: NameError) -> Self {
        match error {
            NameError::AliasHeld { alias, by } => Self::AliasHeld { alias, by },
            NameError::InvalidAlias => Self::InvalidAlias,
            NameError::GeneratedAlias => Self::GeneratedAlias,
            NameError::Gone => Self::Gone,
            NameError::Store(message) => Self::Store { message },
            // Its category is filled in by `merge_name`, which knows it.
            NameError::OtherCategory => Self::OtherCategory {
                category: Category::Other,
            },
            _ => Self::Changed,
        }
    }
}

impl From<VaultError> for TableRefusal {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::NotFound { .. } => Self::Gone,
            error => Self::Store {
                message: error.to_string(),
            },
        }
    }
}

/// The name ids an app hands the Vault, every one through here: a review's
/// key for an identity with no name is refused, never read as a name's id.
pub(super) fn name_ids<'a>(ids: impl IntoIterator<Item = &'a String>) -> Result<(), CoreError> {
    match ids.into_iter().any(|id| is_session_key(id)) {
        true => Err(CoreError::invalid("That name isn't in the Vault yet.")),
        false => Ok(()),
    }
}

impl From<CoreError> for TableRefusal {
    fn from(error: CoreError) -> Self {
        Self::Store {
            message: error.to_string(),
        }
    }
}

impl Vault {
    /// Project `project_id`'s names, forgotten ones too, in the order they
    /// were made.
    pub fn project_names(&self, project_id: String) -> Result<Vec<TableName>, TableRefusal> {
        let names = self.project_door(&project_id)?;
        Ok(names.names().into_iter().map(TableName::from).collect())
    }

    /// The names Project `project_id`'s documents refer to, as their last
    /// saves recorded them (#1527 Decision 34), sorted: the list shows a
    /// group of none of them as Unused.
    pub fn names_in_use(&self, project_id: String) -> Result<Vec<String>, TableRefusal> {
        let owner = Owner::Project(project_id);
        let mut used: Vec<String> = self.store.names_in_use(&owner)?.into_iter().collect();
        used.sort();
        Ok(used)
    }

    pub fn rename_name(
        &self,
        project_id: String,
        name: String,
        alias: String,
    ) -> Result<(), TableRefusal> {
        name_ids([&name])?;
        self.project_door(&project_id)?.rename(&name, &alias)?;
        Ok(())
    }

    /// The name and every name whose links pass through it (Decision 47).
    pub fn set_name_category(
        &self,
        project_id: String,
        name: String,
        category: Category,
    ) -> Result<(), TableRefusal> {
        name_ids([&name])?;
        (self.project_door(&project_id)?).set_category(&name, category.into())?;
        Ok(())
    }

    pub fn merge_name(
        &self,
        project_id: String,
        name: String,
        into: String,
    ) -> Result<(), TableRefusal> {
        name_ids([&name, &into])?;
        let names = self.project_door(&project_id)?;
        match names.merge(&name, &into) {
            Ok(_) => Ok(()),
            Err(NameError::OtherCategory) => Err(TableRefusal::OtherCategory {
                category: (names.shown(&into)).map_or(Category::Other, |n| n.category.into()),
            }),
            Err(error) => Err(error.into()),
        }
    }

    pub fn unmerge_name(&self, project_id: String, name: String) -> Result<(), TableRefusal> {
        name_ids([&name])?;
        self.project_door(&project_id)?.unmerge(&name)?;
        Ok(())
    }

    /// Erases the wordings of the name and of each name whose links pass
    /// through it (Decision 16). `seen`: the ids of that group as the list
    /// showed it when Forget was asked; `Changed` when it is not that now,
    /// checked under the write lock (ADR 0130).
    pub fn forget_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<String>,
    ) -> Result<(), TableRefusal> {
        name_ids(seen.iter().chain([&name]))?;
        let door = self.project_door(&project_id)?;
        let table = door.table();
        let wordings: Vec<String> = (seen.iter().chain([&name]))
            .filter_map(|id| table.name(id))
            .flat_map(|name| name.texts().map(|(_, text)| text.to_string()))
            .collect();
        door.forget_seen(&name, &seen)?;
        // Its originals leave the Project's lists, which keep wordings as
        // they are (#1743 item 7).
        let _writes = self.lock_writes();
        self.store.update_project(&project_id, |project| {
            for wording in &wordings {
                project.lists.remove_always(wording);
                project.lists.remove_never(wording);
            }
        })?;
        Ok(())
    }

    /// Reads the Project's table as stored: true when another handle (the
    /// Restore extension, another window) changed it since, so the list
    /// reads it again (Decision 35).
    pub fn reload_names(&self, project_id: String) -> Result<bool, TableRefusal> {
        Ok(self.project_door(&project_id)?.reload()?)
    }
}

impl Vault {
    /// The door to Project `project_id`'s table, shared by every window of
    /// this handle.
    fn project_door(&self, project_id: &str) -> Result<Arc<VaultNames>, TableRefusal> {
        Ok(self.store.names(&Owner::Project(project_id.to_string()))?)
    }
}
