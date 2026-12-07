//! Where a review finds its names (#1642): its owner's table in the Vault,
//! or, for a document with no record yet, a stand-in of its own.
use mdoc_pii::{Review, local_names::LocalNames, names::Names, restore::ExportedIdentity};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum ReviewDoor {
    /// Its own names until it has a table: an Unfiled document not saved
    /// yet (`ReviewText::adopt` takes them into its table).
    StandIn(Arc<LocalNames>),
    /// Its owner's table in the Vault (`Vault::names_of`).
    Table(Arc<dyn Names>),
}

impl Default for ReviewDoor {
    fn default() -> Self {
        Self::StandIn(Arc::default())
    }
}

impl ReviewDoor {
    /// `review` asks this door from now on.
    pub(crate) fn attach(&self, review: &mut Review) {
        match self {
            Self::StandIn(numbers) => numbers.attach(review),
            Self::Table(names) => review.set_names(names.clone()),
        }
    }

    /// Every name it holds with a wording, each with the ids linked into
    /// it, as a restore map takes them.
    pub(crate) fn identities(&self) -> Vec<ExportedIdentity> {
        let names = match self {
            Self::StandIn(numbers) => numbers.names(),
            Self::Table(names) => names.names(),
        };
        (names.iter())
            .filter(|name| !name.wordings.is_empty())
            .map(|name| ExportedIdentity {
                id: name.id.clone(),
                absorbed: (names.iter())
                    .filter(|other| other.merged_into.as_ref() == Some(&name.id))
                    .map(|other| other.id.clone())
                    .collect(),
                alias: name.alias.clone(),
                previous: name.earlier.clone(),
                category: name.category,
                custom: name.custom,
                originals: (name.wordings.iter()).map(|(_, w)| w.clone()).collect(),
            })
            .collect()
    }

    /// The door itself.
    pub(crate) fn names(&self) -> Arc<dyn Names> {
        match self {
            Self::StandIn(numbers) => numbers.clone(),
            Self::Table(names) => names.clone(),
        }
    }

    /// Every alias its names hold now or held.
    pub(crate) fn aliases(&self) -> Vec<String> {
        match self {
            Self::StandIn(numbers) => numbers.aliases(),
            Self::Table(names) => (names.names().into_iter())
                .flat_map(|name| std::iter::once(name.alias).chain(name.earlier))
                .collect(),
        }
    }
}
