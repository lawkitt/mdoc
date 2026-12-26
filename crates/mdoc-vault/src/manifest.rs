//! The manifest: a cache of every object's summary and its file's stamp,
//! so lists and search open no record (#1091 Decision 15). Object files are
//! the only truth: [`Manifest::check`] compares the cache with the folder and
//! re-reads every file whose stamp differs, so a missing, stale or damaged
//! manifest costs one read of the files it got wrong.
use crate::original::IMPORT_PREFIX;
use crate::{
    ObjectKind,
    disk::entries,
    is_id,
    records::{Document, DocumentSummary, Project, ProjectSummary, Reply, ReplySummary},
    seal::{Sealer, Unseal, read_limited},
    version::Version,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// The manifest's format; another one is rebuilt. 2: Document summaries
/// carry the source hash. 3: Document and Reply summaries list the names
/// they refer to. 4: a Document's holds the words its Project knows by it. 6: neither
/// lists names.
const FORMAT: u32 = 6;

/// A sealed file's header (magic, kind, nonce) and tag: the nonce is new on
/// every write, so a stamp tells two writes apart even within one tick of
/// a coarse file clock (NTFS's 15.6 ms), and the tag changes with damage to
/// it.
const HEAD: usize = crate::seal::MAGIC.len() + 1 + 12;
const TAIL: usize = 16;

/// A file as it is: any write, replacement or copy over it changes this.
/// On Unix its inode and status-change time too, which copying tools
/// cannot set and an atomic save changes; everywhere, the sealed file's
/// nonce and tag.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    /// Its modification time: seconds and nanoseconds since the Unix epoch.
    modified: u64,
    nanos: u32,
    len: u64,
    inode: u64,
    /// Its status-change time, seconds and nanoseconds.
    changed: i64,
    changed_nanos: i64,
    /// The file's first [`HEAD`] and last [`TAIL`] bytes, in hex.
    ends: String,
}

impl Stamp {
    /// The stamp of a file with `metadata` holding `bytes`; `None` when the
    /// system gives no modification time: such a file is never taken as
    /// unchanged.
    pub fn of(metadata: &std::fs::Metadata, bytes: &[u8]) -> Option<Self> {
        let head = &bytes[..bytes.len().min(HEAD)];
        let tail = &bytes[bytes.len().saturating_sub(TAIL)..];
        Self::from_parts(metadata, head, tail)
    }

    /// The stamp of `file`, reading only its ends.
    pub fn read(mut file: &File) -> io::Result<Option<Self>> {
        let metadata = file.metadata()?;
        let mut head = Vec::with_capacity(HEAD);
        file.take(HEAD as u64).read_to_end(&mut head)?;
        let len = metadata.len();
        file.seek(SeekFrom::Start(len.saturating_sub(TAIL as u64)))?;
        let mut tail = Vec::with_capacity(TAIL);
        file.take(TAIL as u64).read_to_end(&mut tail)?;
        Ok(Self::from_parts(&metadata, &head, &tail))
    }

    fn from_parts(metadata: &std::fs::Metadata, head: &[u8], tail: &[u8]) -> Option<Self> {
        let since = metadata
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        #[cfg(unix)]
        let (inode, changed, changed_nanos) = {
            use std::os::unix::fs::MetadataExt;
            (metadata.ino(), metadata.ctime(), metadata.ctime_nsec())
        };
        #[cfg(not(unix))]
        let (inode, changed, changed_nanos) = (0, 0, 0);
        Some(Self {
            modified: since.as_secs(),
            nanos: since.subsec_nanos(),
            len: metadata.len(),
            inode,
            changed,
            changed_nanos,
            ends: head
                .iter()
                .chain(tail)
                .map(|b| format!("{b:02x}"))
                .collect(),
        })
    }
}

/// One object's summary and its file as it was when summarized.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry<T> {
    pub summary: T,
    pub stamp: Stamp,
}

/// The objects of one kind, by id: those that opened, and those that did
/// not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Table<T> {
    pub ok: BTreeMap<String, Entry<T>>,
    pub damaged: BTreeMap<String, Unopened<T>>,
}

