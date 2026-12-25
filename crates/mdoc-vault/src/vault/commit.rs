//! A commit of several records, all or nothing (docs/specs/names-commit.md,
//! #1527 Decision 38). The Vault replaces one sealed file at a time, so the
//! records are staged in `commit/`, then published by `commit.enc`, one
//! small record whose rename is the commit point. Whoever takes `.lock`
//! next finishes a commit a crash left; without `commit.enc`, what
//! `commit/` holds never happened and is swept.
use super::{Access, Last, Stage, State, Vault, WriteLock, remove_sealed};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::{
        Entry as Summarized, Record, activity_path, document_dir, document_path, load, names_path,
        original_path, project_path, project_records_path, records_path, reply_path,
    },
    names::{Owner, read_table},
    records::{Document, Project, Reply},
    seal::{Unseal, read_limited, temp_beside},
};
pub(super) use durable::{rename, sync_dir};
use durable::{retire, retire_unless};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// `commit.enc`'s id in its authenticated data.
const COMMIT_ID: &str = "commit";
/// The folder a commit stages its records in; no scan lists it.
const STAGED: &str = "commit";

/// One record a commit writes or removes.
pub(crate) enum Entry {
    Put {
        kind: ObjectKind,
        id: String,
        plain: Vec<u8>,
    },
    Remove {
        kind: ObjectKind,
        id: String,
    },
}

/// `commit.enc`: what the commit publishes, and no record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Listed {
    #[serde(with = "kind")]
    kind: ObjectKind,
    id: String,
    put: bool,
}

impl Vault {
    /// Write `entries` all or nothing: each `Put` sealed and staged, then
    /// `commit.enc`, then each published. A record over the file limit is
    /// [`VaultError::TooLarge`] for it, and nothing is written; no total
    /// limits the records' bytes. The listing is one sealed record, so
    /// past about a million entries it is `TooLarge` for `commit.enc`
    /// (#1527 Decision 103). Each object once; a Project, Document, Reply
    /// or table of names.
    pub(crate) fn commit(
        &self,
        lock: &WriteLock<'_>,
        entries: Vec<Entry>,
    ) -> Result<(), VaultError> {
        self.check_alive()?;
        let mut seen = HashSet::new();
        let (mut listed, mut staged) = (Vec::new(), Vec::new());
        for entry in entries {
            let (kind, id, put) = match &entry {
                Entry::Put { kind, id, .. } => (*kind, id, true),
                Entry::Remove { kind, id } => (*kind, id, false),
            };
            if !is_id(id) {
                return Err(VaultError::InvalidId);
            }
            if destination(&self.root, kind, id).is_none() {
                return Err(io::Error::other(format!("A commit can't hold a {kind}")).into());
            }
            if !seen.insert((kind, id.clone())) {
                return Err(io::Error::other("A commit names one record twice").into());
            }
            if let Entry::Put { plain, .. } = &entry {
                staged.push((kind, id.clone(), self.access.seal_within(kind, id, plain)?));
            }
            listed.push(Listed {
                kind,
                id: id.clone(),
                put,
            });
        }
        let list = serde_json::to_vec(&listed).map_err(io::Error::from)?;
        let list = (self.access).seal_within(ObjectKind::Commit, COMMIT_ID, &list)?;
        // One a failed commit left under this same lock is finished first,
        // so `commit/` then holds nothing that will be published.
        finish_found(&self.access, lock)?;
        // The last commit's `commit.enc` may be gone from view before its
        // removal is on the disk, as when its handle crashed between the
        // two: durable before `commit/` holds anything a lost removal
        // would publish.
        sync_dir(&self.root)?;
        sweep_unlisted(&self.root);
        // A folder an entry cannot be published into refuses the commit
        // before its point, so an error leaves every record as it was
        // (housekeeping's partial Project delete on #1691).
        for item in &listed {
            let to = destination(&self.root, item.kind, &item.id).ok_or_else(damaged)?;
            writable_beside(&to, item.put)?;
        }
        for (kind, id, bytes) in &staged {
            self.check_alive()?;
            write_synced(&staged_path(&self.root, *kind, id), bytes)?;
            if self.access.fault(*kind, id, Stage::Staged) {
                return Err(VaultError::Crashed);
            }
        }
        // Each step is durable before the next begins: on Windows the
        // staged files' `sync_all` is `FlushFileBuffers`.
        sync_dir(&self.root.join(STAGED))?;
        self.check_alive()?;
        let path = commit_path(&self.root);
        let temp = temp_beside(&path, &list)?.into_temp_path();
        if self
            .access
            .fault(ObjectKind::Commit, COMMIT_ID, Stage::BeforeRename)
        {
            let _ = temp.keep();
            return Err(VaultError::Crashed);
        }
        durable::rename(&temp, &path)?;
        let _ = temp.keep();
        if self
            .access
            .fault(ObjectKind::Commit, COMMIT_ID, Stage::AfterRename)
        {
            return Err(VaultError::Crashed);
        }
        match finish(&self.access, lock, &listed, false) {
            // It has happened: whoever takes `.lock` next publishes the rest,
            // before anything is read.
            Err(error) if !matches!(error, VaultError::Crashed) => Ok(()),
            done => done.and_then(|()| self.write_manifest_debounced(&mut self.state())),
        }
    }
}

