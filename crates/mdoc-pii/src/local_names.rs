//! [`LocalNames`]: a table of names in memory, one per owner, that stands
//! in for the Vault's door until the desktop and the ffi hold the Vault's
//! own (#1597 swaps in `VaultNames` and `names_of`, and deletes this type;
//! #1527 Decision 93). It takes names under the ids their mapping gave and
//! the numbers it gave, so a review never gives an alias the mapping holds.
//!
//! Its rules follow docs/specs/names.md in short. Like `VaultNames` it
//! keeps a `changed` revision per name, and `undo` and `redo` refuse a
//! step with `Changed` once a name it checks changed after the revision
//! the step accepts for it (Decision 52; #1645).
use super::{
    Category, Review,
    names::{
        NameCheck, NameError, NameId, NameRef, NameStep, NameStepKind, NameView, Named, Names,
        valid_alias,
    },
    restore::{ExportedIdentity, MAX_ALIAS_NUMBER, parse_alias},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(Clone, Debug)]
struct Name {
    id: NameId,
    alias: String,
    custom: bool,
    earlier: Vec<String>,
    category: Category,
    wordings: Vec<Option<Arc<str>>>,
    merged_into: Option<NameId>,
    /// The revision that last changed it.
    changed: u64,
}

impl Name {
    /// What an action may change of it.
    fn state(&self) -> (String, bool, Category, Option<NameId>, bool) {
        let merged = self.merged_into.clone();
        (
            self.alias.clone(),
            self.custom,
            self.category,
            merged,
            self.forgotten(),
        )
    }
    fn forgotten(&self) -> bool {
        !self.wordings.is_empty() && self.wordings.iter().all(Option::is_none)
    }
    fn number_of(&self, wording: &str) -> Option<u32> {
        (self.wordings.iter())
            .position(|w| w.as_deref() == Some(wording))
            .map(|at| at as u32)
    }
}

#[derive(Clone, Debug, Default)]
struct Table {
    revision: u64,
    names: Vec<Name>,
    at: HashMap<NameId, usize>,
    aliases: HashMap<String, usize>,
    given: HashMap<Category, u64>,
    /// Aliases its mapping retired (a forgotten name's, one Not a name
    /// took): no rename takes one.
    retired: std::collections::HashSet<String>,
}

/// The door over a table in memory: see the module's comment.
#[derive(Debug, Default)]
pub struct LocalNames {
    table: Mutex<Table>,
}

impl LocalNames {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// `names` under their ids, each with its aliases and wordings; an id
    /// held already takes the aliases and wordings it lacks, but for a
    /// forgotten one, which takes no wording. The ids merged into a name
    /// new to it are linked into it.
    pub fn adopt(&self, names: &[ExportedIdentity]) {
        let mut table = self.lock();
        let mut new = HashSet::new();
        let mut taught = false;
        for name in names.iter().filter(|name| !name.id.is_empty()) {
            let at = match table.at.get(&name.id) {
                Some(&at) => at,
                None => table.push_new(
                    &mut new,
                    Name {
                        id: name.id.clone(),
                        alias: name.alias.clone(),
                        custom: name.custom,
                        earlier: Vec::new(),
                        category: name.category,
                        wordings: Vec::new(),
                        merged_into: None,
                        changed: 0,
                    },
                ),
            };
            for alias in std::iter::once(&name.alias).chain(&name.previous) {
                table.hold(at, alias);
            }
            // A forgotten name stays forgotten: no wording of it comes
            // back (rollup #1630, finding 2).
            if table.names[at].forgotten() {
                continue;
            }
            for wording in &name.originals {
                if table.names[at].number_of(wording).is_none() {
                    table.names[at].wordings.push(Some(wording.clone()));
                    taught = true;
                }
            }
        }
        // A name new to it is linked as its mapping links it, a fresh
        // table's every name (#1632's review, round 2, finding 4). A name
        // it held keeps its links: its own merges and unmerges are newer
        // than the mapping's (round 3, finding 2).
        for name in names.iter().filter(|name| !name.id.is_empty()) {
            let Some(&root) = table.at.get(&name.id) else {
                continue;
            };
            for absorbed in name.absorbed.iter().filter(|id| !id.is_empty()) {
                if !table.at.contains_key(absorbed) {
                    let held = &table.names[root];
                    let linked = Name {
                        id: absorbed.clone(),
                        alias: held.alias.clone(),
                        custom: held.custom,
                        earlier: Vec::new(),
                        category: held.category,
                        wordings: Vec::new(),
                        merged_into: None,
                        changed: 0,
                    };
                    table.push_new(&mut new, linked);
                }
                if new.contains(absorbed) {
                    // One it shows apart in another category stays.
                    let _ = table.link(absorbed, &name.id);
                }
            }
        }
        // A wording or name it took is a change an open review's index
        // follows (#1650's review, finding 3).
        if taught || !new.is_empty() {
            table.revision += 1;
        }
    }