/// A file that does not open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Unopened<T> {
    /// So that it is reported as changed only once it changes.
    stamp: Stamp,
    /// What it held when it last opened, where that is known.
    pub last: Option<T>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            ok: BTreeMap::new(),
            damaged: BTreeMap::new(),
        }
    }
}

/// What a check found.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// Anything differs from the cache, stamps included.
    pub changed: bool,
    /// Files the key opened in this check.
    pub opened: usize,
    /// Files whose authentication failed in this check.
    pub rejected: usize,
}

impl Checked {
    fn add(&mut self, other: Self) {
        self.changed |= other.changed;
        self.opened += other.opened;
        self.rejected += other.rejected;
    }
}

/// A record kind stored as its own sealed file and summarized in the
/// manifest.
pub(crate) trait Record: Clone + Serialize + DeserializeOwned {
    type Summary: Clone + PartialEq;
    const KIND: ObjectKind;
    fn id(&self) -> &str;
    fn revision(&self) -> u64;
    fn summary(&self) -> Self::Summary;
    fn path(root: &Path, id: &str) -> PathBuf;
    fn table(manifest: &mut Manifest) -> &mut Table<Self::Summary>;
    /// Before a write over `stored`: keep the fields only the Vault
    /// changes, and stamp `revision` and `now`.
    fn settle(&mut self, stored: &Self, revision: u64, now: u64);
    /// How often each device wrote it; `None` for one that keeps no count.
    fn version(&mut self) -> Option<&mut Version> {
        None
    }
    /// As read from its file, before anyone sees it: fill in what an older
    /// build left out.
    fn loaded(&mut self) {}
}

