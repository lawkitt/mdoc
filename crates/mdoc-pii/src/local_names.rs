//! [`LocalNames`]: a table of names in memory, the door of a review that
//! has no Vault table yet (`Review::default`, a desktop document not in the
//! Vault, a phone's before its first save). A review names through it as
//! through the Vault's, by the same rules.
#[cfg(test)]
use super::names::{Name, NameView};
use super::{
    Category, Review,
    names::{Counter, Door, Giver, NameError, NameId, NamesTable, Numbers, apply},
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard},
};

/// The door over a table in memory: see the module's comment.
#[derive(Default)]
pub struct LocalNames {
    table: Mutex<Arc<NamesTable>>,
    avoided: Mutex<Arc<HashSet<String>>>,
    source: Mutex<Source>,
}

/// Where its numbers come from.
#[derive(Clone)]
enum Source {
    /// Its own, from 1: it knows no Vault.
    Own(Numbers),
    Vault(Arc<dyn Counter>),
}

impl Default for Source {
    fn default() -> Self {
        Self::Own(Numbers::default())
    }
}

impl LocalNames {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Over `table`, as it stands.
    pub fn of(table: NamesTable) -> Arc<Self> {
        Arc::new(Self {
            table: Mutex::new(Arc::new(table)),
            ..Self::default()
        })
    }

    /// Its new names take `counter`'s numbers from now on; those it has
    /// keep theirs.
    pub fn draw_from(&self, counter: Arc<dyn Counter>) {
        *self.source() = Source::Vault(counter);
    }

    /// Its new names take numbers of its own above `numbers`.
    pub fn draw_own(&self, numbers: Numbers) {
        *self.source() = Source::Own(numbers);
    }

    pub fn table(&self) -> NamesTable {
        NamesTable::clone(&self.lock())
    }

    /// `names` as they are, under their ids, where it holds none of them
    /// yet: a table a test starts from.
    #[cfg(test)]
    pub(crate) fn put(&self, names: &[NameView]) {
        let mut memory = self.lock();
        let table = Arc::make_mut(&mut memory);
        for view in names {
            if table.name(&view.id).is_none() {
                table.names.push(Name::of(view));
            }
        }
        table.revision += 1;
    }

    /// A new name with a generated alias and no wording.
    pub fn claim(&self, category: Category) -> Result<NameId, NameError> {
        self.act(|table, giver| table.new_alone(category, giver))
            .map(|(id, _)| id)
    }

    /// `number` of `category` given, as if a name had taken it (tests).
    #[cfg(test)]
    pub(crate) fn give_up_to(&self, category: Category, number: u64) {
        let mut numbers = self.numbers();
        numbers.note(&format!("{}_{number}", category.token()));
        self.draw_own(numbers);
    }

    /// `review` asks this table from now on.
    pub fn attach(self: &Arc<Self>, review: &mut Review) {
        review.set_door(super::Door {
            names: self.clone(),
            local: Some(self.clone()),
        });
    }