    /// Names its mapping forgot, each `(id, alias, category)`: held
    /// forgotten, so no review that still has one gives it a wording back
    /// (#1650's review, finding 1).
    pub fn hold_forgotten(&self, names: &[(NameId, String, Category)]) {
        let mut table = self.lock();
        for (id, alias, category) in names.iter().filter(|(id, _, _)| !id.is_empty()) {
            let at = match table.at.get(id) {
                Some(&at) => at,
                None => table.push(Name {
                    id: id.clone(),
                    custom: false,
                    ..Name::alias_only(alias.clone(), *category)
                }),
            };
            let name = &mut table.names[at];
            if name.wordings.is_empty() {
                name.wordings.push(None);
            }
            name.wordings.iter_mut().for_each(|w| *w = None);
        }
    }

    /// Aliases held now or before by names it does not know: each is
    /// taken for good, by a name with no wording.
    pub fn learn(&self, aliases: impl IntoIterator<Item = String>) {
        let mut table = self.lock();
        for alias in aliases {
            if !table.aliases.contains_key(&alias) {
                let category = parse_alias(&alias).map_or(Category::Other, |(c, _)| c);
                table.push(Name::alias_only(alias, category));
            }
        }
    }

    /// The numbers given, the highest per category: never given again.
    /// Aliases its mapping retired: held for good, and no rename takes one.
    pub fn reserve(&self, aliases: impl IntoIterator<Item = String>) {
        let aliases: Vec<String> = aliases.into_iter().collect();
        self.learn(aliases.iter().cloned());
        self.lock().retired.extend(aliases);
    }

    /// Whether its mapping retired `alias`.
    pub fn retired(&self, alias: &str) -> bool {
        self.lock().retired.contains(alias)
    }

    /// A new name holding `alias` and no wording, unless a name holds it.
    pub fn claim(&self, category: Category, alias: &str) -> Result<NameId, NameError> {
        self.act(|table| {
            if let Some(&by) = table.aliases.get(alias) {
                let by = table.names[by].id.clone();
                return Err(NameError::AliasHeld {
                    alias: alias.to_string(),
                    by,
                });
            }
            let id = super::new_key();
            table.push(Name {
                id: id.clone(),
                custom: false,
                ..Name::alias_only(alias.to_string(), category)
            });
            Ok(id)
        })
    }

    /// The aliases its mapping retired.
    pub fn reserved(&self) -> Vec<String> {
        let mut aliases: Vec<String> = self.lock().retired.iter().cloned().collect();
        aliases.sort();
        aliases
    }

    pub fn learn_given(&self, given: impl IntoIterator<Item = (Category, u64)>) {
        let mut table = self.lock();
        for (category, number) in given {
            table.give(category, number);
        }
    }

    /// The highest number given per category.
    pub fn given(&self) -> Vec<(Category, u64)> {
        let mut given: Vec<_> = self.lock().given.iter().map(|(c, n)| (*c, *n)).collect();
        given.sort_by_key(|(category, _)| *category as u8);
        given
    }

    /// Every alias held, now or before.
    pub fn aliases(&self) -> Vec<String> {
        let mut aliases: Vec<String> = self.lock().aliases.keys().cloned().collect();
        aliases.sort();
        aliases
    }

    /// A new name of `category` that holds an alias and no wording yet: a
    /// mapping's new identity, its id and alias.
    pub fn issue(&self, category: Category) -> Option<(NameId, String)> {
        let mut table = self.lock();
        let alias = table.next_alias(category)?;
        let id = super::new_key();
        table.push(Name {
            id: id.clone(),
            ..Name::alias_only(alias.clone(), category)
        });
        table.revision += 1;
        Some((id, alias))
    }

    /// `review` asks this table from now on, which first takes every name
    /// and alias the review holds, as it was asking before.
    pub fn attach(self: &Arc<Self>, review: &mut Review) {
        self.attach_as(review, false);
    }