impl Record for Project {
    type Summary = ProjectSummary;
    const KIND: ObjectKind = ObjectKind::Project;
    fn id(&self) -> &str {
        &self.id
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn summary(&self) -> ProjectSummary {
        ProjectSummary::of(self)
    }
    fn path(root: &Path, id: &str) -> PathBuf {
        project_path(root, id)
    }
    fn table(manifest: &mut Manifest) -> &mut Table<ProjectSummary> {
        &mut manifest.projects
    }
    fn settle(&mut self, stored: &Self, revision: u64, now: u64) {
        self.id.clone_from(&stored.id);
        self.created = stored.created;
        self.revision = revision;
        self.updated = now;
    }
}

impl Record for Document {
    type Summary = DocumentSummary;
    const KIND: ObjectKind = ObjectKind::Document;
    fn id(&self) -> &str {
        &self.id
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn summary(&self) -> DocumentSummary {
        DocumentSummary::of(self)
    }
    fn path(root: &Path, id: &str) -> PathBuf {
        document_path(root, id)
    }
    fn table(manifest: &mut Manifest) -> &mut Table<DocumentSummary> {
        &mut manifest.documents
    }
    /// A Document's Project changes only by a move, so a stale copy saved
    /// after a move cannot undo it; in a Project it keeps no mapping of its
    /// own; its original's source (hash, length, file name) never changes,
    /// while a conversion may note its warning, what it left out and that
    /// it took a password; once converted it stays so.
    fn settle(&mut self, stored: &Self, revision: u64, now: u64) {
        self.id.clone_from(&stored.id);
        self.project.clone_from(&stored.project);
        let noted = self.original.take().map(|original| original.info);
        self.original.clone_from(&stored.original);
        if let (Some(original), Some(noted)) = (self.original.as_mut(), noted) {
            original.info.import_warning = noted.import_warning;
            original.info.left_out = noted.left_out;
            original.info.password_protected |= noted.password_protected;
        }
        self.from_reply.clone_from(&stored.from_reply);
        self.unconverted &= stored.pending_conversion() && self.markdown.is_empty();
        self.created = stored.created;
        self.revision = revision;
        let content = self.markdown != stored.markdown || self.places != stored.places;
        (self.content_revision, self.written_revision) = match content {
            true => (revision, revision),
            false => (stored.content_revision, stored.written_revision),
        };
        self.updated = now;
        self.version.clone_from(&stored.version);
    }
    fn version(&mut self) -> Option<&mut Version> {
        Some(&mut self.version)
    }
    fn loaded(&mut self) {
        self.unconverted = self.pending_conversion();
    }
}

impl Record for Reply {
    type Summary = ReplySummary;
    const KIND: ObjectKind = ObjectKind::Reply;
    fn id(&self) -> &str {
        &self.id
    }
    /// A reply keeps no revision: each write of one reads the stored
    /// reply under the write lock, so no stale copy is saved over it.
    fn revision(&self) -> u64 {
        1
    }
    fn summary(&self) -> ReplySummary {
        ReplySummary::of(self)
    }
    fn path(root: &Path, id: &str) -> PathBuf {
        reply_path(root, id)
    }
    fn table(manifest: &mut Manifest) -> &mut Table<ReplySummary> {
        &mut manifest.replies
    }
    fn settle(&mut self, stored: &Self, _revision: u64, _now: u64) {
        self.id.clone_from(&stored.id);
        self.created = stored.created;
        self.version.clone_from(&stored.version);
    }
    fn version(&mut self) -> Option<&mut Version> {
        Some(&mut self.version)
    }
}

/// Why a record did not load.
pub(crate) enum LoadError {
    Io(io::Error),
    /// Authentication failed: damaged, another key, or another id or kind.
    Rejected,
    /// Not sealed, or its JSON is not this record.
    Damaged,
}

/// Read, open and parse the `R` with `id` at `path`, with the stamp of the
/// file that was read.
pub(crate) fn load<R: Record>(
    sealer: &Sealer,
    path: &Path,
    id: &str,
) -> Result<(R, Option<Stamp>), LoadError> {
    load_from(sealer, crate::disk::open(path).map_err(LoadError::Io)?, id)
}

/// [`load`] of an open `file`.
fn load_from<R: Record>(
    sealer: &Sealer,
    mut file: File,
    id: &str,
) -> Result<(R, Option<Stamp>), LoadError> {
    #[cfg(test)]
    if let Some(paused) = crate::vault::AFTER_OPEN.take() {
        paused();
    }
    // Stamped from the handle that is read, so the stamp is of these bytes.
    let metadata = file.metadata().ok();
    let bytes = read_limited(&mut file).map_err(unseal_error)?;
    let stamp = metadata.and_then(|metadata| Stamp::of(&metadata, &bytes));
    let plain = sealer.open(R::KIND, id, &bytes).map_err(unseal_error)?;
    let mut record: R = serde_json::from_slice(&plain).map_err(|_| LoadError::Damaged)?;
    record.loaded();
    if record.id() != id {
        return Err(LoadError::Damaged);
    }
    Ok((record, stamp))
}

fn unseal_error(error: Unseal) -> LoadError {
    match error {
        Unseal::Io(e) => LoadError::Io(e),
        Unseal::NotSealed => LoadError::Damaged,
        Unseal::Rejected => LoadError::Rejected,
    }
}

impl<T: Clone + PartialEq> Table<T> {
    /// Bring the table in line with `found`, the files of its kind now in
    /// the folder: keep entries whose stamp matches, read the rest (damaged
    /// ones always), drop entries whose file is gone.
    fn check<R: Record<Summary = T>>(
        &mut self,
        sealer: &Sealer,
        found: Vec<(String, PathBuf)>,
    ) -> Checked {
        let mut checked = Checked::default();
        let present: std::collections::HashSet<&str> =
            found.iter().map(|(id, _)| id.as_str()).collect();
        let before = (self.ok.len(), self.damaged.len());
        self.ok.retain(|id, _| present.contains(id.as_str()));
        self.damaged.retain(|id, _| present.contains(id.as_str()));
        checked.changed |= before != (self.ok.len(), self.damaged.len());
        for (id, path) in &found {
            // One that nobody could open at the last check holds up no more.
            let before = self.damaged.get(id).map(|unopened| &unopened.stamp);
            let file = match before == Some(&Stamp::default()) {
                true => File::open(path),
                false => crate::disk::open(path),
            };
            let stamp = (file.as_ref().ok()).and_then(|file| Stamp::read(file).ok().flatten());
            if stamp.is_some() && self.ok.get(id).map(|e| &e.stamp) == stamp.as_ref() {
                continue;
            }
            let loaded = file.and_then(|mut file| file.rewind().map(|()| file));
            let loaded =
                (loaded.map_err(LoadError::Io)).and_then(|file| load_from::<R>(sealer, file, id));
            checked.changed |= !matches!(
                (&loaded, self.damaged.get(id).map(|unopened| &unopened.stamp)),
                (Err(_), Some(before)) if *before == stamp.clone().unwrap_or_default()
            );
            match loaded {
                Ok((record, stamp)) => {
                    checked.opened += 1;
                    self.opened(id, &record, stamp);
                }
                // A Document's file is missing from a folder that is there.
                Err(LoadError::Io(e))
                    if e.kind() == io::ErrorKind::NotFound && R::KIND != ObjectKind::Document =>
                {
                    self.ok.remove(id);
                    self.damaged.remove(id);
                }
                Err(error) => {
                    if matches!(error, LoadError::Rejected) {
                        checked.rejected += 1;
                    }
                    let last = match self.ok.remove(id) {
                        Some(entry) => Some(entry.summary),
                        None => self.damaged.remove(id).and_then(|unopened| unopened.last),
                    };
                    // An unreadable file gets the default stamp, which no
                    // file has, so it is tried again at the next check.
                    let stamp = match error {
                        LoadError::Io(_) => Stamp::default(),
                        _ => stamp.unwrap_or_default(),
                    };
                    self.damaged.insert(id.clone(), Unopened { stamp, last });
                }
            }
        }
        checked
    }