    fn source(&self) -> MutexGuard<'_, Source> {
        self.source.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock(&self) -> MutexGuard<'_, Arc<NamesTable>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Door for LocalNames {
    fn current(&self) -> Arc<NamesTable> {
        Arc::clone(&self.lock())
    }
    fn set_avoided(&self, aliases: HashSet<String>) {
        *self.avoided.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(aliases);
    }
    fn avoided(&self) -> Arc<HashSet<String>> {
        Arc::clone(&self.avoided.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn numbers(&self) -> Numbers {
        match &*self.source() {
            Source::Own(numbers) => numbers.clone(),
            Source::Vault(counter) => counter.numbers(),
        }
    }
    fn expect_names(&self, names: &[(Category, u64)]) {
        if let Source::Vault(counter) = &*self.source() {
            counter.expect(names);
        }
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let mut memory = self.lock();
        let avoid = self.avoided();
        let mut source = self.source();
        let from = source.clone();
        let (mut own, mut drawn) = (None, None);
        let mut give = |category, taken: &dyn Fn(&str) -> bool| match &from {
            Source::Own(numbers) => {
                (own.get_or_insert_with(|| numbers.clone())).give(category, taken)
            }
            Source::Vault(counter) => {
                let drawn = match &mut drawn {
                    Some(drawn) => drawn,
                    None => drawn.insert(counter.draw()?),
                };
                drawn.numbers().give(category, taken)
            }
        };
        let mut giver = Giver {
            new_id: &mut || Ok(super::new_key()),
            give: &mut give,
            avoid: &avoid,
        };
        let (answer, changed) = apply(&memory, &mut giver, rule)?;
        if let Some(drawn) = drawn {
            drawn.keep()?;
        }
        if let Some(own) = own {
            *source = Source::Own(own);
        }
        if let Some(table) = changed {
            *memory = Arc::new(table);
        }
        Ok((answer, memory.revision))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{BLOCK, Names};

    #[test]
    fn it_numbers_past_what_its_mapping_holds_and_gave() {
        let names = LocalNames::new();
        names.give_up_to(Category::Person, 1);
        names.give_up_to(Category::Organization, 4);
        names.avoid(["PERSON_2".to_string()].into());
        assert_eq!(
            names.next_alias(Category::Person).as_deref(),
            Some("PERSON_3")
        );
        assert_eq!(
            names.next_alias(Category::Organization).as_deref(),
            Some("ORG_5")
        );
        let made = names.new_name(Category::Person, &["Boris"], None).unwrap();
        assert_eq!(names.name(&made[0].name).unwrap().alias, "PERSON_3");
        assert_eq!(names.alias_holder("PERSON_2"), None);
    }

    #[test]
    fn a_batch_refused_part_way_leaves_the_table_as_it_was() {
        let names = LocalNames::new();
        names.give_up_to(Category::Person, BLOCK - 1);
        let asked = [(Category::Person, "Ann"), (Category::Person, "Bob")];
        let before = names.revision();
        assert_eq!(
            names.name_wordings(&asked),
            Err(NameError::NoAlias(Category::Person))
        );
        assert!(names.names().is_empty());
        assert_eq!(names.revision(), before);
    }

    /// Rollup #1630, finding 5: a merge done again passes the merge's
    /// checks, so it never links two names into a cycle.
    #[test]
    fn a_merge_done_again_never_makes_a_cycle() {
        let names = LocalNames::new();
        let person = |wording| names.new_name(Category::Person, &[wording], None).unwrap();
        let (ann, bob) = (person("Ann")[0].name.clone(), person("Bob")[0].name.clone());
        let mut first = names.merge(&ann, &bob).unwrap();
        names.undo(&mut first).unwrap();
        names.merge(&bob, &ann).unwrap();
        assert_eq!(names.redo(&mut first), Err(NameError::SameGroup));
        assert_eq!(names.name(&ann).unwrap().merged_into, None);
    }

    /// Codex on #1721, finding 4: Redo corrects only the wording its
    /// step did, never the text added again since.
    #[test]
    fn redo_corrects_the_wording_it_corrected_alone() {
        let names = LocalNames::new();
        let ann = names.new_name(Category::Person, &["Mr Ann Lee", "Ann Lee"], None);
        let ann = ann.unwrap()[0].name.clone();
        let mut step = names
            .correct_wording(&ann, "Mr Ann Lee", "Ann Lee")
            .unwrap();
        let again = names
            .add_wording(&ann, "Mr Ann Lee", crate::names::How::Found)
            .unwrap()
            .0
            .wording;
        names.undo(&mut step).unwrap();
        assert_eq!(names.redo(&mut step), Err(NameError::Changed));
        let view = names.name(&ann).unwrap();
        assert_eq!(view.holding("Mr Ann Lee"), Some(&again));
    }
}