/// `commit.enc` is there.
pub(super) fn pending(root: &Path) -> io::Result<bool> {
    commit_path(root).try_exists()
}

/// Under `.lock`: finish the commit `commit.enc` lists, if there is one.
/// [`damaged`] when it does not open with this handle's key: it is never
/// finished, removed or passed over.
pub(super) fn finish_found(access: &Access, lock: &WriteLock<'_>) -> Result<(), VaultError> {
    let mut file = match File::open(commit_path(&access.root)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let bytes = read_limited(&mut file).map_err(|_| damaged())?;
    let plain = (access.sealer)
        .open(ObjectKind::Commit, COMMIT_ID, &bytes)
        .map_err(|_| damaged())?;
    let listed: Vec<Listed> = serde_json::from_slice(&plain).map_err(|_| damaged())?;
    if (listed.iter())
        .any(|item| !is_id(&item.id) || destination(&access.root, item.kind, &item.id).is_none())
    {
        return Err(damaged());
    }
    finish(access, lock, &listed, true)
}

/// `commit.enc` that does not open: what every read and write answers
/// while it lies there.
pub(super) fn damaged() -> VaultError {
    VaultError::Damaged {
        kind: ObjectKind::Commit,
        id: COMMIT_ID.into(),
    }
}

/// Publish each listed entry, note them in the handle, and remove
/// `commit.enc`; `found`: a commit another handle left. The writer and a
/// recovery take this one path. A staged file already gone was published,
/// so finishing twice gives the same files; every folder an entry's file
/// lies in, from the root down, is synced whether this call renamed it or
/// an earlier one did, so no rename is left undurable when `commit.enc`
/// goes.
fn finish(
    access: &Access,
    _lock: &WriteLock<'_>,
    listed: &[Listed],
    found: bool,
) -> Result<(), VaultError> {
    // `commit.enc`'s rename is durable before any record is replaced.
    sync_dir(&access.root)?;
    let mut dirs = BTreeSet::from([access.root.join(STAGED)]);
    for item in listed {
        access.check_alive()?;
        let to = destination(&access.root, item.kind, &item.id).ok_or_else(damaged)?;
        dirs.extend(folders(&access.root, &to));
        let stage = if item.put {
            let from = staged_path(&access.root, item.kind, &item.id);
            if !from.try_exists()? {
                continue;
            }
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            durable::rename(&from, &to)?;
            Stage::AfterRename
        } else {
            retire(&to)?;
            Stage::Removed
        };
        if access.fault(item.kind, &item.id, stage) {
            return Err(VaultError::Crashed);
        }
    }
    access.check_alive()?;
    for dir in &dirs {
        sync_dir(dir)?;
    }
    // What a removed Document's folder still holds belongs to no record.
    for item in listed {
        if !item.put && item.kind == ObjectKind::Document {
            let _ = std::fs::remove_dir_all(document_dir(&access.root, &item.id));
        }
    }
    // Noted before `commit.enc` goes: a failed removal finishes it again.
    note(access, listed, found);
    // Durable before `commit/` is used again.
    let unsynced = || access.fault(ObjectKind::Commit, COMMIT_ID, Stage::Unsynced);
    if retire_unless(&commit_path(&access.root), unsynced)?
        || access.fault(ObjectKind::Commit, COMMIT_ID, Stage::Removed)
    {
        return Err(VaultError::Crashed);
    }
    Ok(())
}

/// A file can be made in the folder `file` lies in: the rename that
/// publishes it there, or the removal of it, would be refused otherwise.
/// `put`: the folder is made if missing; a removal from one missing has
/// nothing to remove.
fn writable_beside(file: &Path, put: bool) -> io::Result<()> {
    let dir = (file.parent()).ok_or_else(|| io::Error::other("A Vault file has no folder"))?;
    if put {
        std::fs::create_dir_all(dir)?;
    } else if !dir.try_exists()? {
        return Ok(());
    }
    if file.is_dir() {
        return Err(io::Error::other("A folder lies where a Vault file goes"));
    }
    tempfile::Builder::new()
        .prefix(crate::seal::TEMP_PREFIX)
        .tempfile_in(dir)
        .map(drop)
}

/// Each folder from `root` down to the one `file` lies in.
fn folders(root: &Path, file: &Path) -> Vec<PathBuf> {
    (file.ancestors().skip(1))
        .take_while(|dir| dir.starts_with(root))
        .map(Path::to_path_buf)
        .collect()
}

/// Read-only, for the key check at open when `commit.enc` does not open:
/// how many of `commit.enc` and the files staged beside it open with this
/// key, and how many are sealed but rejected. So a Vault whose only
/// records are still staged tells another key from damage.
pub(super) fn probe(access: &Access) -> (usize, usize) {
    let mut files = vec![(
        ObjectKind::Commit,
        COMMIT_ID.to_string(),
        commit_path(&access.root),
    )];
    if let Ok(entries) = std::fs::read_dir(access.root.join(STAGED)) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let staged = (name.to_str())
                .and_then(|name| name.strip_suffix(".enc"))
                .and_then(|name| name.split_once('-'))
                .and_then(|(slug, id)| Some((kind::of_slug(slug)?, id.to_string())));
            if let Some((kind, id)) = staged.filter(|(_, id)| is_id(id)) {
                files.push((kind, id, entry.path()));
            }
        }
    }
    let (mut opened, mut rejected) = (0, 0);
    for (kind, id, path) in files {
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        let Ok(bytes) = read_limited(&mut file) else {
            continue;
        };
        match access.sealer.open(kind, &id, &bytes) {
            Ok(_) => opened += 1,
            Err(Unseal::Rejected) => rejected += 1,
            Err(_) => {}
        }
    }
    (opened, rejected)
}

