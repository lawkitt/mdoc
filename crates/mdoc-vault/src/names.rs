//! A table of names per Project and per Unfiled Document, and its one door
//! (docs/specs/names.md, ADR 0134). The table is a record of its own,
//! sealed at `names/<owner id>.enc` outside the manifest; only the door
//! and `admit` change it.
//!
//! [`VaultNames`] is the door to a stored table: each action is one
//! transaction under `.lock` that checks its owner, reads the table as
//! stored, applies one rule ([`rules`]) and writes the table only when it
//! changed. [`MemoryNames`] applies the same rules to a table in memory,
//! for a review begun before the Vault.
mod admit;
mod moving;
mod replies;
mod rules;
#[cfg(test)]
mod tests;

use crate::{
    ObjectKind, VaultError,
    manifest::{LoadError, Record, load, names_path},
    records::{Document, Project},
    seal::{Unseal, read_limited},
    vault::Access,
};
pub use admit::{Incoming, IncomingName, Standing, Uses, admit};
use mdoc_pii::{
    Category,
    names::{
        NameCheck, NameError, NameId, NameRef, NameStep, NameStepKind, NameView, Named, Names,
        WordingNo,
    },
    restore::MAX_ALIAS_NUMBER,
};
pub use moving::{Carried, Carry, Refused, carry};
use rules::NewId;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

/// Whose table: a Project's, or an Unfiled Document's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Project(String),
    /// An Unfiled Document.
    Document(String),
}

impl Owner {
    /// The Project's or the Document's id, which names its table's file.
    pub fn id(&self) -> &str {
        match self {
            Self::Project(id) | Self::Document(id) => id,
        }
    }
}

/// One owner's names. A missing record is an empty table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamesTable {
    /// +1 per transaction that changed the table.
    pub revision: u64,
    /// In creation order. A name is never removed.
    pub names: Vec<Name>,
    /// The highest number given, by category.
    pub given: Vec<(Category, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    /// Its earlier aliases, oldest first: still its own for good.
    pub earlier: Vec<String>,
    pub category: Category,
    /// Index: the wording's number; `None`: erased.
    pub wordings: Vec<Option<String>>,
    pub merged_into: Option<NameId>,
    /// The revision of its last alias, category or link change.
    pub changed: u64,
}

impl Name {
    /// It has slots and every one is erased: computed, never stored.
    pub fn forgotten(&self) -> bool {
        !self.wordings.is_empty() && self.wordings.iter().all(Option::is_none)
    }

    /// The number of the slot holding `wording`, not erased.
    pub fn number_of(&self, wording: &str) -> Option<WordingNo> {
        (self.wordings.iter())
            .position(|slot| slot.as_deref() == Some(wording))
            .map(|at| at as WordingNo)
    }

    fn view(&self) -> NameView {
        NameView {
            id: self.id.clone(),
            alias: self.alias.clone(),
            custom: self.custom,
            earlier: self.earlier.clone(),
            category: self.category,
            wordings: (self.wordings.iter().enumerate())
                .filter_map(|(at, slot)| Some((at as WordingNo, Arc::from(slot.as_deref()?))))
                .collect(),
            forgotten: self.forgotten(),
            merged_into: self.merged_into.clone(),
        }
    }
}

impl NamesTable {
    pub fn name(&self, id: &str) -> Option<&Name> {
        self.names.iter().find(|name| name.id == id)
    }

    /// The id `id` shows as: the end of its links; a forgotten name shows
    /// as itself whatever its link.
    pub fn shown_id<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        let mut at = self.name(id)?;
        if at.forgotten() {
            return Some(&at.id);
        }
        // Bounded: the rules never make a cycle, and a damaged table must
        // not hang a read.
        for _ in 0..self.names.len() {
            match at.merged_into.as_deref().and_then(|into| self.name(into)) {
                Some(next) => at = next,
                None => break,
            }
        }
        Some(&at.id)
    }

    /// The name that holds `alias`, current or earlier.
    pub fn alias_holder(&self, alias: &str) -> Option<&str> {
        (self.names.iter())
            .find(|name| name.alias == alias || name.earlier.iter().any(|held| held == alias))
            .map(|name| name.id.as_str())
    }

    /// The alias a new name of `category` would get: `<TOKEN>_<n>`, the
    /// first number above `given` whose alias no name holds or held;
    /// `None` past [`MAX_ALIAS_NUMBER`], the most
    /// [`mdoc_pii::restore::parse_alias`] reads.
    pub fn next_alias(&self, category: Category) -> Option<String> {
        let given = (self.given.iter())
            .find(|(of, _)| *of == category)
            .map_or(0, |(_, number)| *number);
        (given + 1..=MAX_ALIAS_NUMBER)
            .map(|number| format!("{}_{number}", category.token()))
            .find(|alias| self.alias_holder(alias).is_none())
    }

    fn view_of(&self, id: &str) -> Option<NameView> {
        self.name(id).map(Name::view)
    }
    /// Every name of the table as its door reads it.
    pub fn views(&self) -> Vec<NameView> {
        self.names.iter().map(Name::view).collect()
    }
}

