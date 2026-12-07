//! The table's rules (docs/specs/names.md, "The door"): pure functions of a
//! [`NamesTable`], with no file. The door runs each on the stored table
//! under `.lock`; a refused action returns before it changes anything, and
//! the door writes the table only when it changed.
use super::{Name, NamesTable};
use mdoc_pii::{
    Category,
    names::{NameError, NameId, NameRef, NameStep, NameStepKind, Named, WordingNo, valid_alias},
    restore::parse_alias,
};
use std::collections::BTreeSet;

/// Makes a new name's id.
pub(crate) type NewId<'a> = &'a mut dyn FnMut() -> Result<NameId, NameError>;

impl NamesTable {
    /// The revision the action being applied writes.
    fn next(&self) -> u64 {
        self.revision + 1
    }

    fn index(&self, id: &str) -> Result<usize, NameError> {
        (self.names.iter().position(|name| name.id == id))
            .ok_or_else(|| NameError::Unknown(id.to_string()))
    }

    /// The index of `id`, refused when unknown or forgotten.
    fn live(&self, id: &str) -> Result<usize, NameError> {
        let at = self.index(id)?;
        if self.names[at].forgotten() {
            return Err(NameError::Forgotten(id.to_string()));
        }
        Ok(at)
    }

    /// Whether `id`'s links pass through `through`, itself included.
    fn passes_through(&self, id: &str, through: &str) -> bool {
        let mut at = Some(id);
        for _ in 0..=self.names.len() {
            match at {
                Some(current) if current == through => return true,
                Some(current) => {
                    at = (self.name(current)).and_then(|name| name.merged_into.as_deref());
                }
                None => return false,
            }
        }
        false
    }

    /// Every name whose links pass through `through`, in creation order.
    fn reached(&self, through: &str) -> Vec<usize> {
        (0..self.names.len())
            .filter(|&at| self.passes_through(&self.names[at].id, through))
            .collect()
    }

    /// A new generated alias of `category`, and `given` raised to it.
    pub(super) fn give_alias(&mut self, category: Category) -> Result<String, NameError> {
        let alias = (self.next_alias(category)).ok_or(NameError::NoAlias(category))?;
        if let Some((_, number)) = parse_alias(&alias) {
            self.raise_given(category, number);
        }
        Ok(alias)
    }

    fn raise_given(&mut self, category: Category, number: u64) {
        match self.given.iter_mut().find(|(c, _)| *c == category) {
            Some((_, given)) => *given = (*given).max(number),
            None => self.given.push((category, number)),
        }
    }

    /// `given` rises with every alias of the generated shape a name takes.
    pub(super) fn note_alias(&mut self, alias: &str) {
        if let Some((category, number)) = parse_alias(alias) {
            self.raise_given(category, number);
        }
    }

    fn push_name(
        &mut self,
        category: Category,
        wordings: Vec<Option<String>>,
        alias: Option<String>,
        new_id: NewId<'_>,
    ) -> Result<usize, NameError> {
        let id = new_id()?;
        let (alias, custom) = match alias {
            Some(alias) => {
                self.note_alias(&alias);
                (alias, true)
            }
            None => (self.give_alias(category)?, false),
        };
        let changed = self.next();
        self.names.push(Name {
            id,
            alias,
            custom,
            earlier: Vec::new(),
            category,
            wordings,
            merged_into: None,
            changed,
        });
        Ok(self.names.len() - 1)
    }

    /// `name_wordings`: one answer per ask, each seeing the names the
    /// asks before it made.
    pub(crate) fn name_wordings(
        &mut self,
        asked: &[(Category, &str)],
        new_id: NewId<'_>,
    ) -> Result<Vec<Named>, NameError> {
        let mut answers = Vec::with_capacity(asked.len());
        for &(category, wording) in asked {
            let holders: Vec<(usize, WordingNo)> = (self.names.iter().enumerate())
                .filter(|(_, name)| name.category == category && !name.forgotten())
                .filter_map(|(at, name)| name.number_of(wording).map(|number| (at, number)))
                .collect();
            if holders.is_empty() {
                let at = self.push_name(category, vec![Some(wording.to_string())], None, new_id)?;
                answers.push(Named::One(NameRef {
                    name: self.names[at].id.clone(),
                    wording: 0,
                }));
                continue;
            }
            let mut shown: Vec<NameId> = Vec::new();
            for &(at, _) in &holders {
                let root = self.shown_id(&self.names[at].id).unwrap_or_default();
                if !shown.iter().any(|id| *id == root) {
                    shown.push(root.to_string());
                }
            }
            if let [root] = shown.as_slice() {
                // The group's root when it holds the wording, else its
                // earliest holder.
                let (at, number) = (holders.iter())
                    .find(|(at, _)| self.names[*at].id == *root)
                    .unwrap_or(&holders[0]);
                answers.push(Named::One(NameRef {
                    name: self.names[*at].id.clone(),
                    wording: *number,
                }));
            } else {
                answers.push(Named::Several(shown));
            }
        }
        Ok(answers)
    }