    /// [`Self::attach`]; `own`: the table is the review's alone (one it
    /// was restored or moved with), whose names the next table it takes
    /// learns too. A shared table's other names stay with their owner.
    pub(crate) fn attach_as(self: &Arc<Self>, review: &mut Review, own: bool) {
        self.adopt(&review.held_names());
        self.learn(review.text_tokens.iter().cloned());
        if review.names.own
            && let Some(local) = &review.names.local
        {
            let before = local.names();
            self.adopt(&(before.iter().map(exported).collect::<Vec<_>>()));
            let given = (before.iter())
                .flat_map(|n| std::iter::once(&n.alias).chain(&n.earlier))
                .filter_map(|alias| parse_alias(alias));
            self.learn_given(given.collect::<Vec<_>>());
            self.reserve(local.reserved());
        }
        review.set_door(super::Door {
            names: self.clone(),
            local: Some(self.clone()),
            own,
        });
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One action: it changes the table only when it answers `Ok`.
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut Table) -> Result<T, NameError>,
    ) -> Result<T, NameError> {
        let mut table = self.lock();
        let before: Vec<_> = table.names.iter().map(Name::state).collect();
        let answer = rule(&mut table)?;
        table.revision += 1;
        // Each name the action changed, or made, is changed now.
        let revision = table.revision;
        for (at, name) in table.names.iter_mut().enumerate() {
            if before.get(at) != Some(&name.state()) {
                name.changed = revision;
            }
        }
        Ok(answer)
    }

    /// [`Self::act`] for a rule that may be refused after it changed some
    /// of the table: it runs on a copy, kept only when it answers `Ok`.
    fn staged<T>(
        &self,
        rule: impl FnOnce(&mut Table) -> Result<T, NameError>,
    ) -> Result<T, NameError> {
        self.act(|table| {
            let mut copy = table.clone();
            let answer = rule(&mut copy)?;
            *table = copy;
            Ok(answer)
        })
    }

    fn staged_step(
        &self,
        kind: impl FnOnce(&mut Table) -> Result<NameStepKind, NameError>,
    ) -> Result<NameStep, NameError> {
        self.staged(|table| {
            let prior = table.changed();
            let kind = kind(table)?;
            Ok(step_at(kind, &prior, table))
        })
    }

    fn step(
        &self,
        kind: impl FnOnce(&mut Table) -> Result<NameStepKind, NameError>,
    ) -> Result<NameStep, NameError> {
        self.act(|table| {
            let prior = table.changed();
            let kind = kind(table)?;
            Ok(step_at(kind, &prior, table))
        })
    }
}

/// A step its action writes at the table's next revision: each name it
/// checks with the `changed` it had before (`prior`).
fn step_at(kind: NameStepKind, prior: &HashMap<NameId, u64>, table: &Table) -> NameStep {
    let checks = checks(&kind, prior, table.revision + 1);
    NameStep { checks, kind }
}

fn checks(kind: &NameStepKind, prior: &HashMap<NameId, u64>, at: u64) -> Vec<NameCheck> {
    (kind.names().into_iter())
        .map(|name| NameCheck {
            name: name.clone(),
            before: prior.get(name).copied().unwrap_or(0),
            at,
        })
        .collect()
}

/// A view as `adopt` takes it.
fn exported(view: &NameView) -> ExportedIdentity {
    ExportedIdentity {
        id: view.id.clone(),
        absorbed: Vec::new(),
        alias: view.alias.clone(),
        previous: view.earlier.clone(),
        category: view.category,
        custom: view.custom,
        originals: view.wordings.iter().map(|(_, w)| w.clone()).collect(),
    }
}

impl Name {
    fn alias_only(alias: String, category: Category) -> Self {
        Self {
            id: super::new_key(),
            alias,
            custom: true,
            earlier: Vec::new(),
            category,
            wordings: Vec::new(),
            merged_into: None,
            changed: 0,
        }
    }
    fn view(&self) -> NameView {
        NameView {
            id: self.id.clone(),
            alias: self.alias.clone(),
            custom: self.custom,
            earlier: self.earlier.clone(),
            category: self.category,
            wordings: (self.wordings.iter().enumerate())
                .filter_map(|(at, w)| Some((at as u32, w.clone()?)))
                .collect(),
            forgotten: self.forgotten(),
            merged_into: self.merged_into.clone(),
        }
    }
}

