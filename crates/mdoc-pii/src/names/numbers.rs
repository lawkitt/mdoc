//! The numbers of generated aliases (docs/specs/names.md, Numbers): one
//! counter per category for the whole Vault, so no two names of it take one
//! alias, and one block of them per device.
use super::{NameError, NameId};
use crate::{Category, restore::parse_alias};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// How many numbers of each category a device gives.
pub const BLOCK: u64 = 1_000_000;

/// One device's numbers: the highest given of each category.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbers {
    /// It gives those above `block * BLOCK`, up to the next one.
    block: u64,
    given: Vec<(Category, u64)>,
}

impl Numbers {
    /// The alias it would give next to a name of `category`: `<TOKEN>_<n>`,
    /// the first number above the highest given that is not `taken`. `None`
    /// when its block is spent.
    pub fn next(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> Option<String> {
        let first = self.block * BLOCK;
        let given = (self.given.iter()).find(|(of, _)| *of == category);
        (given.map_or(first, |(_, number)| *number) + 1..=first + BLOCK)
            .map(|number| format!("{}_{number}", category.token()))
            .find(|alias| !taken(alias))
    }

    /// [`Self::next`], given now.
    pub fn give(
        &mut self,
        category: Category,
        taken: &dyn Fn(&str) -> bool,
    ) -> Result<String, NameError> {
        let alias = (self.next(category, taken)).ok_or(NameError::NoAlias(category))?;
        self.note(&alias);
        Ok(alias)
    }

    /// These with `expected` more of each category given, to its block's end.
    pub fn ahead(&self, expected: &[(Category, u64)]) -> Self {
        let (mut ahead, end) = (self.clone(), (self.block + 1) * BLOCK);
        for (category, more) in expected {
            match ahead.given.iter_mut().find(|(of, _)| of == category) {
                Some((_, given)) => *given = (*given + more).min(end),
                None => ahead.given.push((*category, (end - BLOCK + more).min(end))),
            }
        }
        ahead
    }

    /// Whether every number `other` gave is given here too.
    pub fn covers(&self, other: &Self) -> bool {
        self.block == other.block
            && (other.given.iter()).all(|(category, number)| {
                (self.given.iter()).any(|(of, given)| of == category && given >= number)
            })
    }

    /// `alias`, a name's, is given: one of its block raises the highest.
    pub fn note(&mut self, alias: &str) {
        let first = self.block * BLOCK;
        let Some((category, number)) =
            parse_alias(alias).filter(|(_, number)| (first + 1..=first + BLOCK).contains(number))
        else {
            return;
        };
        match self.given.iter_mut().find(|(of, _)| *of == category) {
            Some((_, given)) => *given = (*given).max(number),
            None => self.given.push((category, number)),
        }
    }
}

/// The counter a door in memory draws from: its document's Vault's, once
/// that is open (docs/specs/names-commit.md, Before the Vault).
pub trait Counter: Send + Sync {
    /// As last read: what a preview shows.
    fn numbers(&self) -> Numbers;
    /// [`super::Names::expect`].
    fn expect(&self, names: &[(Category, u64)]);
    /// The numbers to give from, no one else's until they are kept.
    fn draw(&self) -> Result<Box<dyn Drawn + '_>, NameError>;
}

/// The numbers one action gives from: stored once, before anything uses one.
pub trait Drawn {
    fn numbers(&mut self) -> &mut Numbers;
    fn keep(self: Box<Self>) -> Result<(), NameError>;
}

/// [`Numbers::give`], from wherever the door draws.
pub type Give<'a> = &'a mut dyn FnMut(Category, &dyn Fn(&str) -> bool) -> Result<String, NameError>;

/// What a door gives a rule for a new name.
pub struct Giver<'a> {
    /// Makes its id.
    pub new_id: &'a mut dyn FnMut() -> Result<NameId, NameError>,
    pub give: Give<'a>,
    /// Aliases it gives no name, though none holds them
    /// ([`super::Names::avoid`]).
    pub avoid: &'a HashSet<String>,
}