    /// `add_wording`: the number `name` holds `wording` under, else a new
    /// one.
    pub(crate) fn add_wording(&mut self, name: &str, wording: &str) -> Result<NameRef, NameError> {
        let at = self.live(name)?;
        let name = &mut self.names[at];
        let wording_no = match name.number_of(wording) {
            Some(number) => number,
            None => {
                name.wordings.push(Some(wording.to_string()));
                (name.wordings.len() - 1) as WordingNo
            }
        };
        Ok(NameRef {
            name: name.id.clone(),
            wording: wording_no,
        })
    }

    /// `new_name`: one name, holding `wordings` as numbers 0 on.
    pub(crate) fn new_name(
        &mut self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
        new_id: NewId<'_>,
    ) -> Result<Vec<NameRef>, NameError> {
        if wordings.is_empty() {
            return Err(NameError::NoWording);
        }
        if let Some(alias) = alias {
            self.check_new_alias(alias, None)?;
        }
        let mut slots: Vec<Option<String>> = Vec::new();
        let mut numbers = Vec::with_capacity(wordings.len());
        for wording in wordings {
            let number = match slots
                .iter()
                .position(|slot| slot.as_deref() == Some(*wording))
            {
                Some(number) => number,
                None => {
                    slots.push(Some((*wording).to_string()));
                    slots.len() - 1
                }
            };
            numbers.push(number as WordingNo);
        }
        let at = self.push_name(category, slots, alias.map(str::to_string), new_id)?;
        let id = &self.names[at].id;
        Ok((numbers.into_iter())
            .map(|wording| NameRef {
                name: id.clone(),
                wording,
            })
            .collect())
    }

    /// Refuses an alias `name` (or a new name, for `None`) may not take.
    fn check_new_alias(&self, alias: &str, name: Option<&str>) -> Result<(), NameError> {
        if !valid_alias(alias) {
            return Err(NameError::InvalidAlias);
        }
        match self.alias_holder(alias) {
            Some(by) if Some(by) != name => Err(NameError::AliasHeld {
                alias: alias.to_string(),
                by: by.to_string(),
            }),
            _ => Ok(()),
        }
    }

    /// `rename`. An alias `name` held before is taken back. Answers the
    /// alias it had.
    pub(crate) fn rename(&mut self, name: &str, alias: &str) -> Result<String, NameError> {
        let at = self.live(name)?;
        self.check_new_alias(alias, Some(name))?;
        if self.names[at].alias == alias {
            return Ok(alias.to_string());
        }
        self.note_alias(alias);
        let changed = self.next();
        let name = &mut self.names[at];
        let taken_back = match name.earlier.iter().position(|earlier| earlier == alias) {
            Some(index) => {
                name.earlier.remove(index);
                true
            }
            None => false,
        };
        let old_alias = std::mem::replace(&mut name.alias, alias.to_string());
        name.earlier.push(old_alias.clone());
        name.custom = !(taken_back && parse_alias(alias).is_some());
        name.changed = changed;
        Ok(old_alias)
    }

    /// `set_category`: the name `name` shows as and every name whose links
    /// pass through it. Answers each name it changed, with the category it
    /// had.
    pub(crate) fn set_category(
        &mut self,
        name: &str,
        category: Category,
    ) -> Result<Vec<(NameId, Category)>, NameError> {
        self.live(name)?;
        let root = self.shown_id(name).unwrap_or(name).to_string();
        let mut from = Vec::new();
        for at in self.reached(&root) {
            // A member already forgotten keeps its category and alias, and
            // is no part of the step (Decision 83).
            if self.names[at].category == category || self.names[at].forgotten() {
                continue;
            }
            from.push((self.names[at].id.clone(), self.names[at].category));
            self.recategorize(at, category)?;
        }
        Ok(from)
    }

    /// One name to `category`: a generated alias stays when it is already
    /// of that category (Decision 87), else becomes its latest earlier
    /// generated alias of that category, else a new one.
    fn recategorize(&mut self, at: usize, category: Category) -> Result<(), NameError> {
        let changed = self.next();
        let of = |alias: &str| parse_alias(alias).is_some_and(|(of, _)| of == category);
        if !self.names[at].custom && !of(&self.names[at].alias) {
            let earlier = &self.names[at].earlier;
            let taken_back = (earlier.iter().rposition(|alias| of(alias)))
                .map(|index| self.names[at].earlier.remove(index));
            let alias = match taken_back {
                Some(alias) => alias,
                None => self.give_alias(category)?,
            };
            let name = &mut self.names[at];
            let old = std::mem::replace(&mut name.alias, alias);
            name.earlier.push(old);
        }
        let name = &mut self.names[at];
        name.category = category;
        name.changed = changed;
        Ok(())
    }

