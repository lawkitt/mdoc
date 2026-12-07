//! Where a review finds its names (#1642): its owner's table in the Vault,
//! or, while saves still write the mapping, a stand-in seeded from it.
use mdoc_pii::{Category, Review, local_names::LocalNames, names::Names};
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
