//! A Project's names table held in memory behind the real door
//! ([`mdoc_pii::names::Names`]), until #1597 gives each Project its stored
//! table (`Vault::names`): a [`NamesTable`] built from the Project's
//! mapping, changed by the spec's rules (docs/specs/names.md, The door).
//! Its changes stay in memory.
mod rules;

use mdoc_pii::{
    Category,
    names::{
        NameCheck, NameError, NameId, NameRef, NameStep, NameStepKind, NameView, Named, Names,
    },
};
use mdoc_vault::{Identity, Mapping, NamesTable, names::Name};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(Default)]
struct State {
    table: NamesTable,
    /// The names a document refers to, as far as the stand-in knows: those
    /// it was built with. A name added since is unused until an open
    /// review counts it.
    used: HashSet<NameId>,
    /// Each name as the Project's mapping held it when last taken in: what
    /// the mapping changes since is taken in, and a link it holds is not
    /// undone here.
    saved: HashMap<NameId, Saved>,
}

/// A name as the Project's mapping holds it.
#[derive(Clone, Default)]
struct Saved {
    alias: String,
    originals: Vec<String>,
    merged_into: Option<NameId>,
}

impl Saved {
    fn of(identity: &Identity) -> Self {
        Self {
            alias: identity.alias.clone(),
            originals: identity.originals.clone(),
            merged_into: identity.merged_into.clone(),
        }
    }
}