    /// `merge`: sets the link and nothing else.
    pub(crate) fn merge(&mut self, name: &str, into: &str) -> Result<(), NameError> {
        let at = self.live(name)?;
        let into_at = self.live(into)?;
        if self.names[at].merged_into.is_some() {
            return Err(NameError::Merged(name.to_string()));
        }
        if self.shown_id(into) == Some(name) {
            return Err(NameError::SameGroup);
        }
        if self.names[at].category != self.names[into_at].category {
            return Err(NameError::OtherCategory);
        }
        let changed = self.next();
        let name = &mut self.names[at];
        name.merged_into = Some(into.to_string());
        name.changed = changed;
        Ok(())
    }

    /// `unmerge`: clears the link of `name`; names merged into it stay.
    pub(crate) fn unmerge(&mut self, name: &str) -> Result<NameId, NameError> {
        let at = self.live(name)?;
        let changed = self.next();
        let name = &mut self.names[at];
        let from = name.merged_into.take().ok_or(NameError::NotMerged)?;
        name.changed = changed;
        Ok(from)
    }

    /// `erase_wording`: erases the slot `name` holds `wording` in, as
    /// Adjust Words' narrowing does; `Changed` when it holds no such
    /// wording, `NoWording` when it is the name's last, so an erasure
    /// never forgets a name.
    pub(crate) fn erase_wording(
        &mut self,
        name: &str,
        wording: &str,
    ) -> Result<NameStepKind, NameError> {
        let at = self.live(name)?;
        let name = &mut self.names[at];
        let number = name.number_of(wording).ok_or(NameError::Changed)?;
        if name.wordings.iter().flatten().count() == 1 {
            return Err(NameError::NoWording);
        }
        name.wordings[number as usize] = None;
        Ok(NameStepKind::Erase {
            name: name.id.clone(),
            wording: number,
            text: wording.to_string(),
        })
    }

    /// An `Erase` step's Undo: the text back in its slot, while the slot is
    /// erased. A name that holds the text again since keeps it as it is.
    fn unerase(&mut self, name: &str, wording: WordingNo, text: &str) -> Result<(), NameError> {
        let at = self.live(name)?;
        let name = &mut self.names[at];
        let slot = (name.wordings.get_mut(wording as usize)).ok_or(NameError::Changed)?;
        if slot.is_some() {
            return Err(NameError::Changed);
        }
        if name.wordings.iter().flatten().all(|held| held != text) {
            name.wordings[wording as usize] = Some(text.to_string());
        }
        Ok(())
    }

    /// `forget`: erases every wording of `name` and of each name whose
    /// links pass through it; one with no slot gets an erased one.
    pub(crate) fn forget(&mut self, name: &str) -> Result<(), NameError> {
        self.index(name)?;
        for at in self.reached(name) {
            let name = &mut self.names[at];
            name.wordings.iter_mut().for_each(|slot| *slot = None);
            if name.wordings.is_empty() {
                name.wordings.push(None);
            }
        }
        Ok(())
    }

    /// `forget` of the group the user saw: `seen` holds the ids of
    /// `name` and of each name whose links passed through it, as shown.
    /// `Changed` when the group is not that now (ADR 0130): `name` was
    /// forgotten or linked into another since, or the group gained or
    /// lost a name. Forgotten names show in no group, so none counts.
    pub(crate) fn forget_seen(&mut self, name: &str, seen: &[NameId]) -> Result<(), NameError> {
        let at = self.index(name)?;
        let shown = &self.names[at];
        let group: BTreeSet<&str> = (self.reached(name).into_iter())
            .filter(|&at| !self.names[at].forgotten())
            .map(|at| self.names[at].id.as_str())
            .collect();
        let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
        if shown.forgotten() || shown.merged_into.is_some() || group != seen {
            return Err(NameError::Changed);
        }
        self.forget(name)
    }

