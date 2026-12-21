//! The table's rules (docs/specs/names.md, "The door"): pure functions of a
//! [`NamesTable`], with no file. The door runs each on the stored table
//! under `.lock`; a refused action returns before it changes anything, and
//! the door writes the table only when it changed.
use super::{
    Held, HeldAs, How, NameError, NameId, NameRef, NameStep, NameStepKind, Named, WordingId,
    table::{By, Decision, Holds, Name, NamesTable, Wording},
    valid_alias,
};
use crate::{
    Category,
    restore::{parse_alias, reserved_alias},
};
use std::collections::{BTreeSet, HashSet};

/// What a door gives a rule for a new name.
pub struct Giver<'a> {
    /// Makes its id.
    pub new_id: &'a mut dyn FnMut() -> Result<NameId, NameError>,
    /// Aliases it gives no name, though none holds them ([`Names::avoid`]).
    pub avoid: &'a HashSet<String>,
}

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
        if self.names[at].forgotten {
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
    pub fn give_alias(
        &mut self,
        category: Category,
        avoid: &HashSet<String>,
    ) -> Result<String, NameError> {
        let alias = (self.next_alias(category, avoid)).ok_or(NameError::NoAlias(category))?;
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
    pub fn note_alias(&mut self, alias: &str) {
        if let Some((category, number)) = parse_alias(alias) {
            self.raise_given(category, number);
        }
    }

    fn push_name(
        &mut self,
        category: Category,
        wordings: Vec<Wording>,
        alias: Option<String>,
        giver: &mut Giver<'_>,
    ) -> Result<usize, NameError> {
        let id = (giver.new_id)()?;
        let (alias, custom) = match alias {
            Some(alias) => {
                self.note_alias(&alias);
                (alias, true)
            }
            None => (self.give_alias(category, giver.avoid)?, false),
        };
        let changed = self.next();
        self.names.push(Name {
            id,
            alias,
            custom,
            earlier: Vec::new(),
            category,
            wordings,
            forgotten: false,
            came_forgotten: false,
            merged_into: None,
            decided: Decision::default(),
            renamed: Decision::default(),
            changed,
        });
        Ok(self.names.len() - 1)
    }

    /// One new name with no wording.
    pub fn new_alone(
        &mut self,
        category: Category,
        giver: &mut Giver<'_>,
    ) -> Result<NameId, NameError> {
        let at = self.push_name(category, Vec::new(), None, giver)?;
        Ok(self.names[at].id.clone())
    }

    /// `name_wordings`: one answer per ask, each seeing the names the
    /// asks before it made.
    pub fn name_wordings(
        &mut self,
        asked: &[(Category, &str)],
        giver: &mut Giver<'_>,
    ) -> Result<Vec<Named>, NameError> {
        let mut answers = Vec::with_capacity(asked.len());
        for &(category, wording) in asked {
            if let Some(held) = self.held(category, wording) {
                answers.push(held);
                continue;
            }
            let made = Wording::new(wording);
            let id = made.id.clone();
            let at = self.push_name(category, vec![made], None, giver)?;
            answers.push(Named::One(NameRef {
                name: self.names[at].id.clone(),
                wording: id,
            }));
        }
        Ok(answers)
    }

    /// The names of `category` that hold `wording`.
    fn holders(&self, category: Category, wording: &str) -> Vec<(&Name, &WordingId)> {
        (self.names.iter())
            .filter(|name| name.category == category && !name.forgotten)
            .filter_map(|name| Some((name, name.holding(wording)?)))
            .collect()
    }

    /// `holders` as one name, when they show as one: the group's root when
    /// it holds the wording, else its earliest holder.
    fn one(&self, holders: &[(&Name, &WordingId)]) -> Option<NameRef> {
        let root = self.shown_id(&holders.first()?.0.id)?;
        let alone = (holders.iter()).all(|(name, _)| self.shown_id(&name.id) == Some(root));
        let (name, id) = (holders.iter())
            .find(|(name, _)| name.id == root)
            .unwrap_or(&holders[0]);
        alone.then(|| NameRef {
            name: name.id.clone(),
            wording: (*id).clone(),
        })
    }

    /// `chosen`: the one name the user chose for `wording`.
    pub fn chosen(&self, category: Category, wording: &str) -> Option<NameRef> {
        let mut holders = self.holders(category, wording);
        holders.retain(|(name, id)| self.decided(name, id));
        self.one(&holders)
    }

    /// `held`: the one name chosen for `wording`, else its holders. One that
    /// holds it as lent counts only beside names whose last find of it left.
    pub fn held(&self, category: Category, wording: &str) -> Option<Named> {
        let mut holders = self.holders(category, wording);
        let finds = |name: &Name, id| name.standing_for(id).any(|held| !held.left);
        let own = |(name, id): &(&Name, &WordingId)| !name.lent(id);
        if !holders.iter().any(own)
            || (holders.iter()).any(|held| own(held) && finds(held.0, held.1))
        {
            holders.retain(own);
        }
        // One taken back is nobody's.
        holders.retain(|held| own(held) || finds(held.0, held.1));
        if holders.is_empty() {
            return None;
        }
        if let Some(one) = (self.chosen(category, wording)).or_else(|| self.one(&holders)) {
            return Some(Named::One(one));
        }
        let mut shown: Vec<NameId> = Vec::new();
        for (name, _) in &holders {
            let root = self.shown_id(&name.id).unwrap_or(&name.id);
            if !shown.iter().any(|id| id == root) {
                shown.push(root.to_string());
            }
        }
        Some(Named::Several(shown))
    }

    /// `held_besides`.
    pub fn held_besides(
        &self,
        category: Category,
        wording: &str,
        apart: &[NameId],
    ) -> Option<NameRef> {
        let mut holders = self.holders(category, wording);
        holders.retain(|(name, id)| !Held::finds_none(name.held(id)) && !apart.contains(&name.id));
        // One given it has the find only where nobody else holds it.
        let found = |(name, id): &(&Name, &WordingId)| name.held(id) != Some(Held::Given);
        if holders.iter().any(found) {
            holders.retain(found);
        }
        (self
            .chosen(category, wording)
            .filter(|chosen| !apart.contains(&chosen.name)))
        .or_else(|| self.one(&holders))
    }

    /// Whether the user decided that `wording`, a text `name` holds, is
    /// `name`'s: a Rename or a merge that stands, or one of those decided a
    /// wording the user corrected to it.
    fn decided(&self, name: &Name, wording: &WordingId) -> bool {
        (name.standing_for(wording))
            .filter(|held| !held.left)
            .any(|held| {
                held.by == By::Chosen || self.grouped(name, &held.id, |decision| decision.here)
            })
    }

    /// Whether a decision on the group `name` shows in now, one `of` takes,
    /// holds its `wording`: a name that parted from the group takes none of
    /// its decisions along.
    pub fn grouped(
        &self,
        name: &Name,
        wording: &WordingId,
        of: impl Fn(&Decision) -> bool,
    ) -> bool {
        let shown = self.shown_id(&name.id);
        (self.names.iter())
            .filter(|by| !by.forgotten)
            .filter(|by| {
                let link = by.merged_into.as_ref().map(|_| &by.decided);
                (link.into_iter().chain([&by.renamed]))
                    .any(|decision| of(decision) && decision.wordings.contains(wording))
            })
            .any(|by| self.shown_id(&by.id) == shown)
    }

    /// The wordings an action on every mention of the name at `at` decides:
    /// not one given with one mention, nor one that left.
    fn decidable(&self, at: usize) -> impl Iterator<Item = WordingId> {
        (self.names[at].wordings.iter())
            .filter(|held| !matches!(held.by, By::Given | By::Lent) && !held.left)
            .map(|held| held.id.clone())
    }

    /// `movable`.
    pub fn movable(&self, name: &str, wording: &str) -> bool {
        let Some((name, id)) =
            (self.name(name)).and_then(|name| Some((name, name.holding(wording)?)))
        else {
            return true;
        };
        (name.standing_for(id))
            .all(|held| held.by == By::Attached && !self.grouped(name, &held.id, |_| true))
    }

    /// `add_wording`: the id `name` holds `wording` under, else a new one,
    /// put there `how`. mdoc's find of one that left brings it back, and one
    /// taken back comes as if it was never there.
    pub fn add_wording(
        &mut self,
        name: &str,
        wording: &str,
        how: How<'_>,
    ) -> Result<(NameRef, NameStepKind), NameError> {
        let index = self.live(name)?;
        let name = &mut self.names[index];
        let by = match how {
            How::Found => By::Attached,
            How::Lent => By::Lent,
            How::Like(like) => match name.holding(like).and_then(|like| name.held(like)) {
                Some(Held::Lent | Held::TakenBack) => By::Lent,
                Some(Held::Given) => By::Given,
                Some(Held::Left) | None => By::Attached,
            },
        };
        if name.holding(wording).is_none() {
            name.wordings.push(Wording {
                by: By::Lent,
                left: true,
                ..Wording::new(wording)
            });
        }
        let held = (self.held_as(&self.names[index].id, wording)).ok_or(NameError::Changed)?;
        let is = match (held.by, held.left) {
            (By::Lent, true) => Some((by, false)),
            (known, true) if by == By::Attached => Some((known, false)),
            _ => None,
        };
        let to = is.map(|(by, left)| HeldAs {
            by,
            left,
            ..held.clone()
        });
        let at = NameRef {
            name: held.name,
            wording: held.wording,
        };
        Ok((at, self.hold(to)))
    }

    /// `new_name`: one name, holding `wordings`, put there by `by`.
    pub fn new_name(
        &mut self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
        by: By,
        giver: &mut Giver<'_>,
    ) -> Result<Vec<NameRef>, NameError> {
        if wordings.is_empty() {
            return Err(NameError::NoWording);
        }
        if let Some(alias) = alias {
            self.check_new_alias(alias, None)?;
        }
        let mut held: Vec<Wording> = Vec::new();
        let mut ids: Vec<WordingId> = Vec::with_capacity(wordings.len());
        for wording in wordings {
            let same = held.iter().find(|w| w.text() == Some(*wording));
            let id = match same {
                Some(same) => same.id.clone(),
                None => {
                    let made = Wording {
                        by,
                        ..Wording::new(wording)
                    };
                    let id = made.id.clone();
                    held.push(made);
                    id
                }
            };
            ids.push(id);
        }
        let at = self.push_name(category, held, alias.map(str::to_string), giver)?;
        let name = &self.names[at].id;
        Ok((ids.into_iter())
            .map(|wording| NameRef {
                name: name.clone(),
                wording,
            })
            .collect())
    }

    /// Refuses an alias `name` (or a new name, for `None`) may not take:
    /// another name's, or one only mdoc gives ([`reserved_alias`]), which a
    /// reply could not tell from a name mdoc gave it to. A name takes back
    /// one it held, reserved or not.
    fn check_new_alias(&self, alias: &str, name: Option<&str>) -> Result<(), NameError> {
        if !valid_alias(alias) {
            return Err(NameError::InvalidAlias);
        }
        self.unheld(alias, name)?;
        match self.alias_holder(alias) {
            None if reserved_alias(alias) => Err(NameError::GeneratedAlias),
            _ => Ok(()),
        }
    }

    /// `AliasHeld` where a name but `name` holds `alias`.
    fn unheld(&self, alias: &str, name: Option<&str>) -> Result<(), NameError> {
        match self.alias_holder(alias).filter(|by| Some(*by) != name) {
            Some(by) => Err(NameError::AliasHeld {
                alias: alias.to_string(),
                by: by.to_string(),
            }),
            None => Ok(()),
        }
    }

    /// `rename`. An alias `name` held before is taken back. Answers the
    /// alias it had.
    pub fn rename(&mut self, name: &str, alias: &str) -> Result<String, NameError> {
        self.live(name)?;
        self.check_new_alias(alias, Some(name))?;
        self.put_alias(name, alias)
    }

    /// [`Self::rename`] to an alias the name had, as Undo and Redo put it
    /// back. The table may not know it had it: a document's names join one
    /// without their earlier aliases.
    fn put_alias(&mut self, name: &str, alias: &str) -> Result<String, NameError> {
        let at = self.live(name)?;
        self.unheld(alias, Some(name))?;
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

    /// [`Self::rename`] as a step; `every`: of every mention, so it decides
    /// `name`'s wordings and, while they show with it, those of the names
    /// merged into it.
    pub fn rename_step(
        &mut self,
        name: &str,
        alias: &str,
        every: bool,
    ) -> Result<NameStepKind, NameError> {
        let at = self.live(name)?;
        let from_custom = self.names[at].custom;
        let from_renamed = self.names[at].renamed.clone();
        let from = self.rename(name, alias)?;
        let mut chosen = Vec::new();
        if every && from != alias {
            chosen.extend(self.decidable(at));
            chosen.retain(|id| {
                let mut own = self.names[at].wordings.iter();
                own.any(|held| held.id == *id && held.by == By::Attached)
            });
            let wordings = (self.reached(name).into_iter())
                .filter(|&member| member != at)
                .flat_map(|member| self.decidable(member))
                .collect();
            self.names[at].renamed = Decision {
                wordings,
                here: true,
            };
            self.put_by(at, &chosen, By::Attached, By::Chosen);
        }
        Ok(NameStepKind::Rename {
            name: name.to_string(),
            from,
            to: alias.to_string(),
            from_custom,
            to_custom: self.names[at].custom,
            chosen,
            from_renamed,
            to_renamed: self.names[at].renamed.clone(),
        })
    }

    /// Each of `wordings` the name at `at` has by `from` is by `to`.
    fn put_by(&mut self, at: usize, wordings: &[WordingId], from: By, to: By) {
        for held in &mut self.names[at].wordings {
            if held.by == from && wordings.contains(&held.id) {
                held.by = to;
            }
        }
    }

    /// `leave_wording`: only one mdoc attached, which no merge or Rename of
    /// its group decided, leaves. The user's choice stays.
    pub fn leave_wording(&mut self, name: &str, wording: &str) -> Result<NameStepKind, NameError> {
        self.live(name)?;
        let leaves = self.movable(name, wording);
        let held = self.held_as(name, wording).filter(|_| leaves);
        let left = held.map(|held| HeldAs { left: true, ..held });
        Ok(self.hold(left))
    }

    /// `choose_wording`.
    pub fn choose_wording(
        &mut self,
        name: &str,
        wording: &str,
        from: &[NameId],
    ) -> Result<NameStepKind, NameError> {
        self.live(name)?;
        let here = self.held_as(name, wording).ok_or(NameError::Changed)?;
        let chosen = HeldAs {
            by: By::Chosen,
            left: false,
            ..here
        };
        let taken = (from.iter())
            .filter(|from| *from != name)
            .filter_map(|from| self.held_as(from, wording))
            .map(|held| HeldAs {
                by: By::Attached,
                left: true,
                ..held
            })
            .collect::<Vec<_>>();
        Ok(self.hold(std::iter::once(chosen).chain(taken)))
    }

    /// How live name `name` holds the text `wording`.
    fn held_as(&self, name: &str, wording: &str) -> Option<HeldAs> {
        let name = self.name(name).filter(|name| !name.forgotten)?;
        let held = (name.wordings.iter()).find(|held| held.text() == Some(wording))?;
        Some(HeldAs {
            name: name.id.clone(),
            wording: held.id.clone(),
            by: held.by,
            left: held.left,
        })
    }

    fn wording_mut(&mut self, at: &HeldAs) -> Option<&mut Wording> {
        (self.names.iter_mut().find(|name| name.id == at.name))
            .and_then(|name| (name.wordings.iter_mut()).find(|held| held.id == at.wording))
    }

    /// Each wording held as `to` says from now on.
    fn hold(&mut self, to: impl IntoIterator<Item = HeldAs>) -> NameStepKind {
        let mut changed = Vec::new();
        for to in to {
            let Some(held) = self.wording_mut(&to) else {
                continue;
            };
            let was = HeldAs {
                by: held.by,
                left: held.left,
                ..to.clone()
            };
            (held.by, held.left) = (to.by, to.left);
            changed.push((was, to));
        }
        NameStepKind::Wordings(changed)
    }

    /// Each wording still held as `from` says is held as `to` says again.
    fn hold_again<'a>(&mut self, changed: impl Iterator<Item = (&'a HeldAs, &'a HeldAs)>) {
        for (from, to) in changed {
            if let Some(held) = self.wording_mut(from)
                && (held.by, held.left) == (from.by, from.left)
            {
                (held.by, held.left) = (to.by, to.left);
            }
        }
    }

    /// `set_category`: the name `name` shows as and every name whose links
    /// pass through it. Answers each name it changed, with the category it
    /// had.
    pub fn set_category(
        &mut self,
        name: &str,
        category: Category,
        giver: &mut Giver<'_>,
    ) -> Result<Vec<(NameId, Category)>, NameError> {
        self.live(name)?;
        let root = self.shown_id(name).unwrap_or(name).to_string();
        let mut from = Vec::new();
        for at in self.reached(&root) {
            // A member already forgotten keeps its category and alias, and
            // is no part of the step (Decision 83).
            if self.names[at].category == category || self.names[at].forgotten {
                continue;
            }
            from.push((self.names[at].id.clone(), self.names[at].category));
            self.recategorize(at, category, giver)?;
        }
        Ok(from)
    }

    /// One name to `category`: a generated alias stays when it is already
    /// of that category (Decision 87), else becomes its latest earlier
    /// generated alias of that category, else a new one.
    fn recategorize(
        &mut self,
        at: usize,
        category: Category,
        giver: &mut Giver<'_>,
    ) -> Result<(), NameError> {
        let changed = self.next();
        let of = |alias: &str| parse_alias(alias).is_some_and(|(of, _)| of == category);
        if !self.names[at].custom && !of(&self.names[at].alias) {
            let earlier = &self.names[at].earlier;
            let taken_back = (earlier.iter().rposition(|alias| of(alias)))
                .map(|index| self.names[at].earlier.remove(index));
            let alias = match taken_back {
                Some(alias) => alias,
                None => self.give_alias(category, giver.avoid)?,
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

    /// `merge`: sets the link, which decides every wording the two groups
    /// hold now, but those given with one mention and those that left.
    pub fn merge(&mut self, name: &str, into: &str) -> Result<(), NameError> {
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
        let root = self.shown_id(into).unwrap_or(into).to_string();
        let decided = [name, &root]
            .into_iter()
            .flat_map(|group| self.reached(group))
            .flat_map(|at| self.decidable(at))
            .collect();
        let changed = self.next();
        let name = &mut self.names[at];
        name.merged_into = Some(into.to_string());
        name.decided = Decision {
            wordings: decided,
            here: true,
        };
        name.changed = changed;
        Ok(())
    }

    /// `unmerge`: clears the link of `name`, and what it decided; names
    /// merged into it stay.
    pub fn unmerge(&mut self, name: &str) -> Result<(NameId, Decision), NameError> {
        let at = self.live(name)?;
        let changed = self.next();
        let name = &mut self.names[at];
        let from = name.merged_into.take().ok_or(NameError::NotMerged)?;
        name.changed = changed;
        Ok((from, std::mem::take(&mut name.decided)))
    }

    /// `correct_wording`: `from` stands for `to` from now on, two texts
    /// `name` holds; `Changed` when it does not.
    pub fn correct_wording(
        &mut self,
        name: &str,
        from: &str,
        to: &str,
    ) -> Result<NameStepKind, NameError> {
        let at = self.live(name)?;
        let name = &mut self.names[at];
        let both = name.holding(from).zip(name.holding(to));
        let (wording, now) = both
            .filter(|(from, to)| from != to)
            .map(|(from, to)| (from.clone(), to.clone()))
            .ok_or(NameError::Changed)?;
        for held in name.wordings.iter_mut().filter(|held| held.id == wording) {
            held.holds = Holds::Now(now.clone());
        }
        Ok(NameStepKind::Correct {
            name: name.id.clone(),
            wording,
            text: from.to_string(),
            now,
        })
    }

    /// A `Correct` step's Undo: the text back under its id, while that
    /// still stands for `now`. Where the name holds the text again since,
    /// under another id, it stands for that one.
    fn uncorrect(
        &mut self,
        name: &str,
        wording: &str,
        text: &str,
        now: &WordingId,
    ) -> Result<(), NameError> {
        let at = self.live(name)?;
        let name = &mut self.names[at];
        let holds = match name.holding(text) {
            Some(again) => Holds::Now(again.clone()),
            None => Holds::Text(text.to_string()),
        };
        let held = (name.wordings.iter_mut().find(|held| held.id == wording))
            .filter(|held| held.holds == Holds::Now(now.clone()))
            .ok_or(NameError::Changed)?;
        held.holds = holds;
        Ok(())
    }

    /// `forget`: `name` and each name whose links pass through it lose
    /// their wordings and are forgotten.
    pub fn forget(&mut self, name: &str) -> Result<(), NameError> {
        self.index(name)?;
        for at in self.reached(name) {
            let name = &mut self.names[at];
            name.wordings.clear();
            name.decided = Decision::default();
            name.renamed = Decision::default();
            name.came_forgotten &= name.forgotten;
            name.forgotten = true;
        }
        Ok(())
    }

    /// `forget` of the group the user saw: `seen` holds the ids of
    /// `name` and of each name whose links passed through it, as shown.
    /// `Changed` when the group is not that now (ADR 0130): `name` was
    /// forgotten or linked into another since, or the group gained or
    /// lost a name. Forgotten names show in no group, so none counts.
    pub fn forget_seen(&mut self, name: &str, seen: &[NameId]) -> Result<(), NameError> {
        let at = self.index(name)?;
        let shown = &self.names[at];
        let group: BTreeSet<&str> = (self.reached(name).into_iter())
            .filter(|&at| !self.names[at].forgotten)
            .map(|at| self.names[at].id.as_str())
            .collect();
        let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
        if shown.forgotten || shown.merged_into.is_some() || group != seen {
            return Err(NameError::Changed);
        }
        self.forget(name)
    }

    /// `undo`: the step's opposite, while the table is as the step left
    /// it.
    pub fn undo(&mut self, step: &NameStep, giver: &mut Giver<'_>) -> Result<(), NameError> {
        self.unchanged_since(step)?;
        match &step.kind {
            // The step's own `custom` comes back (Decision 86).
            NameStepKind::Rename {
                name,
                from,
                to,
                from_custom,
                chosen,
                from_renamed,
                ..
            } => {
                self.alias_is(name, to)?;
                self.put_alias(name, from)?;
                let at = self.live(name)?;
                self.put_by(at, chosen, By::Chosen, By::Attached);
                self.names[at].renamed.clone_from(from_renamed);
                self.set_custom(name, *from_custom)
            }
            // A category with no alias left refuses it, as `Changed`
            // would (Decision 85).
            NameStepKind::Category { name, from, to } => {
                self.group_is(name, from.iter().map(|(id, _)| (id, *to)))?;
                for (id, category) in from {
                    let at = self.live(id)?;
                    self.recategorize(at, *category, giver)?;
                }
                Ok(())
            }
            NameStepKind::Merge { name, into, .. } => {
                self.link_is(name, Some(into))?;
                self.unmerge(name).map(drop)
            }
            NameStepKind::Unmerge {
                name,
                from,
                decided,
            } => {
                self.link_is(name, None)?;
                self.merge(name, from)?;
                let at = self.live(name)?;
                self.names[at].decided.clone_from(decided);
                Ok(())
            }
            NameStepKind::Correct {
                name,
                wording,
                text,
                now,
            } => self.uncorrect(name, wording, text, now),
            NameStepKind::Wordings(changed) => {
                self.hold_again(changed.iter().map(|(was, is)| (is, was)));
                Ok(())
            }
        }
    }

    /// `redo`: the step again, while the table is as the step found it. It
    /// decides what the step decided, not what the names hold since.
    pub fn redo(&mut self, step: &NameStep, giver: &mut Giver<'_>) -> Result<(), NameError> {
        self.unchanged_since(step)?;
        match &step.kind {
            NameStepKind::Rename {
                name,
                from,
                to,
                to_custom,
                chosen,
                to_renamed,
                ..
            } => {
                self.alias_is(name, from)?;
                self.put_alias(name, to)?;
                let at = self.live(name)?;
                self.put_by(at, chosen, By::Attached, By::Chosen);
                self.names[at].renamed.clone_from(to_renamed);
                self.set_custom(name, *to_custom)
            }
            NameStepKind::Category { name, from, to } => {
                self.group_is(name, from.iter().map(|(id, category)| (id, *category)))?;
                let changed = self.set_category(name, *to, giver)?;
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
            NameStepKind::Merge {
                name,
                into,
                decided,
            } => {
                self.link_is(name, None)?;
                self.merge(name, into)?;
                let at = self.live(name)?;
                self.names[at].decided.clone_from(decided);
                Ok(())
            }
            NameStepKind::Wordings(changed) => {
                self.hold_again(changed.iter().map(|(was, is)| (was, is)));
                Ok(())
            }
            NameStepKind::Unmerge { name, from, .. } => {
                self.link_is(name, Some(from))?;
                self.unmerge(name).map(drop)
            }
            // Only the wording the step corrected: the text added again
            // since is another.
            NameStepKind::Correct {
                name,
                wording,
                text,
                now,
            } => {
                let at = self.live(name)?;
                let name = &mut self.names[at];
                if name.holding(text) != Some(wording) || name.now(now).is_none() {
                    return Err(NameError::Changed);
                }
                for held in name.wordings.iter_mut().filter(|held| held.id == *wording) {
                    held.holds = Holds::Now(now.clone());
                }
                Ok(())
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
    /// Whether undoing `kind` hands back a wording of a name something else
    /// uses: what `used` says, a merge into or out of it, or another of its
    /// wordings lent (Q5 on #1961).
    pub fn hands_back_used(&self, kind: &NameStepKind, used: &dyn Fn(&str) -> bool) -> bool {
        let NameStepKind::Wordings(changed) = kind else {
            return false;
        };
        let all = self.views();
        (changed.iter())
            .filter(|(was, _)| was.by == By::Lent && was.left)
            .any(|(_, is)| {
                let Some(name) = all.iter().find(|n| n.id == is.name) else {
                    return false;
                };
                used(&name.id)
                    || name.merged_into.is_some()
                    || (all.iter()).any(|other| other.merged_into.as_ref() == Some(&name.id))
                    || (name.held.iter())
                        .any(|(id, held)| *id != is.wording && *held == super::Held::Lent)
            })
    }

    pub fn changed_of(&self, kind: &NameStepKind) -> Vec<(NameId, u64)> {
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
            .filter(|&at| !self.names[at].forgotten)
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
