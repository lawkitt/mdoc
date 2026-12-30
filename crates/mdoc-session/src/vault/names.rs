//! A Project's names list: every name by its number, and the list's actions,
//! each stored in one commit. A refused action changes nothing and says why.
use super::Vault;
use crate::{
    CoreError,
    document_session::Category,
    may_be::fullness,
    names::{self, Listed},
};
use mdoc_pii::rules::{self, Number, Refused};
use mdoc_vault::{Owner, VaultError};

/// One name of a Project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableName {
    /// Its number.
    pub id: String,
    /// Its own, also while it shows as the one it was combined into.
    pub alias: String,
    pub category: Category,
    /// Its words in the Project's documents: first those it goes by, the
    /// fullest first.
    pub wordings: Vec<String>,
    /// How many of `wordings` it goes by; the others stand only where the
    /// user put them under it.
    pub called: u64,
    /// The name it was combined into, which it shows as.
    pub merged_into: Option<String>,
}

/// Why the names refused an action: it changed nothing. Named apart from
/// the app's own `NameRefusal`, which Swift's tests would find ambiguous.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TableRefusal {
    #[error("Write the alias in Latin letters.")]
    NoLabel,
    #[error("That is a word of a name mdoc knows. Choose another one.")]
    KnownWord,
    /// Combine across categories: `category` is the other name's.
    #[error("That name's category is another one.")]
    OtherCategory { category: Category },
    /// The name changed under the action: combined, forgotten or gone.
    #[error("That name changed meanwhile.")]
    Changed,
    /// The Project is gone.
    #[error("This Project is no longer in the Vault.")]
    Gone,
    /// Reading or writing the names failed.
    #[error("{message}")]
    Store { message: String },
}

impl From<VaultError> for TableRefusal {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::NotFound { .. } => Self::Gone,
            VaultError::Refused(Refused::NoLabel) => Self::NoLabel,
            VaultError::Refused(Refused::KnownWord) => Self::KnownWord,
            VaultError::Refused(_) | VaultError::Changed => Self::Changed,
            error => Self::Store {
                message: error.to_string(),
            },
        }
    }
}

/// The name an app means by `id`: one that a document only asks about has no
/// number yet.
pub(super) fn number(id: &str) -> Result<Number, CoreError> {
    (id.parse()).map_err(|_| CoreError::invalid("That name isn't in the Vault yet."))
}

fn listed(id: &str) -> Result<Number, TableRefusal> {
    number(id).map_err(|_| TableRefusal::Changed)
}

impl From<Listed> for TableName {
    fn from(name: Listed) -> Self {
        Self {
            id: name.number.to_string(),
            alias: name.alias,
            category: name.category.into(),
            wordings: name.words,
            called: name.called as u64,
            merged_into: name.into.map(|into| into.to_string()),
        }
    }
}

impl TryFrom<TableName> for Listed {
    type Error = TableRefusal;
    fn try_from(name: TableName) -> Result<Self, TableRefusal> {
        Ok(Self {
            number: listed(&name.id)?,
            alias: name.alias,
            category: name.category.into(),
            words: name.wordings,
            called: name.called as usize,
            into: name.merged_into.map(|into| listed(&into)).transpose()?,
            documents: Default::default(),
        })
    }
}

fn all_listed(seen: Vec<TableName>) -> Result<Vec<Listed>, TableRefusal> {
    seen.into_iter().map(Listed::try_from).collect()
}

impl Vault {
    /// Project `project_id`'s names, in the order they were made.
    pub fn project_names(&self, project_id: String) -> Result<Vec<TableName>, TableRefusal> {
        let names = names::list(&mut self.store.known(&Owner::Project(project_id))?);
        Ok(names.into_iter().map(TableName::from).collect())
    }

    /// The names that stand in Project `project_id`'s documents, as they were
    /// last saved: the list shows the others as Unused.
    pub fn names_in_use(&self, project_id: String) -> Result<Vec<String>, TableRefusal> {
        let names = names::list(&mut self.store.known(&Owner::Project(project_id))?);
        let used = names.into_iter().filter(|name| !name.documents.is_empty());
        Ok(used.map(|name| name.number.to_string()).collect())
    }

    /// `label`: what stands before the name's number. `seen`, here and below:
    /// the names it is about, as the list showed them; `Changed` once one is
    /// another.
    pub fn rename_name(
        &self,
        project_id: String,
        name: String,
        label: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, seen, |project| {
            project.rename(name, label.trim())
        })
    }

    /// The alias that `rename_name` would give the name, or why it would
    /// refuse. Nothing changes.
    pub fn renamed(
        &self,
        project_id: String,
        name: String,
        label: String,
    ) -> Result<String, TableRefusal> {
        let known = self.store.known(&Owner::Project(project_id))?;
        Ok(names::renamed(&known, listed(&name)?, &label).map_err(VaultError::Refused)?)
    }

    /// The name's, and that of all combined into it.
    pub fn set_name_category(
        &self,
        project_id: String,
        name: String,
        category: Category,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, seen, |project| {
            project.set_category(name, category.into())
        })
    }

    /// The two become one: the fuller name keeps its alias, or else `into`,
    /// the one that the user chose.
    pub fn merge_name(
        &self,
        project_id: String,
        name: String,
        into: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        let (name, into) = (listed(&name)?, listed(&into)?);
        let mut other = None;
        let done = self.act(project_id, seen, |project| {
            let shown = |number| project.names.get(project.names.root(number));
            let category = |number| shown(number).map(|name| name.category);
            other =
                category(into).filter(|there| category(name).is_some_and(|here| here != *there));
            // As they are now: another window may have changed the words.
            let full = |number| {
                let words = project.words_of(&[number]);
                Some(fullness(words.first()?, category(number)?))
            };
            match full(name) <= full(into) {
                true => project.combine(name, into),
                false => project.combine(into, name),
            }
        });
        match other {
            Some(category) => Err(TableRefusal::OtherCategory {
                category: category.into(),
            }),
            None => done,
        }
    }

    pub fn separate_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, seen, |project| project.separate(name))
    }

    /// The words of the name, and of all it is one with, go for good. `seen`:
    /// all of them, as the list showed them when Forget was asked.
    pub fn forget_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        names::forget(&self.store, &project_id, listed(&name)?, &all_listed(seen)?)?;
        Ok(())
    }

    fn act(
        &self,
        project: String,
        seen: Vec<TableName>,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<(), Refused>,
    ) -> Result<(), TableRefusal> {
        let owner = Owner::Project(project);
        Ok(names::act(&self.store, &owner, &all_listed(seen)?, action)?)
    }
}