    /// `undo`: the step's opposite, while the table is as the step left
    /// it.
    pub(crate) fn undo(&mut self, step: &NameStep) -> Result<(), NameError> {
        self.unchanged_since(step)?;
        match &step.kind {
            // The step's own `custom` comes back (Decision 86).
            NameStepKind::Rename {
                name,
                from,
                to,
                from_custom,
                ..
            } => {
                self.alias_is(name, to)?;
                self.rename(name, from)?;
                self.set_custom(name, *from_custom)
            }
            // A category with no alias left refuses it, as `Changed`
            // would (Decision 85).
            NameStepKind::Category { name, from, to } => {
                self.group_is(name, from.iter().map(|(id, _)| (id, *to)))?;
                for (id, category) in from {
                    let at = self.live(id)?;
                    self.recategorize(at, *category)?;
                }
                Ok(())
            }
            NameStepKind::Merge { name, into } => {
                self.link_is(name, Some(into))?;
                self.unmerge(name).map(drop)
            }
            NameStepKind::Unmerge { name, from } => {
                self.link_is(name, None)?;
                self.merge(name, from)
            }
            NameStepKind::Erase {
                name,
                wording,
                text,
            } => self.unerase(name, *wording, text),
        }
    }

    /// `redo`: the step again, while the table is as the step found it.
    pub(crate) fn redo(&mut self, step: &NameStep) -> Result<(), NameError> {
        self.unchanged_since(step)?;
        match &step.kind {
            NameStepKind::Rename {
                name,
                from,
                to,
                to_custom,
                ..
            } => {
                self.alias_is(name, from)?;
                self.rename(name, to)?;
                self.set_custom(name, *to_custom)
            }
            NameStepKind::Category { name, from, to } => {
                self.group_is(name, from.iter().map(|(id, category)| (id, *category)))?;
                let changed = self.set_category(name, *to)?;
                let mut asked: Vec<_> = from.iter().map(|(id, _)| id).collect();
                let mut done: Vec<_> = changed.iter().map(|(id, _)| id).collect();
                asked.sort();
                done.sort();
                if asked == done {
                    Ok(())
                } else {
                    Err(NameError::Changed)
                }
            }
            NameStepKind::Merge { name, into } => {
                self.link_is(name, None)?;
                self.merge(name, into)
            }
            NameStepKind::Unmerge { name, from } => {
                self.link_is(name, Some(from))?;
                self.unmerge(name).map(drop)
            }
            // Only the slot the step erased: a copy re-added in another
            // slot since is another wording.
            NameStepKind::Erase {
                name,
                wording,
                text,
            } => {
                let at = self.live(name)?;
                if self.names[at].number_of(text) != Some(*wording) {
                    return Err(NameError::Changed);
                }
                self.erase_wording(name, text).map(drop)
            }
        }
    }

    /// `Changed` when a name the step checks changed after the revision
    /// the step accepts for it; a name forgotten since is `Forgotten`,
    /// unknown `Unknown`.
    fn unchanged_since(&self, step: &NameStep) -> Result<(), NameError> {
        for id in step.kind.names() {
            let at = self.live(id)?;
            let accepted = step.at(id).ok_or(NameError::Changed)?;
            if self.names[at].changed > accepted {
                return Err(NameError::Changed);
            }
        }
        Ok(())
    }

    /// Gives `name` back the `custom` a step kept (Decision 86).
    fn set_custom(&mut self, name: &str, custom: bool) -> Result<(), NameError> {
        let at = self.live(name)?;
        self.names[at].custom = custom;
        Ok(())
    }

    /// The `changed` of each name `kind` checks, in its order.
    pub(crate) fn changed_of(&self, kind: &NameStepKind) -> Vec<(NameId, u64)> {
        (kind.names().into_iter())
            .map(|id| {
                let changed = self.name(id).map_or(0, |name| name.changed);
                (id.clone(), changed)
            })
            .collect()
    }

    fn alias_is(&self, name: &str, alias: &str) -> Result<(), NameError> {
        let at = self.live(name)?;
        if self.names[at].alias == alias {
            Ok(())
        } else {
            Err(NameError::Changed)
        }
    }

    fn link_is(&self, name: &str, into: Option<&NameId>) -> Result<(), NameError> {
        let at = self.live(name)?;
        if self.names[at].merged_into.as_ref() == into {
            Ok(())
        } else {
            Err(NameError::Changed)
        }
    }

    /// The names a `set_category` of `name` reaches, leaving out those
    /// forgotten, are exactly `group`, each of its category (Decision 83).
    fn group_is<'a>(
        &self,
        name: &str,
        group: impl Iterator<Item = (&'a NameId, Category)>,
    ) -> Result<(), NameError> {
        self.live(name)?;
        let root = self.shown_id(name).unwrap_or(name);
        let mut reached: Vec<&str> = (self.reached(root).into_iter())
            .filter(|&at| !self.names[at].forgotten())
            .map(|at| self.names[at].id.as_str())
            .collect();
        let mut expected = Vec::new();
        for (id, category) in group {
            let at = self.live(id)?;
            if self.names[at].category != category {
                return Err(NameError::Changed);
            }
            expected.push(id.as_str());
        }
        reached.sort_unstable();
        expected.sort_unstable();
        if reached == expected {
            Ok(())
        } else {
            Err(NameError::Changed)
        }
    }
}