/// Note each entry in the handle's summaries, written revisions and tables
/// of names, as an ordinary write and removal do. A record that does not
/// read back now is left to the next check.
fn note(access: &Access, listed: &[Listed], found: bool) {
    let mut state = access.state();
    // Taken by `refresh` only once its scan has succeeded.
    state.finished |= found;
    for item in listed {
        let id = item.id.as_str();
        match (item.kind, item.put) {
            (ObjectKind::Project, true) => note_put::<Project>(access, &mut state, id, true),
            (ObjectKind::Document, true) => note_put::<Document>(access, &mut state, id, true),
            // As a reply's own write: no rewrite of the manifest for it.
            (ObjectKind::Reply, true) => note_put::<Reply>(access, &mut state, id, false),
            (ObjectKind::Project, false) => note_removed::<Project>(&mut state, id),
            (ObjectKind::Document, false) => note_removed::<Document>(&mut state, id),
            (ObjectKind::Reply, false) => note_removed::<Reply>(&mut state, id),
            (ObjectKind::Names, put) => {
                let mut doors = access.name_doors();
                let Some(owner) = doors.keys().find(|owner| owner.id() == id).cloned() else {
                    continue;
                };
                // A table removed with its owner goes with the door; one
                // removed while the owner stays reads as the empty table it
                // now is, in the door every open review holds.
                if !put && !owner_stays(&access.root, &owner) {
                    doors.remove(&owner);
                } else if let (Some(door), Ok(table)) =
                    (doors.get(&owner), read_table(access, &owner))
                {
                    door.took(table, found || !put);
                }
            }
            _ => {}
        }
    }
}