    fn opened<R: Record<Summary = T>>(&mut self, id: &str, record: &R, stamp: Option<Stamp>) {
        self.damaged.remove(id);
        let entry = Entry {
            summary: record.summary(),
            stamp: stamp.unwrap_or_default(),
        };
        self.ok.insert(id.to_string(), entry);
    }

    /// Read again each file that did not open, into the table when it does
    /// now: whether any did. An I/O error is passed on, as the file may
    /// open later; one that never opens stays `damaged`.
    pub fn retry<R: Record<Summary = T>>(
        &mut self,
        sealer: &Sealer,
        root: &Path,
    ) -> io::Result<bool> {
        let mut opened = false;
        for id in self.damaged.keys().cloned().collect::<Vec<_>>() {
            match load::<R>(sealer, &R::path(root, &id), &id) {
                Ok((record, stamp)) => {
                    self.opened(&id, &record, stamp);
                    opened = true;
                }
                Err(LoadError::Io(e)) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                Err(_) => {}
            }
        }
        Ok(opened)
    }
}

impl<T> Table<T> {
    /// Whether `id` is there, opened or not.
    pub fn knows(&self, id: &str) -> bool {
        self.ok.contains_key(id) || self.damaged.contains_key(id)
    }

    /// Of all that are there, opened or not.
    pub fn ids(&self) -> Vec<String> {
        self.ok.keys().chain(self.damaged.keys()).cloned().collect()
    }

    /// What object `id` held when it last opened.
    pub fn last(&self, id: &str) -> Option<&T> {
        let opened = self.ok.get(id).map(|entry| &entry.summary);
        opened.or_else(|| self.damaged.get(id)?.last.as_ref())
    }
}

impl Table<DocumentSummary> {
    /// One that doesn't open and never did as far as anybody knows: neither
    /// its Project nor its names can be said.
    pub fn unread(&self) -> Option<String> {
        let mut damaged = self.damaged.iter();
        damaged.find_map(|(id, one)| one.last.is_none().then(|| id.clone()))
    }
}

/// The cache, as sealed in `manifest.enc`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    format: u32,
    pub projects: Table<ProjectSummary>,
    pub documents: Table<DocumentSummary>,
    #[serde(default)]
    pub replies: Table<ReplySummary>,
    /// The last block of numbers that a device here took, for when its own
    /// record is lost.
    #[serde(default)]
    pub block: Option<u64>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            format: FORMAT,
            projects: Table::default(),
            documents: Table::default(),
            replies: Table::default(),
            block: None,
        }
    }
}

