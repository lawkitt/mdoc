//! Where a review finds its names (#1642): its owner's table in the Vault,
//! or, for a document with no record yet, a table of its own in memory.
use mdoc_pii::{Review, names::Names};
use mdoc_vault::MemoryNames;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum ReviewDoor {
    /// Its own names until it has a table: an Unfiled document not saved
    /// yet, under the table's rules (`ReviewText::adopt` takes them into
    /// its table).
    StandIn(Arc<MemoryNames>),
    /// Its owner's table in the Vault (`Vault::names_of`).
    Table(Arc<dyn Names>),
}

impl Default for ReviewDoor {
    fn default() -> Self {
        Self::StandIn(MemoryNames::new())
    }
}

impl ReviewDoor {
    /// `review` asks this door from now on.
    pub(crate) fn attach(&self, review: &mut Review) {
        review.set_names(self.names());
    }

    /// The door itself.
    pub(crate) fn names(&self) -> Arc<dyn Names> {
        match self {
            Self::StandIn(names) => names.clone(),
            Self::Table(names) => names.clone(),
        }
    }

    /// Every alias its names hold now or held.
    pub(crate) fn aliases(&self) -> Vec<String> {
        (self.names().names().into_iter())
            .flat_map(|name| std::iter::once(name.alias).chain(name.earlier))
            .collect()
    }
}
