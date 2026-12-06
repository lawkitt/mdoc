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
        Entry as Summarized, Record, document_path, load, names_path, project_path, reply_path,
    },
    names::read_table,
    records::{Document, Project, Reply},
    seal::read_limited,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// `commit.enc`'s id in its authenticated data.
const COMMIT_ID: &str = "commit";
/// The folder a commit stages its records in; no scan lists it.
const STAGED: &str = "commit";

/// One record a commit writes or removes.
#[cfg_attr(not(test), expect(dead_code, reason = "the move commits (#1595 c)"))]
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
    /// limits a commit. Each object once; a Project, Document, Reply or
    /// table of names.
    #[cfg_attr(not(test), expect(dead_code, reason = "the move commits (#1595 c)"))]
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
        sweep_unlisted(&self.root);
        for (kind, id, bytes) in &staged {
            self.check_alive()?;
            write_synced(&staged_path(&self.root, *kind, id), bytes)?;
            if self.access.fault(*kind, id, Stage::Staged) {
                return Err(VaultError::Crashed);
            }
        }
        // Each step's renames are durable before the next begins.
        sync_dir(&self.root.join(STAGED))?;
        let path = commit_path(&self.root);
        (self.access).write_sealed(ObjectKind::Commit, COMMIT_ID, &path, &list)?;
        sync_dir(&self.root)?;
        finish(&self.access, lock, &listed, false)?;
        self.write_manifest_debounced(&mut self.state())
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
    finish(access, lock, &listed, true)?;
    access.state().finished = true;
    Ok(())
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
/// `commit.enc`; `found`: a commit another handle left. A staged file
/// already gone was published, so finishing twice gives the same files.
fn finish(
    access: &Access,
    _lock: &WriteLock<'_>,
    listed: &[Listed],
    found: bool,
) -> Result<(), VaultError> {
    let mut dirs = HashSet::from([access.root.join(STAGED)]);
    for item in listed {
        access.check_alive()?;
        let to = destination(&access.root, item.kind, &item.id).ok_or_else(damaged)?;
        let stage = if item.put {
            let from = staged_path(&access.root, item.kind, &item.id);
            if !from.try_exists()? {
                continue;
            }
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::rename(&from, &to)?;
            dirs.extend(to.parent().map(Path::to_path_buf));
            Stage::AfterRename
        } else {
            dirs.extend(to.parent().map(Path::to_path_buf));
            remove_sealed(&to)?;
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
    // Noted before `commit.enc` goes: a failed removal finishes it again.
    note(access, listed, found);
    remove_sealed(&commit_path(&access.root))?;
    if access.fault(ObjectKind::Commit, COMMIT_ID, Stage::Removed) {
        return Err(VaultError::Crashed);
    }
    Ok(())
}

/// Note each entry in the handle's summaries, written revisions and tables
/// of names, as an ordinary write and removal do. A record that does not
/// read back now is left to the next check.
fn note(access: &Access, listed: &[Listed], found: bool) {
    let mut state = access.state();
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
                if !put {
                    doors.remove(&owner);
                } else if let (Some(door), Ok(table)) =
                    (doors.get(&owner), read_table(access, &owner))
                {
                    door.took(table, found);
                }
            }
            _ => {}
        }
    }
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
    file.sync_all()
}

/// Make the renames and removals in `dir` durable. Windows offers no
/// sync of a folder: NTFS journals them.
fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    match File::open(dir) {
        Ok(dir) => dir.sync_all()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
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
            _ => None,
        }
    }

    pub(super) fn serialize<S: Serializer>(kind: &ObjectKind, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(slug(*kind).ok_or_else(|| serde::ser::Error::custom("not listed"))?)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<ObjectKind, D::Error> {
        let name = String::deserialize(from)?;
        [
            ObjectKind::Project,
            ObjectKind::Document,
            ObjectKind::Reply,
            ObjectKind::Names,
        ]
        .into_iter()
        .find(|kind| slug(*kind) == Some(name.as_str()))
        .ok_or_else(|| D::Error::custom("not a listed kind"))
    }
}

#[cfg(test)]
mod tests;
