//! A mapping's numbering, which mdoc-vault's move still numbers past
//! (`Mapping::numbers`, `move_document_past`); a review takes it as a door
//! of its own ([`crate::local_names::LocalNames::from_numbers`]). It goes
//! with the old move path (#1595, #1624).
//!
//! Where a review's new identities got their id and alias: the open
//! Project its document belongs to, or an Unfiled document's own mapping.
//! One call gives both, at once, so two open members of a Project never
//! hold one alias for two people, and a generated alias stays with its id
//! for good: it is never given again, even when the mark that took it is
//! undone before any save. Numbering has gaps.
use super::{Category, restore::parse_alias};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

/// Gives new identities their id and alias.
pub trait Numbering: Send + Sync {
    /// A new identity of `category`: an id and an alias nothing was ever
    /// given. `taken` says which aliases the asking review holds besides.
    fn issue(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> (String, String);
    /// The alias [`Self::issue`] would give now, given nothing else is
    /// issued meanwhile: a preview that gives nothing.
    fn next(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> String;
    /// Aliases a review met (seeded or reserved): never given.
    fn learn(&self, aliases: &mut dyn Iterator<Item = String>);
}

/// A numbering of its own: the highest number given per category, and
/// every alias a mapping ever had. A review with no Project and no saved
/// mapping (a test, or a document just made) has one.
#[derive(Debug, Default)]
pub struct Numbers {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// Generated numbers start after it: #1439 gives each copy of a
    /// Project a range of its own.
    start: u64,
    given: HashMap<Category, u64>,
    used: HashSet<String>,
}

impl Numbers {
    /// Numbers past `start` (0: from 1), past every alias in `used` and
    /// every number in `given`, the highest a category was given.
    pub fn new(
        start: u64,
        used: impl IntoIterator<Item = String>,
        given: impl IntoIterator<Item = (Category, u64)>,
    ) -> Self {
        let numbers = Self {
            inner: Mutex::new(Inner {
                start,
                given: given.into_iter().collect(),
                used: HashSet::new(),
            }),
        };
        numbers.learn_all(used);
        numbers
    }

    /// Aliases a mapping has now or had: never given again.
    pub fn learn_all(&self, aliases: impl IntoIterator<Item = String>) {
        let mut inner = self.lock();
        for alias in aliases {
            if let Some((category, number)) = parse_alias(&alias) {
                let given = inner.given.entry(category).or_default();
                *given = (*given).max(number);
            }
            inner.used.insert(alias);
        }
    }

    /// The highest number given per category, for the mapping to keep.
    pub fn given(&self) -> Vec<(Category, u64)> {
        let mut given: Vec<_> = self.lock().given.iter().map(|(c, n)| (*c, *n)).collect();
        given.sort_by_key(|(category, _)| *category as u8);
        given
    }

    /// Every alias it knows as taken, generated or custom: what a document
    /// arriving keeps none of ([`Self::given`] covers the numbers).
    pub fn aliases(&self) -> Vec<String> {
        let mut aliases: Vec<String> = self.lock().used.iter().cloned().collect();
        aliases.sort();
        aliases
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Inner {
    fn candidate(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> (u64, String) {
        let mut number = self
            .given
            .get(&category)
            .copied()
            .unwrap_or(0)
            .max(self.start);
        loop {
            number += 1;
            let alias = format!("{}_{number}", category.token());
            if !self.used.contains(&alias) && !taken(&alias) {
                return (number, alias);
            }
        }
    }
}

impl Numbering for Numbers {
    fn issue(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> (String, String) {
        let mut inner = self.lock();
        let (number, alias) = inner.candidate(category, taken);
        inner.given.insert(category, number);
        inner.used.insert(alias.clone());
        (super::new_key(), alias)
    }

    fn next(&self, category: Category, taken: &dyn Fn(&str) -> bool) -> String {
        self.lock().candidate(category, taken).1
    }

    fn learn(&self, aliases: &mut dyn Iterator<Item = String>) {
        self.learn_all(aliases);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_given_once_past_their_start_and_what_was_used() {
        let numbers = Numbers::new(0, ["PERSON_2".to_string()], [(Category::Organization, 4)]);
        let none = |_: &str| false;
        assert_eq!(numbers.next(Category::Person, &none), "PERSON_3");
        let (id, alias) = numbers.issue(Category::Person, &none);
        assert_eq!(alias, "PERSON_3");
        assert_eq!(id.len(), 32);
        let taken = |alias: &str| alias == "PERSON_4";
        assert_eq!(numbers.issue(Category::Person, &taken).1, "PERSON_5");
        assert_eq!(numbers.issue(Category::Organization, &none).1, "ORG_5");
        let ranged = Numbers::new(1000, [], []);
        assert_eq!(ranged.issue(Category::Person, &none).1, "PERSON_1001");
    }
}