/// The manifest's id in its authenticated data.
pub(crate) const MANIFEST_ID: &str = "manifest";

impl Manifest {
    /// The manifest under `root`: `Ok(None)` when there is none, `Damaged`
    /// when it is, or is of another format, `Rejected` under another key.
    pub fn read(sealer: &Sealer, root: &Path) -> Result<Option<Self>, LoadError> {
        let mut file = match crate::disk::open(&manifest_path(root)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(LoadError::Io(e)),
        };
        let bytes = read_limited(&mut file).map_err(unseal_error)?;
        let plain =
            (sealer.open(ObjectKind::Manifest, MANIFEST_ID, &bytes)).map_err(unseal_error)?;
        let manifest: Self = serde_json::from_slice(&plain).map_err(|_| LoadError::Damaged)?;
        match manifest.format {
            FORMAT => Ok(Some(manifest)),
            _ => Err(LoadError::Damaged),
        }
    }

    pub fn to_json(&self) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    /// Bring the whole cache in line with the object files under `root`.
    /// A folder that can't be listed leaves the cache as it was. Of a Document
    /// that doesn't open, another handle may have written a later summary to
    /// the manifest: that is all there is to say its names, so where it can't
    /// be read now, this fails. The same goes for one whose file is gone, that
    /// only the other knew. `lost`: this is no cache that was stored, so it
    /// can't say which Documents there were.
    pub fn check(&mut self, sealer: &Sealer, root: &Path, lost: bool) -> io::Result<Checked> {
        let read = || match Self::read(sealer, root) {
            Err(LoadError::Io(error)) => Err(error),
            stored => Ok(stored.ok().flatten().unwrap_or_default()),
        };
        let mut stored = None;
        let known = |id: &str| {
            if self.documents.knows(id) {
                return Ok(true);
            }
            if stored.is_none() {
                stored = Some(read()?);
            }
            Ok((stored.as_ref()).is_some_and(|stored| stored.documents.knows(id)))
        };
        let (projects, documents) = (project_files(root)?, document_files(root, known, lost)?);
        let replies = reply_files(root)?;
        let mut checked = self.projects.check::<Project>(sealer, projects);
        checked.add(self.documents.check::<Document>(sealer, documents));
        checked.add(self.replies.check::<Reply>(sealer, replies));
        if !self.documents.damaged.is_empty() {
            let mut stored = stored.map_or_else(read, Ok)?;
            for (id, Unopened { last, .. }) in &mut self.documents.damaged {
                let stored = &mut stored.documents;
                let there = match stored.ok.remove(id) {
                    Some(entry) => Some(entry.summary),
                    None => stored.damaged.remove(id).and_then(|there| there.last),
                };
                // Of one revision, a Forget left fewer.
                let age = |one: &Option<DocumentSummary>| {
                    let one = one.as_ref()?;
                    Some((one.revision, Reverse(one.known.places.len())))
                };
                if age(&there) > age(last) {
                    *last = there;
                }
            }
        }
        Ok(checked)
    }
}

pub(crate) fn manifest_path(root: &Path) -> PathBuf {
    root.join("manifest.enc")
}

pub(crate) fn project_path(root: &Path, id: &str) -> PathBuf {
    root.join("projects").join(format!("{id}.enc"))
}

pub(crate) fn document_dir(root: &Path, id: &str) -> PathBuf {
    root.join("docs").join(id)
}

pub(crate) fn document_path(root: &Path, id: &str) -> PathBuf {
    document_dir(root, id).join("doc.enc")
}

pub(crate) fn original_path(root: &Path, id: &str) -> PathBuf {
    document_dir(root, id).join("original.enc")
}

/// A Document's exit records, in its folder, so they go with it.
pub(crate) fn records_path(root: &Path, id: &str) -> PathBuf {
    document_dir(root, id).join("records.enc")
}