impl Table {
    /// [`Self::push`], noting `name` as new.
    fn push_new(&mut self, new: &mut HashSet<NameId>, name: Name) -> usize {
        new.insert(name.id.clone());
        self.push(name)
    }
    /// Each name's `changed`, by id.
    fn changed(&self) -> HashMap<NameId, u64> {
        (self.names.iter())
            .map(|name| (name.id.clone(), name.changed))
            .collect()
    }
    /// `Changed` when a name `step` checks changed after the revision the
    /// step accepts for it, as `VaultNames` checks; a name forgotten since
    /// is `Forgotten`, an unknown one `Unknown`.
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
    fn push(&mut self, name: Name) -> usize {
        let at = self.names.len();
        self.at.insert(name.id.clone(), at);
        for alias in std::iter::once(&name.alias).chain(&name.earlier) {
            self.aliases.entry(alias.clone()).or_insert(at);
            if let Some((category, number)) = parse_alias(alias) {
                self.give(category, number);
            }
        }
        self.names.push(name);
        at
    }
    /// `alias` becomes an earlier alias of name `at`, unless a name holds it.
    fn hold(&mut self, at: usize, alias: &str) {
        if self.aliases.contains_key(alias) {
            return;
        }
        self.aliases.insert(alias.to_string(), at);
        self.names[at].earlier.push(alias.to_string());
        if let Some((category, number)) = parse_alias(alias) {
            self.give(category, number);
        }
    }
    fn give(&mut self, category: Category, number: u64) {
        let given = self.given.entry(category).or_default();
        *given = (*given).max(number);
    }
    fn next_alias(&self, category: Category) -> Option<String> {
        let from = self.given.get(&category).copied().unwrap_or(0) + 1;
        (from..=MAX_ALIAS_NUMBER)
            .map(|number| format!("{}_{number}", category.token()))
            .find(|alias| !self.aliases.contains_key(alias))
    }
    fn index(&self, id: &str) -> Result<usize, NameError> {
        (self.at.get(id).copied()).ok_or_else(|| NameError::Unknown(id.to_string()))
    }
    fn live(&self, id: &str) -> Result<usize, NameError> {
        let at = self.index(id)?;
        match self.names[at].forgotten() {
            true => Err(NameError::Forgotten(id.to_string())),
            false => Ok(at),
        }
    }
    /// The name `at` shows as: the end of its links, or itself when
    /// forgotten.
    fn shown(&self, at: usize) -> usize {
        let mut current = at;
        for _ in 0..=self.names.len() {
            if self.names[current].forgotten() {
                return current;
            }
            match (self.names[current].merged_into.as_deref()).and_then(|id| self.at.get(id)) {
                Some(&next) => current = next,
                None => return current,
            }
        }
        current
    }
    /// Whether `at`'s links pass through `through`, itself included.
    fn passes_through(&self, at: usize, through: usize) -> bool {
        let mut current = Some(at);
        for _ in 0..=self.names.len() {
            match current {
                Some(c) if c == through => return true,
                Some(c) => {
                    current = (self.names[c].merged_into.as_deref())
                        .and_then(|id| self.at.get(id).copied());
                }
                None => return false,
            }
        }
        false
    }
    fn new_name(
        &mut self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<usize, NameError> {
        if wordings.is_empty() {
            return Err(NameError::NoWording);
        }
        let (alias, custom) = match alias {
            Some(alias) => {
                if !valid_alias(alias) {
                    return Err(NameError::InvalidAlias);
                }
                if let Some(&by) = self.aliases.get(alias) {
                    return Err(NameError::AliasHeld {
                        alias: alias.to_string(),
                        by: self.names[by].id.clone(),
                    });
                }
                (alias.to_string(), true)
            }
            None => (
                self.next_alias(category)
                    .ok_or(NameError::NoAlias(category))?,
                false,
            ),
        };
        Ok(self.push(Name {
            id: super::new_key(),
            alias,
            custom,
            earlier: Vec::new(),
            category,
            wordings: wordings.iter().map(|w| Some(Arc::from(*w))).collect(),
            merged_into: None,
            changed: 0,
        }))
    }
    /// `erase_wording`, as `VaultNames` rules it: `Changed` when `id`
    /// holds no such wording, `NoWording` when it is the name's last.
    fn erase_wording(&mut self, id: &str, wording: &str) -> Result<NameStepKind, NameError> {
        let at = self.live(id)?;
        let name = &mut self.names[at];
        let number = name.number_of(wording).ok_or(NameError::Changed)?;
        if name.wordings.iter().flatten().count() == 1 {
            return Err(NameError::NoWording);
        }
        name.wordings[number as usize] = None;
        Ok(NameStepKind::Erase {
            name: id.to_string(),
            wording: number,
            text: wording.to_string(),
        })
    }
    /// An `Erase` step's Undo, as `VaultNames` rules it: the text back in
    /// its erased slot, unless the name holds it again since.
    fn unerase(&mut self, id: &str, wording: u32, text: &str) -> Result<(), NameError> {
        let at = self.live(id)?;
        let name = &mut self.names[at];
        let slot = (name.wordings.get(wording as usize)).ok_or(NameError::Changed)?;
        if slot.is_some() {
            return Err(NameError::Changed);
        }
        if name.number_of(text).is_none() {
            name.wordings[wording as usize] = Some(Arc::from(text));
        }
        Ok(())
    }
    fn rename(&mut self, id: &str, alias: &str) -> Result<NameStepKind, NameError> {
        let at = self.live(id)?;
        if !valid_alias(alias) {
            return Err(NameError::InvalidAlias);
        }
        let from = self.names[at].alias.clone();
        match self.aliases.get(alias) {
            Some(&by) if by != at => {
                return Err(NameError::AliasHeld {
                    alias: alias.to_string(),
                    by: self.names[by].id.clone(),
                });
            }
            _ => {}
        }
        let from_custom = self.names[at].custom;
        if from != alias {
            // An alias another name holds (one it was adopted with) was
            // never its own: it keeps no claim to it.
            let own = self.aliases.get(&from) == Some(&at);
            let name = &mut self.names[at];
            let taken_back = name.earlier.iter().any(|a| a == alias);
            name.earlier.retain(|a| a != alias);
            if own {
                name.earlier.push(from.clone());
            }
            name.alias = alias.to_string();
            name.custom = !(taken_back && parse_alias(alias).is_some());
            self.aliases.insert(alias.to_string(), at);
            if let Some((category, number)) = parse_alias(alias) {
                self.give(category, number);
            }
        }
        Ok(NameStepKind::Rename {
            name: id.to_string(),
            from,
            to: alias.to_string(),
            from_custom,
            to_custom: self.names[at].custom,
        })
    }
    /// Links `name` into `into`, as a merge checks them: both live, `name`
    /// shown as itself, `into` not shown as `name`, one category.
    fn link(&mut self, name: &str, into: &str) -> Result<(), NameError> {
        let (at, target) = (self.live(name)?, self.live(into)?);
        if self.shown(at) != at {
            return Err(NameError::Merged(name.to_string()));
        }
        if self.shown(target) == at {
            return Err(NameError::SameGroup);
        }
        if self.names[at].category != self.names[target].category {
            return Err(NameError::OtherCategory);
        }
        self.names[at].merged_into = Some(into.to_string());
        Ok(())
    }
    /// The group `at` shows in, its names not forgotten.
    fn group(&self, at: usize) -> Vec<usize> {
        let root = self.shown(at);
        (0..self.names.len())
            .filter(|&other| self.shown(other) == root && !self.names[other].forgotten())
            .collect()
    }
    fn set_category(&mut self, members: &[usize], category: Category) -> Result<(), NameError> {
        for &at in members {
            if self.names[at].category == category {
                continue;
            }
            self.names[at].category = category;
            if self.names[at].custom {
                continue;
            }
            // The alias it showed last in that category, else a new one.
            let name = &self.names[at];
            let earlier = (std::iter::once(&name.alias).chain(name.earlier.iter().rev()))
                .find(|a| parse_alias(a).is_some_and(|(c, _)| c == category))
                .cloned();
            let alias = match earlier {
                Some(alias) => alias,
                None => self
                    .next_alias(category)
                    .ok_or(NameError::NoAlias(category))?,
            };
            let id = self.names[at].id.clone();
            self.rename(&id, &alias)?;
            self.names[at].custom = false;
        }
        Ok(())
    }
}

impl Names for LocalNames {
    fn revision(&self) -> u64 {
        self.lock().revision
    }
    fn name(&self, id: &str) -> Option<NameView> {
        let table = self.lock();
        table.at.get(id).map(|&at| table.names[at].view())
    }
    fn shown(&self, id: &str) -> Option<NameView> {
        let table = self.lock();
        let at = *table.at.get(id)?;
        Some(table.names[table.shown(at)].view())
    }
    fn names(&self) -> Vec<NameView> {
        self.lock().names.iter().map(Name::view).collect()
    }
    fn alias_holder(&self, alias: &str) -> Option<NameId> {
        let table = self.lock();
        table
            .aliases
            .get(alias)
            .map(|&at| table.names[at].id.clone())
    }
    fn next_alias(&self, category: Category) -> Option<String> {
        self.lock().next_alias(category)
    }
    fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError> {
        self.staged(|table| {
            let mut answers = Vec::with_capacity(asked.len());
            for &(category, wording) in asked {
                let holders: Vec<(usize, u32)> = (0..table.names.len())
                    .filter(|&at| {
                        table.names[at].category == category && !table.names[at].forgotten()
                    })
                    .filter_map(|at| Some((at, table.names[at].number_of(wording)?)))
                    .collect();
                let mut shown: Vec<usize> =
                    holders.iter().map(|&(at, _)| table.shown(at)).collect();
                shown.sort_unstable();
                shown.dedup();
                answers.push(match shown.as_slice() {
                    [] => {
                        let at = table.new_name(category, &[wording], None)?;
                        Named::One(NameRef {
                            name: table.names[at].id.clone(),
                            wording: 0,
                        })
                    }
                    [root] => {
                        let &(at, number) = (holders.iter())
                            .find(|(at, _)| at == root)
                            .unwrap_or(&holders[0]);
                        Named::One(NameRef {
                            name: table.names[at].id.clone(),
                            wording: number,
                        })
                    }
                    _ => {
                        Named::Several(shown.iter().map(|&at| table.names[at].id.clone()).collect())
                    }
                });
            }
            Ok(answers)
        })
    }
    fn add_wording(&self, name: &str, wording: &str) -> Result<NameRef, NameError> {
        self.act(|table| {
            let at = table.live(name)?;
            let number = match table.names[at].number_of(wording) {
                Some(number) => number,
                None => {
                    table.names[at].wordings.push(Some(Arc::from(wording)));
                    table.names[at].wordings.len() as u32 - 1
                }
            };
            Ok(NameRef {
                name: name.to_string(),
                wording: number,
            })
        })
    }
    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError> {
        self.act(|table| {
            let at = table.new_name(category, wordings, alias)?;
            let id = &table.names[at].id;
            Ok((0..wordings.len() as u32)
                .map(|wording| NameRef {
                    name: id.clone(),
                    wording,
                })
                .collect())
        })
    }
    fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError> {
        self.step(|table| table.rename(name, alias))
    }
    fn set_category(&self, name: &str, category: Category) -> Result<NameStep, NameError> {
        self.staged_step(|table| {
            let at = table.live(name)?;
            let members = table.group(at);
            let from = (members.iter())
                .filter(|&&m| table.names[m].category != category)
                .map(|&m| (table.names[m].id.clone(), table.names[m].category))
                .collect();
            table.set_category(&members, category)?;
            Ok(NameStepKind::Category {
                name: name.to_string(),
                from,
                to: category,
            })
        })
    }
    fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError> {
        self.step(|table| {
            table.link(name, into)?;
            Ok(NameStepKind::Merge {
                name: name.to_string(),
                into: into.to_string(),
            })
        })
    }
    fn unmerge(&self, name: &str) -> Result<NameStep, NameError> {
        self.step(|table| {
            let at = table.live(name)?;
            let from = table.names[at]
                .merged_into
                .take()
                .ok_or(NameError::NotMerged)?;
            Ok(NameStepKind::Unmerge {
                name: name.to_string(),
                from,
            })
        })
    }
    fn forget(&self, name: &str) -> Result<(), NameError> {
        self.act(|table| {
            let at = table.live(name)?;
            for other in 0..table.names.len() {
                if table.passes_through(other, at) {
                    let wordings = &mut table.names[other].wordings;
                    wordings.iter_mut().for_each(|w| *w = None);
                    if wordings.is_empty() {
                        wordings.push(None);
                    }
                }
            }
            Ok(())
        })
    }
    fn erase_wording(&self, name: &str, wording: &str) -> Result<NameStep, NameError> {
        self.step(|table| table.erase_wording(name, wording))
    }
    fn undo(&self, step: &mut NameStep) -> Result<(), NameError> {
        let (prior, at) = self.replay(step, false)?;
        step.checks = checks(&step.kind, &prior, at);
        Ok(())
    }
    fn redo(&self, step: &mut NameStep) -> Result<(), NameError> {
        let (prior, at) = self.replay(step, true)?;
        step.checks = checks(&step.kind, &prior, at);
        Ok(())
    }
}

impl LocalNames {
    /// `step` undone (`again`: done again) while no name it checks changed
    /// past the revision it accepts (Decision 52): the names' `changed`
    /// before, and the revision written.
    fn replay(
        &self,
        step: &NameStep,
        again: bool,
    ) -> Result<(HashMap<NameId, u64>, u64), NameError> {
        match again {
            true => self.again(step),
            false => self.back(step),
        }
    }
    fn back(&self, step: &NameStep) -> Result<(HashMap<NameId, u64>, u64), NameError> {
        let opposite = match &step.kind {
            NameStepKind::Rename {
                name,
                from,
                to,
                from_custom,
                to_custom,
            } => NameStepKind::Rename {
                name: name.clone(),
                from: to.clone(),
                to: from.clone(),
                from_custom: *to_custom,
                to_custom: *from_custom,
            },
            NameStepKind::Merge { name, into } => NameStepKind::Unmerge {
                name: name.clone(),
                from: into.clone(),
            },
            NameStepKind::Unmerge { name, from } => NameStepKind::Merge {
                name: name.clone(),
                into: from.clone(),
            },
            NameStepKind::Category { name, from, to } => {
                return self.recategorize(step, name, from, *to, false);
            }
            NameStepKind::Erase {
                name,
                wording,
                text,
            } => {
                return self.act(|table| {
                    table.unchanged_since(step)?;
                    let prior = table.changed();
                    table.unerase(name, *wording, text)?;
                    Ok((prior, table.revision + 1))
                });
            }
        };
        self.apply(step, &opposite)
    }
    fn again(&self, step: &NameStep) -> Result<(HashMap<NameId, u64>, u64), NameError> {
        if let NameStepKind::Category { name, from, to } = &step.kind {
            return self.recategorize(step, name, from, *to, true);
        }
        self.apply(step, &step.kind)
    }
    /// Issues `kind` for `step` while the table is as it expects, else
    /// `Changed`, checked in the same lock as the write.
    fn apply(
        &self,
        step: &NameStep,
        kind: &NameStepKind,
    ) -> Result<(HashMap<NameId, u64>, u64), NameError> {
        self.act(|table| {
            table.unchanged_since(step)?;
            let prior = table.changed();
            match kind {
                NameStepKind::Rename {
                    name,
                    from,
                    to,
                    to_custom,
                    ..
                } => {
                    let at = table.live(name)?;
                    if table.names[at].alias != *from {
                        return Err(NameError::Changed);
                    }
                    table.rename(name, to)?;
                    table.names[at].custom = *to_custom;
                }
                // A merge done again passes the merge's checks: it never
                // makes a cycle (rollup #1630, finding 5).
                NameStepKind::Merge { name, into } => {
                    table.link(name, into).map_err(|_| NameError::Changed)?;
                }
                NameStepKind::Unmerge { name, from } => {
                    let at = table.live(name)?;
                    if table.names[at].merged_into.as_ref() != Some(from) {
                        return Err(NameError::Changed);
                    }
                    table.names[at].merged_into = None;
                }
                // Only the slot the step erased, as `VaultNames` rules it.
                NameStepKind::Erase {
                    name,
                    wording,
                    text,
                } => {
                    let at = table.live(name)?;
                    if table.names[at].number_of(text) != Some(*wording) {
                        return Err(NameError::Changed);
                    }
                    table.erase_wording(name, text)?;
                }
                NameStepKind::Category { .. } => unreachable!("recategorize"),
            }
            Ok((prior, table.revision + 1))
        })
    }
    /// A `Category` step's opposite (`again`: the step itself).
    fn recategorize(
        &self,
        step: &NameStep,
        name: &str,
        from: &[(NameId, Category)],
        to: Category,
        again: bool,
    ) -> Result<(HashMap<NameId, u64>, u64), NameError> {
        self.staged(|table| {
            table.unchanged_since(step)?;
            let prior = table.changed();
            // The group is exactly the step's names, each as the step
            // left it (Undo) or found it (Redo), as `VaultNames` checks
            // (Decision 83; #1632's review, round 2, finding 3).
            let at = table.live(name)?;
            let mut reached: Vec<&str> = (table.group(at).into_iter())
                .map(|m| table.names[m].id.as_str())
                .collect();
            let mut expected = Vec::new();
            for (id, category) in from {
                let at = table.live(id)?;
                if table.names[at].category != if again { *category } else { to } {
                    return Err(NameError::Changed);
                }
                expected.push(id.as_str());
            }
            reached.sort_unstable();
            expected.sort_unstable();
            if reached != expected {
                return Err(NameError::Changed);
            }
            for (id, category) in from {
                let at = table.index(id)?;
                table.set_category(&[at], if again { to } else { *category })?;
            }
            Ok((prior, table.revision + 1))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (_, alias) = names.issue(Category::Person).unwrap();
        assert_eq!(alias, "PERSON_4");
    }

    #[test]
    fn adopted_names_keep_their_ids_aliases_and_wordings() {
        let names = LocalNames::new();
        let boris = ExportedIdentity {
            id: "b".repeat(32),
            absorbed: Vec::new(),
            alias: "PERSON_7".into(),
            previous: vec!["BORIS".into()],
            category: Category::Person,
            custom: false,
            originals: vec![Arc::from("Boris")],
        };
        names.adopt(std::slice::from_ref(&boris));
        let view = names.name(&boris.id).unwrap();
        assert_eq!(
            (view.alias.as_str(), view.earlier.as_slice()),
            ("PERSON_7", &["BORIS".to_string()][..])
        );
        assert_eq!(names.alias_holder("BORIS"), Some(boris.id.clone()));
        assert_eq!(
            names.next_alias(Category::Person).as_deref(),
            Some("PERSON_8")
        );
        let named = names.name_wordings(&[(Category::Person, "Boris")]).unwrap();
        assert_eq!(
            named,
            [Named::One(NameRef {
                name: boris.id.clone(),
                wording: 0
            })]
        );
    }

    #[test]
    fn a_rename_keeps_its_old_alias_and_undo_and_redo_check_the_table() {
        let names = LocalNames::new();
        let a = names.new_name(Category::Person, &["Anna"], None).unwrap()[0]
            .name
            .clone();
        let b = names.new_name(Category::Person, &["Boris"], None).unwrap()[0]
            .name
            .clone();
        assert!(matches!(
            names.rename(&a, "PERSON_2"),
            Err(NameError::AliasHeld { .. })
        ));
        let mut step = names.rename(&a, "ANNA").unwrap();
        assert_eq!(names.alias_holder("PERSON_1"), Some(a.clone()));
        names.undo(&mut step).unwrap();
        assert_eq!(names.name(&a).unwrap().alias, "PERSON_1");
        assert_eq!(names.undo(&mut step), Err(NameError::Changed));
        names.redo(&mut step).unwrap();
        assert_eq!(names.name(&a).unwrap().alias, "ANNA");
        let mut merged = names.merge(&b, &a).unwrap();
        assert_eq!(names.shown(&b).unwrap().id, a);
        assert_eq!(names.merge(&a, &b), Err(NameError::SameGroup));
        names.undo(&mut merged).unwrap();
        assert_eq!(names.shown(&b).unwrap().id, b);
        names.forget(&b).unwrap();
        assert!(names.name(&b).unwrap().forgotten);
        assert_eq!(
            names.add_wording(&b, "Боря"),
            Err(NameError::Forgotten(b.clone()))
        );
    }

    #[test]
    fn a_category_changes_the_group_and_its_undo_carries_it_back() {
        let names = LocalNames::new();
        let a = names.new_name(Category::Person, &["Acme"], None).unwrap()[0]
            .name
            .clone();
        let b = names.new_name(Category::Person, &["ACME"], None).unwrap()[0]
            .name
            .clone();
        names.merge(&b, &a).unwrap();
        let mut step = names.set_category(&a, Category::Organization).unwrap();
        assert_eq!(names.name(&b).unwrap().category, Category::Organization);
        assert_eq!(names.name(&a).unwrap().alias, "ORG_1");
        names.undo(&mut step).unwrap();
        assert_eq!(names.name(&a).unwrap().alias, "PERSON_1");
        assert_eq!(names.name(&b).unwrap().category, Category::Person);
        names.redo(&mut step).unwrap();
        assert_eq!(names.name(&a).unwrap().alias, "ORG_1");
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
        assert_eq!(names.redo(&mut first), Err(NameError::Changed));
        assert_eq!(names.name(&ann).unwrap().merged_into, None);
    }

    /// #1717: an erasure as `VaultNames` rules it; its Undo puts the text
    /// back in the same slot.
    #[test]
    fn an_erased_wording_comes_back_by_undo_alone() {
        let names = LocalNames::new();
        let ann = names.new_name(Category::Person, &["Mr Ann Lee", "Ann Lee"], None);
        let ann = ann.unwrap()[0].name.clone();
        let wordings = || -> Vec<(u32, String)> {
            let view = names.name(&ann).unwrap();
            view.wordings
                .iter()
                .map(|(no, w)| (*no, w.to_string()))
                .collect()
        };
        let mut erased = names.erase_wording(&ann, "Mr Ann Lee").unwrap();
        assert_eq!(wordings(), [(1, "Ann Lee".to_string())]);
        assert_eq!(
            names.erase_wording(&ann, "Ann Lee"),
            Err(NameError::NoWording)
        );
        assert_eq!(names.erase_wording(&ann, "Ms Lee"), Err(NameError::Changed));
        names.undo(&mut erased).unwrap();
        assert_eq!(
            wordings(),
            [(0, "Mr Ann Lee".to_string()), (1, "Ann Lee".to_string())]
        );
        names.redo(&mut erased).unwrap();
        assert_eq!(wordings(), [(1, "Ann Lee".to_string())]);
        names.rename(&ann, "Ann").unwrap();
        assert_eq!(names.undo(&mut erased), Err(NameError::Changed));
    }

    /// Codex on #1721, finding 4: Redo erases only the slot its step
    /// erased, never a copy of the text re-added in another slot.
    #[test]
    fn redo_erases_the_slot_it_erased_alone() {
        let names = LocalNames::new();
        let ann = names.new_name(Category::Person, &["Mr Ann Lee", "Ann Lee"], None);
        let ann = ann.unwrap()[0].name.clone();
        let mut erased = names.erase_wording(&ann, "Mr Ann Lee").unwrap();
        assert_eq!(names.add_wording(&ann, "Mr Ann Lee").unwrap().wording, 2);
        names.undo(&mut erased).unwrap();
        assert_eq!(names.redo(&mut erased), Err(NameError::Changed));
        let numbers: Vec<u32> = (names.name(&ann).unwrap().wordings.iter())
            .map(|(no, _)| *no)
            .collect();
        assert_eq!(numbers, [1, 2]);
    }
}