/// How a door reaches its table: reads from memory, actions as one
/// transaction each.
trait Door {
    fn current(&self) -> Arc<NamesTable>;
    /// [`Names::reload`].
    fn reload_stored(&self) -> Result<bool, NameError> {
        Ok(false)
    }
    /// Applies `rule` to the table as stored; writes it, one revision
    /// later, only when it changed. Answers with the revision after.
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError>;

    /// An action that leaves a [`NameStep`]: built in its transaction,
    /// from the table as stored and the revision it wrote.
    fn step(
        &self,
        rule: impl FnOnce(&mut NamesTable) -> Result<NameStepKind, NameError>,
    ) -> Result<NameStep, NameError> {
        let ((kind, before), at) = self.act(|table, _| {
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
        let (before, at) = self.act(|table, _| {
            let before = table.changed_of(&step.kind);
            rule(table, step)?;
            Ok(before)
        })?;
        step.checks = (before.into_iter())
            .map(|(name, before)| NameCheck { name, before, at })
            .collect();
        Ok(())
    }
}

/// `Names` for a [`Door`]: the orphan rule allows no blanket impl.
macro_rules! door {
    ($door:ty) => {
        impl Names for $door {
            fn revision(&self) -> u64 {
                self.current().revision
            }
            fn reload(&self) -> Result<bool, NameError> {
                self.reload_stored()
            }
            fn name(&self, id: &str) -> Option<NameView> {
                self.current().view_of(id)
            }
            fn shown(&self, id: &str) -> Option<NameView> {
                let table = self.current();
                table.shown_id(id).and_then(|shown| table.view_of(shown))
            }
            fn names(&self) -> Vec<NameView> {
                self.current().views()
            }
            fn alias_holder(&self, alias: &str) -> Option<NameId> {
                self.current().alias_holder(alias).map(str::to_string)
            }
            fn next_alias(&self, category: Category) -> Option<String> {
                self.current().next_alias(category)
            }
            fn name_wordings(&self, asked: &[(Category, &str)]) -> Result<Vec<Named>, NameError> {
                self.act(|table, new_id| table.name_wordings(asked, new_id))
                    .map(|(answer, _)| answer)
            }
            fn add_wording(&self, name: &str, wording: &str) -> Result<NameRef, NameError> {
                self.act(|table, _| table.add_wording(name, wording))
                    .map(|(answer, _)| answer)
            }
            fn new_name(
                &self,
                category: Category,
                wordings: &[&str],
                alias: Option<&str>,
            ) -> Result<Vec<NameRef>, NameError> {
                self.act(|table, new_id| table.new_name(category, wordings, alias, new_id))
                    .map(|(answer, _)| answer)
            }
            fn rename(&self, name: &str, alias: &str) -> Result<NameStep, NameError> {
                self.step(|table| {
                    let custom =
                        |table: &NamesTable| table.name(name).is_some_and(|name| name.custom);
                    let from_custom = custom(table);
                    let from = table.rename(name, alias)?;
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
                    let from = table.set_category(name, category)?;
                    Ok(NameStepKind::Category {
                        name: name.to_string(),
                        from,
                        to: category,
                    })
                })
            }
            fn merge(&self, name: &str, into: &str) -> Result<NameStep, NameError> {
                self.step(|table| {
                    table.merge(name, into)?;
                    Ok(NameStepKind::Merge {
                        name: name.to_string(),
                        into: into.to_string(),
                    })
                })
            }
            fn unmerge(&self, name: &str) -> Result<NameStep, NameError> {
                self.step(|table| {
                    let from = table.unmerge(name)?;
                    Ok(NameStepKind::Unmerge {
                        name: name.to_string(),
                        from,
                    })
                })
            }
            fn forget(&self, name: &str) -> Result<(), NameError> {
                self.act(|table, _| table.forget(name)).map(drop)
            }
            fn erase_wording(&self, name: &str, wording: &str) -> Result<NameStep, NameError> {
                self.step(|table| table.erase_wording(name, wording))
            }
            fn undo(&self, step: &mut NameStep) -> Result<(), NameError> {
                self.replay(step, NamesTable::undo)
            }
            fn redo(&self, step: &mut NameStep) -> Result<(), NameError> {
                self.replay(step, NamesTable::redo)
            }
        }
    };
}

/// Applies `rule` to a copy of `stored`: the copy one revision later when
/// it changed, else `None`.
fn apply<T>(
    stored: &NamesTable,
    rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
) -> Result<(T, Option<NamesTable>), NameError> {
    let mut table = stored.clone();
    let mut new_id = || crate::new_id().map_err(|e| NameError::Store(e.to_string()));
    let answer = rule(&mut table, &mut new_id)?;
    if table == *stored {
        return Ok((answer, None));
    }
    table.revision = stored.revision + 1;
    Ok((answer, Some(table)))
}

/// A reload's error as its door says it: an owner gone or filed is
/// `Gone`.
fn reload_error(error: VaultError) -> NameError {
    match error {
        VaultError::NotFound { .. } => NameError::Gone,
        other => store_error(other),
    }
}

fn store_error(error: impl std::fmt::Display) -> NameError {
    NameError::Store(error.to_string())
}

/// The door to one owner's stored table. One per owner in a process
/// ([`crate::Vault::names`]): every window shares it.
pub struct VaultNames {
    access: Access,
    owner: Owner,
    table: Mutex<Arc<NamesTable>>,
    /// A commit another handle left changed the table since `reload`.
    took: AtomicBool,
}

impl VaultNames {
    pub(crate) fn new(access: Access, owner: Owner, table: NamesTable) -> Self {
        Self {
            access,
            owner,
            table: Mutex::new(Arc::new(table)),
            took: AtomicBool::new(false),
        }
    }

    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// The table as this handle last read or wrote it.
    pub fn table(&self) -> Arc<NamesTable> {
        Arc::clone(&self.memory())
    }

    /// Reads the table as stored; `true` when its revision differs from
    /// the one in memory. Publishes it under `.lock`, as an action does,
    /// so an older table never replaces a newer one. `NotFound` when the
    /// owner is gone or filed: a deleted owner's table is never shown.
    pub fn reload(&self) -> Result<bool, VaultError> {
        let _lock = self.access.held_lock()?;
        check_owner(&self.access, &self.owner, None)?;
        let stored = read_table(&self.access, &self.owner)?;
        let mut memory = self.memory();
        let changed = memory.revision != stored.revision;
        *memory = Arc::new(stored);
        Ok(changed | self.took.swap(false, Ordering::SeqCst))
    }

    /// Takes `table`, which a commit just wrote under `.lock`; `found`: one
    /// another handle left, which `reload` then reports.
    pub(crate) fn took(&self, table: NamesTable, found: bool) {
        *self.memory() = Arc::new(table);
        self.took.fetch_or(found, Ordering::SeqCst);
    }

    fn memory(&self) -> MutexGuard<'_, Arc<NamesTable>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Shows `table`, which a Vault transaction wrote under `.lock`.
    pub(crate) fn publish(&self, table: NamesTable) {
        *self.memory() = Arc::new(table);
    }

    /// [`Names::forget`] of the group the user saw, `seen` (the ids of
    /// `name` and of each name whose links passed through it), checked in
    /// the same transaction as the erase: `Changed` when another handle
    /// changed the group since (ADR 0130).
    pub fn forget_seen(&self, name: &str, seen: &[NameId]) -> Result<(), NameError> {
        self.act_for(None, |table, _| table.forget_seen(name, seen))
            .map(drop)
    }

    /// One transaction for `document` (`None`: for no document).
    fn act_for<T>(
        &self,
        document: Option<&str>,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let _lock = self.access.write_lock().map_err(door_error)?;
        check_owner(&self.access, &self.owner, document).map_err(door_error)?;
        let stored = read_table(&self.access, &self.owner).map_err(store_error)?;
        let (answer, changed) = match apply(&stored, rule) {
            Ok(applied) => applied,
            Err(error) => {
                *self.memory() = Arc::new(stored);
                return Err(error);
            }
        };
        let table = match changed {
            Some(table) => {
                if let Err(error) = write_table(&self.access, &self.owner, &table) {
                    // The memory shows what is stored, whether or not the
                    // write landed before it failed.
                    if let Ok(now) = read_table(&self.access, &self.owner) {
                        *self.memory() = Arc::new(now);
                    }
                    return Err(store_error(error));
                }
                table
            }
            None => stored,
        };
        let revision = table.revision;
        *self.memory() = Arc::new(table);
        Ok((answer, revision))
    }
}

impl Door for VaultNames {
    fn reload_stored(&self) -> Result<bool, NameError> {
        self.reload().map_err(reload_error)
    }
    fn current(&self) -> Arc<NamesTable> {
        self.table()
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        self.act_for(None, rule)
    }
}
door!(VaultNames);

/// The door a review acts through ([`crate::Vault::names_of`]): each
/// action also checks that its document is still the owner's.
pub(crate) struct DocumentNames {
    pub(crate) names: Arc<VaultNames>,
    pub(crate) document: String,
}

impl Door for DocumentNames {
    fn current(&self) -> Arc<NamesTable> {
        self.names.table()
    }
    fn reload_stored(&self) -> Result<bool, NameError> {
        self.names.reload().map_err(reload_error)
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        self.names.act_for(Some(&self.document), rule)
    }
}
door!(DocumentNames);

/// The table's rules over a table in memory, with no file: a review begun
/// before the Vault (docs/specs/names-move-undo.md).
#[derive(Debug, Default)]
pub struct MemoryNames {
    table: Mutex<Arc<NamesTable>>,
}

impl MemoryNames {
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
        NamesTable::clone(&self.memory())
    }

    fn memory(&self) -> MutexGuard<'_, Arc<NamesTable>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Door for MemoryNames {
    fn current(&self) -> Arc<NamesTable> {
        Arc::clone(&self.memory())
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, NewId<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let mut memory = self.memory();
        let (answer, changed) = apply(&memory, rule)?;
        if let Some(table) = changed {
            *memory = Arc::new(table);
        }
        Ok((answer, memory.revision))
    }
}
door!(MemoryNames);

/// Under `.lock`: `owner` still stands, and `document`, when given, is
/// still in it. `NotFound` otherwise: an Unfiled owner filed since counts
/// as gone.
pub(crate) fn check_owner(
    access: &Access,
    owner: &Owner,
    document: Option<&str>,
) -> Result<(), VaultError> {
    let gone = |kind, id: &str| VaultError::NotFound {
        kind,
        id: id.to_string(),
    };
    match owner {
        Owner::Project(id) => {
            // Opened, not only found: a Project sealed under another key
            // is `Damaged`, and its table is never made or changed.
            loaded::<Project>(access, id)?;
            if let Some(document) = document
                && place_of(access, document)?.as_deref() != Some(id.as_str())
            {
                return Err(gone(ObjectKind::Document, document));
            }
        }
        Owner::Document(id) => {
            if place_of(access, id)?.is_some() {
                return Err(gone(ObjectKind::Document, id));
            }
            if let Some(document) = document.filter(|document| document != id) {
                return Err(gone(ObjectKind::Document, document));
            }
        }
    }
    Ok(())
}

/// The Project Document `id` is in.
fn place_of(access: &Access, id: &str) -> Result<Option<String>, VaultError> {
    Ok(loaded::<Document>(access, id)?.project)
}

/// Record `id`, opened and authenticated under this Vault's key.
fn loaded<R: Record>(access: &Access, id: &str) -> Result<R, VaultError> {
    access.settled(
        || match load::<R>(&access.sealer, &R::path(&access.root, id), id) {
            Ok((record, _)) => Ok(record),
            Err(LoadError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                Err(VaultError::NotFound {
                    kind: R::KIND,
                    id: id.to_string(),
                })
            }
            Err(LoadError::Io(e)) => Err(e.into()),
            Err(LoadError::Rejected | LoadError::Damaged) => Err(VaultError::Damaged {
                kind: R::KIND,
                id: id.to_string(),
            }),
        },
    )
}

/// A Vault error as the door answers it: a missing owner or document is
/// `Gone`; anything else is a write that failed.
fn door_error(error: VaultError) -> NameError {
    match error {
        VaultError::NotFound { .. } => NameError::Gone,
        error => store_error(error),
    }
}

/// `owner`'s table as stored: empty when there is none, `Damaged` when it
/// does not open.
pub(crate) fn read_table(access: &Access, owner: &Owner) -> Result<NamesTable, VaultError> {
    access.settled(|| stored_table(access, owner.id()))
}

fn stored_table(access: &Access, id: &str) -> Result<NamesTable, VaultError> {
    let damaged = || VaultError::Damaged {
        kind: ObjectKind::Names,
        id: id.to_string(),
    };
    let mut file = match File::open(names_path(&access.root, id)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(NamesTable::default()),
        Err(e) => return Err(e.into()),
    };
    let bytes = match read_limited(&mut file) {
        Ok(bytes) => bytes,
        Err(Unseal::Io(e)) => return Err(e.into()),
        Err(_) => return Err(damaged()),
    };
    let plain = (access.sealer)
        .open(ObjectKind::Names, id, &bytes)
        .map_err(|_| damaged())?;
    serde_json::from_slice(&plain).map_err(|_| damaged())
}

/// Writes `owner`'s table; `.lock` is held.
pub(crate) fn write_table(
    access: &Access,
    owner: &Owner,
    table: &NamesTable,
) -> Result<(), VaultError> {
    let id = owner.id();
    let path = names_path(&access.root, id);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let plain = serde_json::to_vec(table).map_err(io::Error::other)?;
    access.write_object(ObjectKind::Names, id, &path, &plain)?;
    Ok(())
}
