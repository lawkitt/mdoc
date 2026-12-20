//! [`LocalNames`]: a table of names in memory, the door of a review that
//! has no Vault table yet (`Review::default`, a desktop document not in the
//! Vault, a phone's before its first save). A review names through it as
//! through the Vault's, by the same rules.
#[cfg(test)]
use super::names::NameView;
use super::{
    Category, Review,
    names::{Door, Name, NameError, NameId, NamesTable, NewId, apply},
    restore::parse_alias,
};
use std::sync::{Arc, Mutex, MutexGuard};

/// The door over a table in memory: see the module's comment.
#[derive(Debug, Default)]
pub struct LocalNames {
    table: Mutex<Arc<NamesTable>>,
}

impl LocalNames {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Over `table`, as it stands.
    pub fn of(table: NamesTable) -> Arc<Self> {
        Arc::new(Self {
            table: Mutex::new(Arc::new(table)),
        })
    }

    pub fn table(&self) -> NamesTable {
        NamesTable::clone(&self.lock())
    }

    /// Aliases held now or before by names it does not know: each is
    /// taken for good, by a name with no wording.
    pub fn learn(&self, aliases: impl IntoIterator<Item = String>) {
        let mut table = self.lock();
        for alias in aliases {
            if table.alias_holder(&alias).is_none() {
                let category = parse_alias(&alias).map_or(Category::Other, |(c, _)| c);
                let name = alias_only(super::new_key(), alias, category);
                Arc::make_mut(&mut table).push(name);
            }
        }
    }

    /// `names` as they are, under their ids, where it holds none of them
    /// yet: a table a test starts from.
    #[cfg(test)]
    pub(crate) fn put(&self, names: &[NameView]) {
        let mut memory = self.lock();
        let table = Arc::make_mut(&mut memory);
        for view in names {
            if table.name(&view.id).is_none() {
                table.push(Name::of(view));
            }
        }
        table.revision += 1;
    }

    /// A new name holding `alias` and no wording, unless a name holds it.
    pub fn claim(&self, category: Category, alias: &str) -> Result<NameId, NameError> {
        self.act(|table, new_id| {
            if let Some(by) = table.alias_holder(alias) {
                return Err(NameError::AliasHeld {
                    alias: alias.to_string(),
                    by: by.to_string(),
                });
            }
            let id = new_id()?;
            table.push(Name {
                custom: false,
                ..alias_only(id.clone(), alias.to_string(), category)
            });
            Ok(id)
        })
        .map(|(id, _)| id)
    }

    /// Numbers given up to these, as if names had taken them (tests).
    #[cfg(test)]
    pub(crate) fn learn_given(&self, given: impl IntoIterator<Item = (Category, u64)>) {
        let mut memory = self.lock();
        let table = Arc::make_mut(&mut memory);
        for (category, number) in given {
            table.note_alias(&format!("{}_{number}", category.token()));
        }
    }

    /// Every alias held, now or before.
    pub fn aliases(&self) -> Vec<String> {
        let table = self.lock();
        let mut aliases: Vec<String> = (table.names.iter())
            .flat_map(|name| std::iter::once(&name.alias).chain(&name.earlier))
            .cloned()
            .collect();
        aliases.sort();
        aliases.dedup();
        aliases
    }

    /// `review` asks this table from now on, which keeps every alias its
    /// text holds off the names it makes.
    pub fn attach(self: &Arc<Self>, review: &mut Review) {
        self.learn(review.text_tokens.iter().cloned());
        review.set_door(super::Door {
            names: self.clone(),
            local: Some(self.clone()),
        });
    }

    fn lock(&self) -> MutexGuard<'_, Arc<NamesTable>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn alias_only(id: NameId, alias: String, category: Category) -> Name {
    Name {
        id,
        alias,
        custom: true,
        earlier: Vec::new(),
        category,
        wordings: Vec::new(),
        forgotten: false,
        came_forgotten: false,
        merged_into: None,
        decided: Default::default(),
        renamed: Default::default(),
        changed: 0,
    }
}

impl Door for LocalNames {
    fn current(&self) -> Arc<NamesTable> {
        Arc::clone(&self.lock())
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let mut memory = self.lock();
        let (answer, changed) = apply(&memory, &mut || Ok(super::new_key()), rule)?;
        if let Some(table) = changed {
            *memory = Arc::new(table);
        }
        Ok((answer, memory.revision))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{names::Names, restore::MAX_ALIAS_NUMBER};

    #[test]
    fn it_numbers_past_what_its_mapping_holds_and_gave() {
        let names = LocalNames::new();
        names.learn(["PERSON_2".to_string()]);
        names.learn_given([(Category::Organization, 4)]);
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
        assert_eq!(names.alias_holder("PERSON_2").map(|id| id.len()), Some(32));
    }

    #[test]
    fn a_batch_refused_part_way_leaves_the_table_as_it_was() {
        let names = LocalNames::new();
        names.learn_given([(Category::Person, MAX_ALIAS_NUMBER - 1)]);
        let asked = [(Category::Person, "Ann"), (Category::Person, "Bob")];
        let before = names.revision();
        assert_eq!(
            names.name_wordings(&asked),
            Err(NameError::NoAlias(Category::Person))
        );
        assert!(names.names().is_empty());
        assert_eq!(names.revision(), before);
    }

    #[test]
    fn a_claimed_alias_is_refused_to_the_next_claim() {
        let names = LocalNames::new();
        let first = names.claim(Category::Person, "PERSON_1").unwrap();
        assert_eq!(
            names.claim(Category::Person, "PERSON_1"),
            Err(NameError::AliasHeld {
                alias: "PERSON_1".into(),
                by: first
            })
        );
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
