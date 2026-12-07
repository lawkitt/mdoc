//! Where a review finds its names (#1642): its owner's table in the Vault,
//! or, while saves still write the mapping, a stand-in seeded from it.
use mdoc_pii::{
    Category, Review, local_names::LocalNames, names::Names, restore::ExportedIdentity,
};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum ReviewDoor {
    /// A table seeded from its owner's mapping, which this handle's
    /// sessions of that owner share. Goes with #1622 part 2b, which
    /// switches saves to format 3.
    Mapping(Arc<LocalNames>),
    /// Its owner's table in the Vault (`Vault::names_of`).
    Table(Arc<dyn Names>),
}

impl Default for ReviewDoor {
    fn default() -> Self {
        Self::Mapping(Arc::default())
    }
}

impl ReviewDoor {
    /// `review` asks this door from now on.
    pub(crate) fn attach(&self, review: &mut Review) {
        match self {
            Self::Mapping(numbers) => numbers.attach(review),
            Self::Table(names) => review.set_names(names.clone()),
        }
    }

    /// What its numbering gave, for a mapping to keep: nothing for a table,
    /// which keeps its own.
    pub(crate) fn given(&self) -> Vec<(Category, u64)> {
        match self {
            Self::Mapping(numbers) => numbers.given(),
            Self::Table(_) => Vec::new(),
        }
    }

    /// Every name it holds with a wording, each with the ids linked into
    /// it, as a restore map takes them.
    pub(crate) fn identities(&self) -> Vec<ExportedIdentity> {
        let names = match self {
            Self::Mapping(numbers) => numbers.names(),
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

    /// Every alias its names hold now or held.
    pub(crate) fn aliases(&self) -> Vec<String> {
        match self {
            Self::Mapping(numbers) => numbers.aliases(),
            Self::Table(names) => (names.names().into_iter())
                .flat_map(|name| std::iter::once(name.alias).chain(name.earlier))
                .collect(),
        }
    }
}