fn owner_stays(root: &Path, owner: &Owner) -> bool {
    let path = match owner {
        Owner::Project(id) => project_path(root, id),
        Owner::Document(id) => document_path(root, id),
    };
    path.try_exists().unwrap_or(true)
}

fn note_put<R: Record>(access: &Access, state: &mut State, id: &str, marks: bool) {
    let Ok((record, stamp)) = load::<R>(&access.sealer, &R::path(&access.root, id), id) else {
        return;
    };
    state
        .written
        .insert(id.into(), Last::Revision(record.revision()));
    let table = R::table(&mut state.manifest);
    table.damaged.remove(id);
    let summary = record.summary();
    let entry = Summarized {
        summary: summary.clone(),
        stamp: stamp.unwrap_or_default(),
    };
    let before = table.ok.insert(id.into(), entry);
    state.dirty |= marks && before.is_none_or(|entry| entry.summary != summary);
}

fn note_removed<R: Record>(state: &mut State, id: &str) {
    state.written.insert(id.into(), Last::Deleted);
    let table = R::table(&mut state.manifest);
    if table.ok.remove(id).is_some() | table.damaged.remove(id).is_some() {
        state.dirty = true;
    }
}

/// Remove what `commit/` holds: staged by a commit that never happened.
/// Only with no `commit.enc`, and under `.lock`.
pub(super) fn sweep_unlisted(root: &Path) {
    if !matches!(pending(root), Ok(false)) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root.join(STAGED)) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = remove_sealed(&entry.path());
    }
}

/// Write `bytes` to `path`, replacing it, and sync them.
fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    crate::disk::sync(&file)
}

fn commit_path(root: &Path) -> PathBuf {
    root.join("commit.enc")
}

fn staged_path(root: &Path, kind: ObjectKind, id: &str) -> PathBuf {
    let slug = kind::slug(kind).unwrap_or("other");
    root.join(STAGED).join(format!("{slug}-{id}.enc"))
}

/// Where a record of `kind` and `id` is published; `None` for a kind a
/// commit does not hold.
fn destination(root: &Path, kind: ObjectKind, id: &str) -> Option<PathBuf> {
    match kind {
        ObjectKind::Project => Some(project_path(root, id)),
        ObjectKind::Document => Some(document_path(root, id)),
        ObjectKind::Reply => Some(reply_path(root, id)),
        ObjectKind::Names => Some(names_path(root, id)),
        ObjectKind::Records => Some(records_path(root, id)),
        ObjectKind::ProjectRecords => Some(project_records_path(root, id)),
        ObjectKind::Activity => Some(activity_path(root, id)),
        ObjectKind::Original => Some(original_path(root, id)),
        _ => None,
    }
}

/// A listed kind, by name.
mod kind {
    use crate::ObjectKind;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(super) fn slug(kind: ObjectKind) -> Option<&'static str> {
        match kind {
            ObjectKind::Project => Some("project"),
            ObjectKind::Document => Some("document"),
            ObjectKind::Reply => Some("reply"),
            ObjectKind::Names => Some("names"),
            ObjectKind::Records => Some("records"),
            ObjectKind::ProjectRecords => Some("project-records"),
            ObjectKind::Activity => Some("activity"),
            ObjectKind::Original => Some("original"),
            _ => None,
        }
    }

    pub(super) fn of_slug(name: &str) -> Option<ObjectKind> {
        [
            ObjectKind::Project,
            ObjectKind::Document,
            ObjectKind::Reply,
            ObjectKind::Names,
            ObjectKind::Records,
            ObjectKind::ProjectRecords,
            ObjectKind::Activity,
            ObjectKind::Original,
        ]
        .into_iter()
        .find(|kind| slug(*kind) == Some(name))
    }

    pub(super) fn serialize<S: Serializer>(kind: &ObjectKind, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(slug(*kind).ok_or_else(|| serde::ser::Error::custom("not listed"))?)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<ObjectKind, D::Error> {
        let name = String::deserialize(from)?;
        of_slug(&name).ok_or_else(|| D::Error::custom("not a listed kind"))
    }
}

mod durable;
#[cfg(test)]
mod tests;