/// The exit records made under a Project, kept apart from its record.
pub(crate) fn project_records_path(root: &Path, id: &str) -> PathBuf {
    root.join("records").join(format!("{id}.enc"))
}

pub(crate) fn reply_path(root: &Path, id: &str) -> PathBuf {
    root.join("replies").join(format!("{id}.enc"))
}

/// A Project's AI activity, by the Project's id.
pub(crate) fn activity_path(root: &Path, project: &str) -> PathBuf {
    root.join("activity").join(format!("{project}.enc"))
}

/// A file of names, by its owner's id: a Project's or an Unfiled
/// Document's.
pub(crate) fn names_path(root: &Path, owner: &str) -> PathBuf {
    root.join("names").join(format!("{owner}.enc"))
}

/// `projects/<id>.enc`, by id.
fn project_files(root: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    sealed_files(&root.join("projects"))
}

/// `replies/<id>.enc`, by id.
fn reply_files(root: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    sealed_files(&root.join("replies"))
}

/// `<dir>/<id>.enc`, by id.
fn sealed_files(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    Ok(entries(dir)?
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name();
            let id = name.to_str()?.strip_suffix(".enc")?;
            is_id(id).then(|| (id.to_string(), entry.path()))
        })
        .collect())
}

/// `docs/<id>/doc.enc`, by id, for every document folder holding one. A
/// folder that cannot be searched may hold one: its read fails and marks
/// it damaged, never missing (#1589 lane 1, finding 4). So is one without
/// that file, as a delete takes the folder: a `known` Document's, or, where
/// the manifest is `lost`, any but one with only the file that an import
/// writes. Else it is of an import, going on or dead.
fn document_files(
    root: &Path,
    mut known: impl FnMut(&str) -> io::Result<bool>,
    lost: bool,
) -> io::Result<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    for entry in entries(&root.join("docs"))? {
        let name = entry.file_name();
        let Some(id) = name.to_str().filter(|id| is_id(id)) else {
            continue;
        };
        let path = entry.path().join("doc.enc");
        let held = match std::fs::metadata(&path) {
            Ok(meta) => meta.is_file(),
            Err(error) => {
                error.kind() != io::ErrorKind::NotFound
                    || known(id)?
                    || lost && !is_import(&entry.path())
            }
        };
        if held {
            files.push((id.to_string(), path));
        }
    }
    Ok(files)
}

/// Whether `dir` holds only files that an import has not finished.
fn is_import(dir: &Path) -> bool {
    let unfinished = |entry: &std::fs::DirEntry| {
        (entry.file_name().to_str()).is_some_and(|name| name.starts_with(IMPORT_PREFIX))
    };
    entries(dir).is_ok_and(|files| !files.is_empty() && files.iter().all(unfinished))
}

/// Every folder a write may leave a temp file in.
pub(crate) fn write_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        root.to_path_buf(),
        root.join("projects"),
        root.join("replies"),
        root.join("activity"),
        root.join("names"),
        root.join("records"),
    ];
    if let Ok(entries) = std::fs::read_dir(root.join("docs")) {
        dirs.extend(
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|p| p.is_dir()),
        );
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::{File, Stamp};

    /// Where the file clock is coarse and there is no inode (Windows), two
    /// writes of one length in one tick still differ by their nonce and tag.
    #[test]
    fn equal_length_writes_in_one_tick_have_different_stamps() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.enc");
        std::fs::write(&file, [1u8; 64]).unwrap();
        let metadata = std::fs::metadata(&file).unwrap();
        let mut other = [1u8; 64];
        other[15] = 2;
        let (a, b) = (
            Stamp::of(&metadata, &[1u8; 64]),
            Stamp::of(&metadata, &other),
        );
        assert!(a.is_some() && a != b);
        let mut damaged_tag = [1u8; 64];
        damaged_tag[63] = 0;
        assert_ne!(a, Stamp::of(&metadata, &damaged_tag));
        assert_eq!(a, Stamp::read(&File::open(&file).unwrap()).unwrap());
    }
}
