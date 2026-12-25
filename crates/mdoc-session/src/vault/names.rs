//! A Project's names list: every name by its number, and the list's actions,
//! each stored in one commit. A refused action changes nothing and says why.
use super::Vault;
use crate::{CoreError, document_session::Category, projects::ProjectChange};
use mdoc_pii::rules::{self, Number, Refused, Source};
use mdoc_vault::{Owner, VaultError};
use std::collections::BTreeSet;

/// One name of a Project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableName {
    /// Its number.
    pub id: String,
    /// Its own, also while it shows as the one it was combined into.
    pub alias: String,
    pub category: Category,
    /// Its words in the Project's documents, the fullest first.
    pub wordings: Vec<String>,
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
            VaultError::Refused(_) => Self::Changed,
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

/// The words of `numbers`, those that a reply shows first.
pub(super) fn words(project: &rules::Project<'_>, numbers: &[Number]) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut add = |new: String| {
        if !words.contains(&new) {
            words.push(new);
        }
    };
    let spoken = (numbers.first())
        .and_then(|number| project.speaker(*number, None))
        .filter(|(number, _)| numbers.contains(number));
    spoken.into_iter().for_each(|(_, words)| add(words));
    let places = project.documents.iter().flat_map(|one| &one.places);
    (places.filter(|used| numbers.contains(&used.number)))
        .filter_map(|used| used.words.clone())
        .for_each(&mut add);
    for name in numbers
        .iter()
        .filter_map(|number| project.names.get(*number))
    {
        let known = name.words.iter().filter(|held| held.from != Source::Copies);
        known.for_each(|held| add(held.words.clone()));
    }
    words
}

impl Vault {
    /// Project `project_id`'s names, in the order they were made.
    pub fn project_names(&self, project_id: String) -> Result<Vec<TableName>, TableRefusal> {
        let mut known = self.store.known(&Owner::Project(project_id))?;
        let project = known.project();
        let name = |(number, name): (Number, &rules::Name)| TableName {
            id: number.to_string(),
            alias: format!("{}_{number}", name.label),
            category: name.category.into(),
            wordings: words(&project, &[number]),
            merged_into: name.into.map(|into| into.to_string()),
        };
        Ok(project.names.iter().map(name).collect())
    }

    /// The names that stand in Project `project_id`'s documents, as they were
    /// last saved: the list shows the others as Unused.
    pub fn names_in_use(&self, project_id: String) -> Result<Vec<String>, TableRefusal> {
        let mut known = self.store.known(&Owner::Project(project_id))?;
        let places = (known.project().documents.iter()).flat_map(|one| &one.places);
        let used: BTreeSet<Number> = (places.filter(|used| !used.ids.is_empty()))
            .map(|used| used.number)
            .collect();
        Ok(used.iter().map(Number::to_string).collect())
    }

    /// `label`: what stands before the name's number.
    pub fn rename_name(
        &self,
        project_id: String,
        name: String,
        label: String,
    ) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, |project| project.rename(name, label.trim()))
    }

    /// The name's, and that of all combined into it.
    pub fn set_name_category(
        &self,
        project_id: String,
        name: String,
        category: Category,
    ) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, |project| {
            project.set_category(name, category.into())
        })
    }

    pub fn merge_name(
        &self,
        project_id: String,
        name: String,
        into: String,
    ) -> Result<(), TableRefusal> {
        let (name, into) = (listed(&name)?, listed(&into)?);
        let mut other = None;
        let done = self.act(project_id, |project| {
            let shown = |number| project.names.get(project.names.root(number));
            let category = |number| shown(number).map(|name| name.category);
            other =
                category(into).filter(|there| category(name).is_some_and(|here| here != *there));
            project.combine(name, into)
        });
        match other {
            Some(category) => Err(TableRefusal::OtherCategory {
                category: category.into(),
            }),
            None => done,
        }
    }

    pub fn separate_name(&self, project_id: String, name: String) -> Result<(), TableRefusal> {
        let name = listed(&name)?;
        self.act(project_id, |project| project.separate(name))
    }

    /// The words of the name, and of all it is one with, go for good. `seen`:
    /// the ids of that group as the list showed it when Forget was asked;
    /// `Changed` when it is not that now.
    pub fn forget_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<String>,
    ) -> Result<(), TableRefusal> {
        let owner = Owner::Project(project_id.clone());
        let seen: BTreeSet<Number> = (seen.iter().chain([&name]))
            .map(|id| listed(id))
            .collect::<Result<_, _>>()?;
        let name = listed(&name)?;
        let mut known = self.store.known(&owner)?;
        let group = known.names().group(name);
        if known.names().get(name).is_none() || !group.iter().copied().eq(seen) {
            return Err(TableRefusal::Changed);
        }
        let wordings = words(&known.project(), &group);
        self.store.forget(&owner, name)?;
        // The Project's lists keep words as they are.
        self.store.update_project(&project_id, |project| {
            ProjectChange::Forget(wordings).apply(project);
        })?;
        Ok(())
    }

    fn act(
        &self,
        project: String,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<(), Refused>,
    ) -> Result<(), TableRefusal> {
        (self.store).act_on_names(&Owner::Project(project), None, action)?;
        Ok(())
    }
}
