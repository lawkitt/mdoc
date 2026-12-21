//! A table of names per Project and per Unfiled Document, and its one door
//! (docs/specs/names.md, ADR 0134). The table is a record of its own,
//! sealed at `names/<owner id>.enc` outside the manifest; only the door
//! and `admit` change it.
//!
//! [`VaultNames`] is the door to a stored table: each action is one
//! transaction under `.lock` that checks its owner, reads the table as
//! stored, applies one rule of [`NamesTable`] and writes the table only
//! when it changed.
mod admit;
mod moving;
mod replies;
#[cfg(test)]
mod tests;

use crate::{
    ObjectKind, VaultError,
    device::Device,
    manifest::{LoadError, Record, load, names_path},
    records::{Document, Project},
    seal::{Unseal, read_limited},
    vault::Access,
};
pub use admit::{Incoming, IncomingName, Uses, admit};
use mdoc_pii::{
    Category,
    names::{Door, Giver, NameError, NameId, Numbers, apply},
};
pub use mdoc_pii::{
    local_names::LocalNames as MemoryNames,
    names::{Decision, Holds, Name, NamesTable, Standing, Wording},
};
pub use moving::{AskedName, Carried, Carry, Refused, asked, carry};
pub use replies::TableReplies;
use std::{
    collections::HashSet,
    fs::File,
    io,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

/// Whose table: a Project's, or an Unfiled Document's.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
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

/// A reload's error as its door says it: an owner gone or filed is
/// `Gone`.
fn reload_error(error: VaultError) -> NameError {
    match error {
        VaultError::NotFound { .. } => NameError::Gone,
        other => store_error(other),
    }
}

pub(crate) fn store_error(error: impl std::fmt::Display) -> NameError {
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
        self.act_for(None, &HashSet::new(), |table, _| {
            table.forget_seen(name, seen)
        })
        .map(drop)
    }

    /// One transaction for `document` (`None`: for no document).
    fn act_for<T>(
        &self,
        document: Option<&str>,
        avoid: &HashSet<String>,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let _lock = self.access.write_lock().map_err(door_error)?;
        check_owner(&self.access, &self.owner, document).map_err(door_error)?;
        let stored = read_table(&self.access, &self.owner).map_err(store_error)?;
        let mut new_id = || crate::new_id().map_err(store_error);
        let mut given: Option<Device> = None;
        let mut give = |category, taken: &dyn Fn(&str) -> bool| {
            let device = match &mut given {
                Some(device) => device,
                None => given.insert(self.access.device().map_err(store_error)?),
            };
            device.numbers.give(category, taken)
        };
        let mut giver = Giver {
            new_id: &mut new_id,
            give: &mut give,
            avoid,
        };
        let (answer, changed) = match apply(&stored, &mut giver, rule) {
            Ok(applied) => applied,
            Err(error) => {
                *self.memory() = Arc::new(stored);
                return Err(error);
            }
        };
        if let Some(device) = &given {
            self.access.keep_device(device).map_err(store_error)?;
        }
        let table = match changed {
            Some(mut table) => {
                if let Err(error) = write_table(&self.access, &self.owner, &stored, &mut table) {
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
    fn expect_names(&self, names: &[(Category, u64)]) {
        self.access.expect_names(names);
    }
    fn reload_stored(&self) -> Result<bool, NameError> {
        self.reload().map_err(reload_error)
    }
    fn current(&self) -> Arc<NamesTable> {
        self.table()
    }
    fn numbers(&self) -> Numbers {
        self.access.numbers()
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        self.act_for(None, &HashSet::new(), rule)
    }
    fn note_used(&self, names: &[&str]) {
        self.access.note_used(None, names);
    }
    fn act_using<T>(
        &self,
        rule: impl FnOnce(
            &mut NamesTable,
            &mut Giver<'_>,
            &dyn Fn(&str) -> bool,
        ) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        self.acting_using(None, &HashSet::new(), rule)
    }
}

impl VaultNames {
    /// [`Door::act_using`] for `document` (`None`: not saved yet).
    fn acting_using<T>(
        &self,
        document: Option<&str>,
        avoid: &HashSet<String>,
        rule: impl FnOnce(
            &mut NamesTable,
            &mut Giver<'_>,
            &dyn Fn(&str) -> bool,
        ) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        let (access, owner) = (&self.access, &self.owner);
        self.act_for(document, avoid, |table, giver| {
            // Under the transaction's lock; unread counts as used, and an
            // Undo then hands nothing back.
            let used = access.names_used_besides(owner, document).ok();
            rule(table, giver, &|name| {
                used.as_ref().is_none_or(|used| used.contains(name))
            })
        })
    }
}

/// The door a review acts through ([`crate::Vault::names_of`]): each
/// action also checks that its document is still the owner's.
pub(crate) struct DocumentNames {
    pub(crate) names: Arc<VaultNames>,
    pub(crate) document: String,
    /// The aliases its text holds, given to no name.
    pub(crate) avoided: Mutex<Arc<HashSet<String>>>,
}

impl Door for DocumentNames {
    fn expect_names(&self, names: &[(Category, u64)]) {
        self.names.access.expect_names(names);
    }
    fn current(&self) -> Arc<NamesTable> {
        self.names.table()
    }
    fn numbers(&self) -> Numbers {
        self.names.access.numbers()
    }
    fn set_avoided(&self, aliases: HashSet<String>) {
        *self.avoided.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(aliases);
    }
    fn avoided(&self) -> Arc<HashSet<String>> {
        Arc::clone(&self.avoided.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn reload_stored(&self) -> Result<bool, NameError> {
        self.names.reload().map_err(reload_error)
    }
    fn act<T>(
        &self,
        rule: impl FnOnce(&mut NamesTable, &mut Giver<'_>) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        (self.names).act_for(Some(&self.document), &self.avoided(), rule)
    }
    fn note_used(&self, names: &[&str]) {
        self.names.access.note_used(Some(&self.document), names);
    }
    fn act_using<T>(
        &self,
        rule: impl FnOnce(
            &mut NamesTable,
            &mut Giver<'_>,
            &dyn Fn(&str) -> bool,
        ) -> Result<T, NameError>,
    ) -> Result<(T, u64), NameError> {
        (self.names).acting_using(Some(&self.document), &self.avoided(), rule)
    }
}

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

pub(crate) fn stored_table(access: &Access, id: &str) -> Result<NamesTable, VaultError> {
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

/// `table` as it is written over `stored`, the version of each name that
/// differs raised.
pub(crate) fn table_over(
    access: &Access,
    stored: &NamesTable,
    table: &mut NamesTable,
) -> Result<Vec<u8>, VaultError> {
    table.raise_versions(stored, &access.device_id()?);
    Ok(serde_json::to_vec(table).map_err(io::Error::other)?)
}

/// Writes `owner`'s table over `stored`; `.lock` is held.
pub(crate) fn write_table(
    access: &Access,
    owner: &Owner,
    stored: &NamesTable,
    table: &mut NamesTable,
) -> Result<(), VaultError> {
    let id = owner.id();
    let path = names_path(&access.root, id);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let plain = table_over(access, stored, table)?;
    access.write_object(ObjectKind::Names, id, &path, &plain)?;
    Ok(())
}