impl State {
    /// Takes in `mapping`'s identity at `at`, as a name unchanged since
    /// the table began.
    fn push(&mut self, mapping: &Mapping, at: usize, forgotten: &Forgotten) {
        let identity = &mapping.identities[at];
        let Some(category) = Category::ALL
            .into_iter()
            .find(|c| c.token() == identity.category)
        else {
            return;
        };
        let mut wordings: Vec<_> = identity.originals.iter().cloned().map(Some).collect();
        if wordings.is_empty() && forgotten.is(identity) {
            wordings.push(None);
        }
        for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
            rules::note_alias(&mut self.table, alias);
        }
        self.table.names.push(Name {
            id: identity.id.clone(),
            alias: identity.alias.clone(),
            custom: identity.custom,
            earlier: identity.previous.clone(),
            category,
            wordings,
            merged_into: identity.merged_into.clone(),
            changed: 0,
        });
        // A repeated id is its first record's, as the Vault reads it.
        (self.saved)
            .entry(identity.id.clone())
            .or_insert_with(|| Saved::of(identity));
    }

    /// Takes in what the mapping changed in name `at` since `saved`: a
    /// rename, a wording it dropped (Not a name) and a link (a merge made in
    /// a member). Whether it changed anything.
    fn take_in(&mut self, at: usize, saved: &Saved, now: &Identity, mapping: &Mapping) -> bool {
        let mut changed = false;
        if now.alias != saved.alias {
            rules::note_alias(&mut self.table, &now.alias);
            let name = &mut self.table.names[at];
            if name.alias != now.alias {
                let old = std::mem::replace(&mut name.alias, now.alias.clone());
                name.earlier.retain(|alias| *alias != now.alias);
                name.earlier.push(old);
                name.custom = now.custom;
                changed = true;
            }
        }
        let name = &mut self.table.names[at];
        for dropped in (saved.originals.iter()).filter(|o| !now.originals.contains(o)) {
            if let Some(number) = name.number_of(dropped) {
                name.wordings[number as usize] = None;
                changed = true;
            }
        }
        // A name left with no wording is not a forgotten one.
        if name.forgotten() {
            name.wordings.clear();
        }
        if now.merged_into != saved.merged_into
            && let Some(into) = now.merged_into.clone()
        {
            changed |= self.link(at, into, mapping);
        }
        changed
    }

    /// Links name `at` into `into`, as `mapping` does. When that closes a
    /// loop, the first link on it that `mapping` does not hold (one made
    /// here) goes: the mapping's links all stay.
    fn link(&mut self, at: usize, into: NameId, mapping: &Mapping) -> bool {
        if self.table.names[at].merged_into.as_ref() == Some(&into) {
            return false;
        }
        let id = self.table.names[at].id.clone();
        let mut path = Vec::new();
        let mut on = into.clone();
        let closes = loop {
            if on == id {
                break true;
            }
            let Some(next) = (self.table.names.iter()).position(|name| name.id == on) else {
                break false;
            };
            if path.contains(&next) || path.len() > self.table.names.len() {
                break false;
            }
            path.push(next);
            match self.table.names[next].merged_into.clone() {
                Some(after) => on = after,
                None => break false,
            }
        };
        if closes {
            let saved = |name: &Name| {
                (mapping.identity(&name.id)).is_some_and(|i| i.merged_into == name.merged_into)
            };
            let Some(&made_here) = (path.iter()).find(|&&at| !saved(&self.table.names[at])) else {
                return false;
            };
            self.table.names[made_here].merged_into = None;
        }
        self.table.names[at].merged_into = Some(into);
        true
    }

    /// A name new in `mapping` holds `alias` now or held it: a rename made
    /// here to it, by a name the mapping never gave it, goes back.
    fn yield_alias(&mut self, id: &str, alias: &str, mapping: &Mapping) {
        for name in &mut self.table.names {
            let Some(own) = mapping.identity(&name.id).filter(|_| name.id != id) else {
                continue;
            };
            let given = |alias: &str| own.alias == alias || own.previous.iter().any(|p| p == alias);
            if name.alias == alias && !given(alias) {
                name.earlier.retain(|earlier| *earlier != own.alias);
                name.alias = own.alias.clone();
                name.custom = own.custom;
            }
            if !given(alias) {
                name.earlier.retain(|earlier| earlier != alias);
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times a refresh asked the mapping about forgotten groups
    /// (tests).
    pub(super) static FORGOTTEN_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Which of a mapping's identities are forgotten, found in one pass per
/// refresh (#1673 review): `Mapping::is_forgotten` gathers the identity's
/// group each time, so asking it per name made a refresh cubic. As it
/// does, an identity is forgotten when it has no wording left, not by a
/// Not a name, and no group that still shows holds it.
pub(super) struct Forgotten {
    /// The ids in a group that still shows: each exported group's own and
    /// those merged into it.
    shown: HashSet<String>,
}

impl Forgotten {
    pub(super) fn of(mapping: &Mapping) -> Self {
        #[cfg(test)]
        FORGOTTEN_LOOKUPS.with(|n| n.set(n.get() + 1));
        let shown = (mapping.exported().into_iter())
            .flat_map(|group| std::iter::once(group.id).chain(group.absorbed))
            .collect();
        Self { shown }
    }

    pub(super) fn is(&self, identity: &Identity) -> bool {
        identity.originals.is_empty()
            && identity.not_a_name_by.is_none()
            && !self.shown.contains(&identity.id)
    }
}

fn view(name: &Name) -> NameView {
    NameView {
        id: name.id.clone(),
        alias: name.alias.clone(),
        custom: name.custom,
        earlier: name.earlier.clone(),
        category: name.category,
        wordings: (name.wordings.iter().enumerate())
            .filter_map(|(at, slot)| Some((at as u32, Arc::from(slot.as_deref()?))))
            .collect(),
        forgotten: name.forgotten(),
        merged_into: name.merged_into.clone(),
    }
}

pub(crate) struct StandInNames {
    state: Mutex<State>,
    /// How many times it took in its mapping (tests).
    #[cfg(test)]
    refreshes: std::sync::atomic::AtomicUsize,
}

impl StandInNames {
    /// The table `mapping` holds; every name in it counts as used.
    pub(crate) fn from_mapping(mapping: &Mapping) -> Self {
        let mut state = State::default();
        let forgotten = Forgotten::of(mapping);
        for at in 0..mapping.identities.len() {
            state.push(mapping, at, &forgotten);
        }
        state.used = (state.table.names.iter())
            .map(|name| name.id.clone())
            .collect();
        Self {
            state: Mutex::new(state),
            #[cfg(test)]
            refreshes: Default::default(),
        }
    }

    /// Take in what the Project's mapping changed since: new names, unused,
    /// new wordings, wordings dropped, renames, links, and forgetting. A
    /// change made here that the mapping has not changed since stays.
    pub(crate) fn absorb(&self, mapping: &Mapping) {
        #[cfg(test)]
        (self.refreshes).fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut state = self.lock();
        let mut changed = false;
        // Each name's place, found once: a scan per entry made opening a
        // large Project's names quadratic (#1665). A repeated id is its
        // first record's, as the Vault reads it (#1673 review).
        let mut places: HashMap<NameId, usize> = HashMap::new();
        for (at, name) in state.table.names.iter().enumerate() {
            places.entry(name.id.clone()).or_insert(at);
        }
        let forgotten = Forgotten::of(mapping);
        let mut seen = HashSet::new();
        for (at, identity) in mapping.identities.iter().enumerate() {
            if !seen.insert(identity.id.as_str()) {
                continue;
            }
            let Some(&i) = places.get(&identity.id) else {
                for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
                    state.yield_alias(&identity.id, alias, mapping);
                }
                let before = state.table.names.len();
                state.push(mapping, at, &forgotten);
                if state.table.names.len() > before {
                    places.insert(identity.id.clone(), before);
                }
                changed = true;
                continue;
            };
            let saved =
                (state.saved.insert(identity.id.clone(), Saved::of(identity))).unwrap_or_default();
            if !forgotten.is(identity) && !state.table.names[i].forgotten() {
                changed |= state.take_in(i, &saved, identity, mapping);
            }
            let name = &mut state.table.names[i];
            if forgotten.is(identity) {
                if !name.forgotten() {
                    if name.wordings.is_empty() {
                        name.wordings.push(None);
                    }
                    name.wordings.iter_mut().for_each(|slot| *slot = None);
                    changed = true;
                }
                continue;
            }
            for original in &identity.originals {
                if name.number_of(original).is_none() && !name.forgotten() {
                    name.wordings.push(Some(original.clone()));
                    changed = true;
                }
            }
        }
        if changed {
            state.table.revision += 1;
        }
    }

    /// How many times it took in its mapping (tests).
    #[cfg(test)]
    pub(crate) fn refreshes(&self) -> usize {
        (self.refreshes).load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A member saved names `ids` into the Project: a document refers to
    /// them.
    pub(crate) fn mark_used<'a>(&self, ids: impl IntoIterator<Item = &'a str>) {
        let mut state = self.lock();
        let before = state.used.len();
        state.used.extend(ids.into_iter().map(String::from));
        if state.used.len() != before {
            state.table.revision += 1;
        }
    }

    /// The names a document refers to, as far as the stand-in knows.
    pub(crate) fn names_in_use(&self) -> HashSet<NameId> {
        self.lock().used.clone()
    }

    /// Whether name `id`'s link is one the Project's mapping holds: the
    /// mapping keeps a Project's merges (#1527 Decision 19), so it has no
    /// Unmerge here, and Forget takes the name with the one it joined.
    pub(crate) fn saved_link(&self, id: &str) -> bool {
        let state = self.lock();
        let link = state.table.name(id).and_then(|n| n.merged_into.as_ref());
        (state.saved.get(id))
            .is_some_and(|saved| link.is_some() && saved.merged_into.as_ref() == link)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Applies `rule` to a copy of the table; keeps it, one revision later,
    /// only when it changed. Answers with the revision after.
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let mut state = self.lock();
        let mut table = state.table.clone();
        let answer = rule(&mut table)?;
        if table != state.table {
            table.revision = state.table.revision + 1;
            state.table = table;
        }
        Ok((answer, state.table.revision))
    }

    /// An action that leaves a [`NameStep`]: each name it checks, with its
    /// `changed` before and the revision the action wrote.
    fn step(
        &self,
        rule: impl FnOnce(&mut NamesTable) -> Result<NameStepKind, NameError>,
    ) -> Result<NameStep, NameError> {
        let ((kind, before), at) = self.act(|table| {
            let changed: Vec<u64> = table.names.iter().map(|name| name.changed).collect();
            let kind = rule(table)?;
            let before = (kind.names().into_iter())
                .map(|id| {
                    let index = table.names.iter().position(|name| &name.id == id);
                    (id.clone(), index.and_then(|at| changed.get(at)).copied())
                })
                .collect::<Vec<_>>();
            Ok((kind, before))
        })?;
        let checks = (before.into_iter())
            .map(|(name, before)| NameCheck {
                name,
                before: before.unwrap_or(0),
                at,
            })
            .collect();
        Ok(NameStep { checks, kind })
    }

    /// `undo` or `redo` of `step` by `rule`; the step's checks become the
    /// write it made (Decision 84).
    fn replay(
        &self,
        step: &mut NameStep,
        rule: impl FnOnce(&mut NamesTable, &NameStep) -> Result<(), NameError>,
    ) -> Result<(), NameError> {
        let (before, at) = self.act(|table| {
            let before = rules::changed_of(table, &step.kind);
            rule(table, step)?;
            Ok(before)
        })?;
        step.checks = (before.into_iter())
            .map(|(name, before)| NameCheck { name, before, at })
            .collect();
        Ok(())
    }
}

impl Names for StandInNames {
    fn revision(&self) -> u64 {
        self.lock().table.revision
    }

    fn name(&self, id: &str) -> Option<NameView> {
        self.lock().table.name(id).map(view)
    }

    fn shown(&self, id: &str) -> Option<NameView> {
        let state = self.lock();
        let shown = state.table.shown_id(id)?;
        state.table.name(shown).map(view)
    }

    fn names(&self) -> Vec<NameView> {
        self.lock().table.names.iter().map(view).collect()
    }

    fn alias_holder(&self, alias: &str) -> Option<NameId> {
        self.lock().table.alias_holder(alias).map(str::to_string)
    }

    fn next_alias(&self, category: Category) -> Option<String> {
        self.lock().table.next_alias(category)
    }

    fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError> {
        self.act(|table| rules::name_wordings(table, asked))
            .map(|(answer, _)| answer)
    }

    fn add_wording(&self, name: &str, wording: &str) -> Result<NameRef, NameError> {
        self.act(|table| rules::add_wording(table, name, wording))
            .map(|(answer, _)| answer)
    }

    fn new_name(
        &self,
        category: Category,
        wordings: &[&str],
        alias: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError> {
        self.act(|table| rules::new_name(table, category, wordings, alias))
            .map(|(answer, _)| answer)
    }

    fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError> {
        self.step(|table| {
            let custom = |table: &NamesTable| table.name(name).is_some_and(|name| name.custom);
            let from_custom = custom(table);
            let from = rules::rename(table, name, alias)?;
            Ok(NameStepKind::Rename {
                name: name.to_string(),
                from,
                to: alias.to_string(),
                from_custom,
                to_custom: custom(table),
            })
        })
    }

    fn set_category(&self, name: &str, category: Category) -> Result<NameStep, NameError> {
        self.step(|table| {
            let from = rules::set_category(table, name, category)?;
            Ok(NameStepKind::Category {
                name: name.to_string(),
                from,
                to: category,
            })
        })
    }

    fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError> {
        self.step(|table| {
            rules::merge(table, name, into)?;
            Ok(NameStepKind::Merge {
                name: name.to_string(),
                into: into.to_string(),
            })
        })
    }

    fn unmerge(&self, name: &str) -> Result<NameStep, NameError> {
        if self.saved_link(name) {
            return Err(NameError::Changed);
        }
        self.step(|table| {
            let from = rules::unmerge(table, name)?;
            Ok(NameStepKind::Unmerge {
                name: name.to_string(),
                from,
            })
        })
    }

    fn forget(&self, name: &str) -> Result<(), NameError> {
        self.act(|table| rules::forget(table, name)).map(drop)
    }

    fn undo(&self, step: &mut NameStep) -> Result<(), NameError> {
        self.replay(step, rules::undo)
    }

    fn redo(&self, step: &mut NameStep) -> Result<(), NameError> {
        self.replay(step, rules::redo)
    }
}

/// Each Project's stand-in table, by the Project's id: built from its
/// mapping when first asked for, then taking in what the mapping gains.
#[derive(Default)]
pub(crate) struct StandInTables(RefCell<HashMap<String, Arc<StandInNames>>>);

impl StandInTables {
    /// Project `id`'s table, up to date with `mapping`.
    pub(crate) fn of(&self, id: &str, mapping: &Mapping) -> Arc<StandInNames> {
        let mut tables = self.0.borrow_mut();
        if let Some(table) = tables.get(id) {
            table.absorb(mapping);
            return table.clone();
        }
        let table = Arc::new(StandInNames::from_mapping(mapping));
        tables.insert(id.to_string(), table.clone());
        table
    }

    /// Project `id` is gone; a table asked for again starts from its
    /// mapping.
    pub(crate) fn remove(&self, id: &str) {
        self.0.borrow_mut().remove(id);
    }
}
