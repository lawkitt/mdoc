//! What the user does with names, over the stored records: each action
//! reads under `.lock`, applies one rule of [`mdoc_pii::rules`] and writes
//! the documents, names, replies and copies it changed as one commit. What a
//! rule refuses writes nothing.
use super::{Vault, WriteLock, commit::Entry};
use crate::{
    ObjectKind, VaultError,
    clock::now,
    is_id,
    manifest::{Record, Stamp, names_path, project_records_path, records_path},
    records::{Document, DocumentSummary, Owner, Project, Reply, ReviewCounts, numbers_in},
    seal::{Unseal, read_limited},
    vault::{Access, Lost, State},
    version::Version,
};
use mdoc_pii::rules::{self, Copy, Names, Number, Numbers, Refused, Summary, Way};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeSet,
    io,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

mod answers;
mod filing;

pub use answers::{Delivered, Handed, NewDelivery, Offered};
pub use filing::{Filed, ProjectDocuments};

/// `names/<owner id>.enc`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NamesFile {
    pub(crate) names: Names,
    /// A copy left: without the file of copies, that is lost.
    #[serde(default)]
    pub(super) copied: bool,
    /// Raised by each write.
    pub(super) revision: u64,
    #[serde(default, skip_serializing_if = "Version::is_empty")]
    pub(super) version: Version,
}

/// The copies that a Project or a Document keeps.
#[derive(Default, Serialize, Deserialize)]
struct CopiesFile {
    copies: Vec<Copy>,
}

/// All that a Project, or an Unfiled Document, knows of its names, as it was
/// read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    owner: Owner,
    file: NamesFile,
    numbers: Numbers,
    documents: Vec<Summary>,
    copies: Vec<Copy>,
    /// Pairs of names that the user said are two.
    apart: Vec<(rules::Number, rules::Number)>,
    /// A Document that doesn't open and may be of this Project, with names
    /// that nobody can say.
    unread: Option<String>,
    /// The names are not in the file as they are here: it is lost, or a
    /// Document brought some back.
    unstored: bool,
    /// The same of its copies.
    copies_unstored: bool,
    read: Read,
}

/// When it was read, under `.lock`; no part of what is known.
#[derive(Clone, Copy, Debug, Eq)]
struct Read(u64);

impl Read {
    fn now() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl PartialEq for Read {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Known {
    /// Whether it says what `other` said, or later.
    pub fn follows(&self, other: &Known) -> bool {
        self.owner == other.owner && self.read.0 >= other.read.0
    }

    /// Those of Document `id`.
    fn copies_of(&self, id: &str) -> Vec<Copy> {
        let own = |copy: &&Copy| copy.document.as_deref() == Some(id);
        self.copies.iter().filter(own).cloned().collect()
    }

    /// The Document that keeps every text of its Project here: it doesn't open,
    /// so nobody can say its names.
    pub fn unread(&self) -> Option<&str> {
        self.unread.as_deref()
    }

    /// Before a text leaves by any way but the user's own copy.
    fn has_names(&self) -> Result<(), VaultError> {
        match &self.unread {
            Some(id) => Err(damaged(ObjectKind::Document, id)),
            None => Ok(()),
        }
    }

    /// Nothing: what a document that the Vault doesn't have knows.
    pub fn nobody() -> Self {
        Self {
            owner: Owner::Document(String::new()),
            file: NamesFile::default(),
            numbers: Numbers::default(),
            documents: Vec::new(),
            copies: Vec::new(),
            apart: Vec::new(),
            unread: None,
            unstored: false,
            copies_unstored: false,
            read: Read(0),
        }
    }

    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// Whether a text with an alias ever left here, also where the record of
    /// it is lost.
    pub fn any_copied(&self) -> bool {
        self.file.copied || !self.copies.is_empty()
    }

    pub fn names(&self) -> &Names {
        &self.file.names
    }

    /// The documents that have a place of `number`, or of one it is one with,
    /// as they were last saved.
    pub fn standing(&self, number: Number) -> impl Iterator<Item = &str> {
        let group = self.names().group(number);
        let stands = move |used: &rules::Used| !used.ids.is_empty() && group.contains(&used.number);
        (self.documents.iter())
            .filter(move |one| one.places.iter().any(&stands))
            .map(|one| one.document.as_str())
    }

    /// Without what Document `id` said when it was last saved: where it is
    /// open, it says for itself what stands in it.
    pub fn without(mut self, id: &str) -> Self {
        self.documents.retain(|one| one.document != id);
        self
    }

    /// For what a rule only reads. What it changes in the names is stored by
    /// the Vault's own actions only.
    pub fn project(&mut self) -> rules::Project<'_> {
        rules::Project {
            names: &mut self.file.names,
            numbers: &mut self.numbers,
            id: match &self.owner {
                Owner::Project(id) => Some(id),
                Owner::Document(_) => None,
            },
            documents: rules::Documents::of(&self.documents),
            copies: &self.copies,
            apart: &self.apart,
        }
    }

    /// `summary` in place of the one its Document had.
    fn learn(&mut self, summary: Summary) {
        let mut others = self.documents.iter_mut();
        match others.find(|other| other.document == summary.document) {
            Some(other) => *other = summary,
            None => self.documents.push(summary),
        }
    }
}

/// A Document as its writer has it, not all of it saved.
#[derive(Clone, Copy, Debug)]
pub struct Unsaved<'a> {
    /// The Project and the revision that the writer read it at.
    pub project: Option<&'a str>,
    pub revision: u64,
    pub document: &'a rules::Document,
    /// What the writer knows of the names, where the action is made for them:
    /// it is refused as [`VaultError::Changed`] once they are others.
    pub known: Option<&'a Known>,
}

/// What an action in a Document did.
#[derive(Clone, Debug)]
pub struct Acted<T> {
    pub answer: T,
    /// As stored now.
    pub record: Document,
    pub known: Known,
}

pub(super) fn refused(refused: Refused) -> VaultError {
    VaultError::Refused(refused)
}

fn is_damaged<T>(read: &Result<T, VaultError>) -> bool {
    matches!(read, Err(VaultError::Damaged { .. }))
}

fn damaged(kind: ObjectKind, id: &str) -> VaultError {
    VaultError::Damaged {
        kind,
        id: id.to_owned(),
    }
}

/// The numbers in `document` that no name of `names` has. A file that was
/// damaged and is back may have some.
fn lost<'a>(states: impl IntoIterator<Item = &'a rules::State>, names: &Names) -> BTreeSet<Number> {
    (states.into_iter())
        .flat_map(numbers_in)
        .filter(|number| names.get(*number).is_none())
        .collect()
}

/// A Document and its text for an export; none where it is elsewhere by now.
type ToExport = Result<Option<(Document, String)>, VaultError>;

/// The parts of a Document that leave and what they carried, or why not.
type Left = Result<(Vec<String>, Copy), Refused>;

/// `stored` as `project` reads it now, and the parts of it that `pick` picks,
/// as they leave.
fn leaving<E: From<VaultError>>(
    project: &rules::Project<'_>,
    stored: &Document,
    way: Way,
    pick: impl FnOnce(&str) -> Result<Vec<Range<usize>>, E>,
) -> Result<(rules::Document, Left), E> {
    let mut document = stored.open();
    project.refresh(&mut document);
    let parts = pick(&document.state.text)?;
    let left = project.let_out_parts(&mut document, checked(way), &parts);
    Ok((document, left))
}

fn owner_of(document: &Document) -> Owner {
    match &document.project {
        Some(project) => Owner::Project(project.clone()),
        None => Owner::Document(document.id.clone()),
    }
}

/// As `way`, or, where a test took the check out, as the user's own copy,
/// which is never refused.
fn checked(way: Way) -> Way {
    #[cfg(feature = "test-support")]
    if crate::test_support::check_is_out() {
        return Way::ByHand;
    }
    way
}

/// Those of `new` that `copies` lacks come to it: whether any did.
fn join(copies: &mut Vec<Copy>, new: Vec<Copy>) -> bool {
    let before = copies.len();
    for copy in new {
        if !copies.contains(&copy) {
            copies.push(copy);
        }
    }
    copies.len() > before
}

fn copies_path(root: &Path, kind: ObjectKind, id: &str) -> PathBuf {
    match kind {
        ObjectKind::ProjectRecords => project_records_path(root, id),
        _ => records_path(root, id),
    }
}

fn copies_of(owner: &Owner) -> (ObjectKind, &str) {
    match owner {
        Owner::Project(id) => (ObjectKind::ProjectRecords, id),
        Owner::Document(id) => (ObjectKind::Records, id),
    }
}

fn put<T: Serialize>(kind: ObjectKind, id: &str, record: &T) -> Result<Entry, VaultError> {
    Ok(Entry::Put {
        kind,
        id: id.to_owned(),
        plain: serde_json::to_vec(record).map_err(io::Error::from)?,
    })
}

/// The names of a new Project.
pub(super) fn no_names(project: &str) -> Result<Entry, VaultError> {
    put(ObjectKind::Names, project, &NamesFile::default())
}

impl Access {
    /// The `T` of `kind` and `id` at `path`; none where there is no file.
    pub(super) fn sealed<T: DeserializeOwned>(
        &self,
        kind: ObjectKind,
        id: &str,
        path: &std::path::Path,
    ) -> Result<Option<T>, VaultError> {
        let damaged = || damaged(kind, id);
        let mut file = match crate::disk::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let bytes = match read_limited(&mut file) {
            Ok(bytes) => bytes,
            Err(Unseal::Io(e)) => return Err(e.into()),
            Err(_) => return Err(damaged()),
        };
        let plain = (self.sealer.open(kind, id, &bytes)).map_err(|_| damaged())?;
        serde_json::from_slice(&plain)
            .map(Some)
            .map_err(|_| damaged())
    }

    /// The names in the file of `owner`; none where there is no file.
    pub(crate) fn names_file(&self, owner: &str) -> Result<Option<NamesFile>, VaultError> {
        let path = names_path(&self.root, owner);
        self.sealed(ObjectKind::Names, owner, &path)
    }

    /// [`Self::names_file`]; none for a damaged one too.
    fn names_there(&self, owner: &str) -> Result<Option<NamesFile>, VaultError> {
        match self.names_file(owner) {
            Err(VaultError::Damaged { .. }) => Ok(None),
            file => file,
        }
    }

    /// The copies in a Document's or a Project's file; none where there is no
    /// file.
    pub(crate) fn copies_file(
        &self,
        kind: ObjectKind,
        id: &str,
    ) -> Result<Option<Vec<Copy>>, VaultError> {
        let path = copies_path(&self.root, kind, id);
        let file = self.sealed::<CopiesFile>(kind, id, &path)?;
        Ok(file.map(|file| file.copies))
    }
}

impl Vault {
    /// What `owner` knows of its names now.
    pub fn known(&self, owner: &Owner) -> Result<Known, VaultError> {
        let _lock = self.held_lock()?;
        self.known_locked(owner)
    }

    /// Document `id` and all that its Project knows, as of one moment.
    pub fn open_document(&self, id: &str) -> Result<(Document, Known), VaultError> {
        let _lock = self.held_lock()?;
        let document: Document = self.load_record(id)?;
        let known = self.known_locked(&owner_of(&document))?;
        Ok((document, known))
    }

    fn known_locked(&self, owner: &Owner) -> Result<Known, VaultError> {
        if !is_id(owner.id()) {
            return Err(VaultError::InvalidId);
        }
        self.rescan()?;
        let (opened, unopened) = self.summaries(owner);
        match owner {
            Owner::Project(id) => {
                let projects = &self.state().manifest.projects;
                if !projects.ok.contains_key(id) && !projects.damaged.contains_key(id) {
                    return Err(super::not_found::<Project>(id));
                }
            }
            Owner::Document(id) if opened.is_empty() && unopened.is_empty() => {
                return Err(super::not_found::<Document>(id));
            }
            Owner::Document(_) => {}
        }
        let read = self.access.names_file(owner.id());
        let spoiled = is_damaged(&read);
        let stored = if spoiled { None } else { read? };
        // A Project has a file from its start, an Unfiled Document with its
        // first name.
        let lost = stored.is_none()
            && (spoiled
                || matches!(owner, Owner::Project(_))
                || (opened.iter().chain(&unopened)).any(|one| !one.names.is_empty()));
        self.note_lost(owner, lost, |state| &mut state.lost_names);
        let mut file = stored.unwrap_or_default();
        let before = file.names.clone();
        // One that opens may have missed a Forget: the words are there, so the
        // name is. One that doesn't is asked only where nobody else can say.
        let noting = opened.iter().chain(unopened.iter().filter(|_| lost));
        for (number, (label, category)) in noting.flat_map(|one| &one.names) {
            (file.names).bring_back(*number, label, *category);
        }
        let unstored = lost || file.names != before;
        let mut documents: Vec<Summary> = opened.iter().map(DocumentSummary::known).collect();
        documents.extend(unopened.iter().map(|one| {
            let mut summary = one.known();
            // Forgotten since it last opened.
            (summary.places).retain(|used| file.names.get(used.number).is_some());
            summary
        }));
        let (copies, copies_unstored) = self.copies(owner, &file, lost)?;
        let apart = match owner {
            // One that doesn't open says nothing: mdoc only asks once more.
            Owner::Project(id) => match self.load_record::<Project>(id) {
                Err(VaultError::Damaged { .. }) => Vec::new(),
                read => read?.dismissed,
            },
            Owner::Document(_) => Vec::new(),
        };
        Ok(Known {
            owner: owner.clone(),
            file,
            numbers: self.access.device()?.given,
            documents,
            copies,
            apart,
            unread: match owner {
                Owner::Project(_) => self.state().manifest.documents.unread(),
                Owner::Document(_) => None,
            },
            unstored,
            copies_unstored,
            read: Read::now(),
        })
    }

    /// What the Documents of `owner` say, and what those that don't open now
    /// said when they last did.
    fn summaries(&self, owner: &Owner) -> (Vec<DocumentSummary>, Vec<DocumentSummary>) {
        let of = |summary: &&DocumentSummary| summary.is_of(owner);
        let table = &self.state().manifest.documents;
        let opened = table.ok.values().map(|entry| &entry.summary);
        let unopened = (table.damaged.values()).filter_map(|unopened| unopened.last.as_ref());
        (
            opened.filter(of).cloned().collect(),
            unopened.filter(of).cloned().collect(),
        )
    }

    /// Every copy of `owner`, whose names are in `file`, and whether some are
    /// not in its own file. Where this is lost, they are in the Documents too;
    /// an answer to one that is in none reads nobody until the user says who is
    /// meant. `names_lost`: nobody can say whether there were any.
    fn copies(
        &self,
        owner: &Owner,
        file: &NamesFile,
        names_lost: bool,
    ) -> Result<(Vec<Copy>, bool), VaultError> {
        let stored = self.copies_there(owner)?;
        let missing = stored.is_none();
        let mut copies = stored.unwrap_or_default();
        if missing && (file.copied || names_lost) {
            self.join_documents(owner, &mut copies)?;
        }
        let lost = missing && (file.copied || !copies.is_empty());
        self.note_lost(owner, lost, |state| &mut state.lost_copies);
        let unstored = missing && !copies.is_empty();
        Ok((copies, unstored))
    }

    /// To the `copies` of a Project come those that its Documents keep and it
    /// lacks: whether any did.
    fn join_documents(&self, owner: &Owner, copies: &mut Vec<Copy>) -> Result<bool, VaultError> {
        let Owner::Project(id) = owner else {
            return Ok(false);
        };
        let mut new = false;
        let unopened = self.unopened_in(Some(id)).into_iter();
        for one in self.documents_in(Some(id)).into_iter().chain(unopened) {
            let own = self.copies_there(&Owner::Document(one.id))?;
            new |= join(copies, own.unwrap_or_default());
        }
        Ok(new)
    }

    /// What `owner` knows, for an answer, or before a Document leaves it: also
    /// the copies that its file lacks though it opens, as one put back from a
    /// backup does.
    fn known_with_all_copies(&self, owner: &Owner) -> Result<Known, VaultError> {
        let mut known = self.known_locked(owner)?;
        let file = crate::disk::open(&project_records_path(&self.root, owner.id()));
        let stamp = file.and_then(|file| Stamp::read(&file)).ok().flatten();
        let state = self.state();
        if stamp.is_some() && state.joined.get(owner.id()) == stamp.as_ref() {
            return Ok(known);
        }
        drop(state);
        let new = self.join_documents(owner, &mut known.copies)?;
        known.copies_unstored |= new;
        if let (false, Some(stamp)) = (new, stamp) {
            (self.state().joined).insert(owner.id().to_owned(), stamp);
        }
        Ok(known)
    }

    /// Whether a file of `owner` is `lost`, for [`Self::lost_names`] and
    /// [`Self::lost_copies`].
    fn note_lost(&self, owner: &Owner, lost: bool, of: impl Fn(&mut State) -> &mut Lost) {
        if !lost {
            // Told of already; the next loss is news.
            of(&mut self.state()).retain(|id, title| id != owner.id() || title.is_some());
            return;
        }
        let title = match owner {
            Owner::Project(id) => self.project(id).map(|project| project.name),
            Owner::Document(id) => self.document(id).map(|document| document.title),
        };
        (of(&mut self.state()).entry(owner.id().to_owned())).or_insert(title.ok());
    }

    /// The copies in the file of `owner`; none where there is none, or a
    /// damaged one.
    fn copies_there(&self, owner: &Owner) -> Result<Option<Vec<Copy>>, VaultError> {
        let (kind, id) = copies_of(owner);
        match self.access.copies_file(kind, id) {
            Err(VaultError::Damaged { .. }) => Ok(None),
            copies => copies,
        }
    }

    /// The write of the `copies` of `owner`. A damaged file is kept under
    /// another name.
    fn copies_put(&self, owner: &Owner, copies: &[Copy]) -> Result<Entry, VaultError> {
        let (kind, id) = copies_of(owner);
        if is_damaged(&self.access.copies_file(kind, id)) {
            self.set_aside(&copies_path(&self.root, kind, id))?;
        }
        // The file as it was can be put back.
        self.state().joined.remove(id);
        let copies = copies.to_vec();
        put(kind, id, &CopiesFile { copies })
    }

    /// Keeps the damaged file at `path` under another name, before a new one is
    /// written. It goes when its owner is deleted.
    pub(super) fn set_aside(&self, path: &Path) -> Result<(), VaultError> {
        self.check_alive()?;
        super::commit::rename(path, &path.with_extension("damaged"))?;
        Ok(())
    }

    /// The titles of the Projects and Unfiled Documents whose names were lost
    /// and are built again, each once, for the user to be told.
    pub fn lost_names(&self) -> Vec<String> {
        let mut state = self.state();
        (state.lost_names.values_mut())
            .filter_map(Option::take)
            .collect()
    }

    /// The same of those whose copies are lost.
    pub fn lost_copies(&self) -> Vec<String> {
        let mut state = self.state();
        (state.lost_copies.values_mut())
            .filter_map(Option::take)
            .collect()
    }

    /// `stored`, or what its writer has of it: not one that somebody moved or
    /// changed since, or that has a person who was forgotten meanwhile.
    fn current(
        &self,
        stored: &Document,
        unsaved: Option<Unsaved<'_>>,
        names: &Names,
    ) -> Result<rules::Document, VaultError> {
        let Some(unsaved) = unsaved else {
            return Ok(stored.open());
        };
        if stored.project.as_deref() != unsaved.project {
            return Err(VaultError::Moved);
        }
        let (document, was) = (unsaved.document, stored.open());
        let gone = !lost([&document.state], names).is_subset(&lost([&was.state], names));
        if stored.content_revision > unsaved.revision || gone {
            return Err(VaultError::Changed);
        }
        Ok(rules::Document {
            id: stored.id.clone(),
            state: document.state.clone(),
            given: document.given.max(was.given),
            belongs: document.belongs.clone(),
            ..rules::Document::default()
        })
    }

    /// Applies `action` to Document `id`, or to what its writer has of it,
    /// and stores the Document with its names. With an `action` that does
    /// nothing it is a save.
    pub fn act<T>(
        &self,
        id: &str,
        unsaved: Option<Unsaved<'_>>,
        action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
    ) -> Result<Acted<T>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        let mut known = self.known_locked(&owner_of(&stored))?;
        let expected = unsaved.and_then(|unsaved| unsaved.known);
        if expected.is_some_and(|expected| expected.names() != known.names()) {
            return Err(VaultError::Changed);
        }
        let mut document = self.current(&stored, unsaved, known.names())?;
        known.project().keep_ids(&mut document);
        let before = known.file.clone();
        let was = stored.open();
        let lost_before = lost([&was.state], known.names());
        let mut project = known.project();
        if unsaved.is_some() {
            project.saved(&was, &document);
        }
        let answer = action(&mut project, &mut document).map_err(refused)?;
        if !lost([&document.state], known.names()).is_subset(&lost_before) {
            return Err(refused(Refused::NameLost));
        }
        self.access.keep_given(known.numbers)?;
        let mut entries = self.names_entry(&mut known, &before)?;
        let mut record = self.closed(&stored, &document, &mut known)?;
        if record.content_revision == stored.content_revision && record.counts == stored.counts {
            record = stored;
        } else if entries.is_empty() {
            self.write_record(&lock, &mut record)?;
        } else {
            entries.push(self.document_entry(&mut record)?);
        }
        self.commit_some(&lock, entries)?;
        Ok(Acted {
            answer,
            record,
            known,
        })
    }

    /// Applies `action` to the names of `owner` alone: a new label, a
    /// category, Add name, Combine and Separate. `seen`: what the user saw;
    /// refused as [`VaultError::Changed`] once the names are others.
    pub fn act_on_names<T>(
        &self,
        owner: &Owner,
        seen: Option<&Known>,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
    ) -> Result<(T, Known), VaultError> {
        let lock = self.write_lock()?;
        let mut known = self.known_as_seen(owner, seen)?;
        let before = known.file.clone();
        let answer = action(&mut known.project()).map_err(refused)?;
        self.access.keep_given(known.numbers)?;
        let entries = self.names_entry(&mut known, &before)?;
        self.commit_some(&lock, entries)?;
        Ok((answer, known))
    }

    fn known_as_seen(&self, owner: &Owner, seen: Option<&Known>) -> Result<Known, VaultError> {
        let known = self.known_locked(owner)?;
        match seen.is_some_and(|seen| seen.names() != known.names()) {
            true => Err(VaultError::Changed),
            false => Ok(known),
        }
    }

    /// `stored` with the text and places of `document`, as its next
    /// revision.
    fn closed(
        &self,
        stored: &Document,
        document: &rules::Document,
        known: &mut Known,
    ) -> Result<Document, VaultError> {
        let mut record = stored.clone();
        record.close(document, &known.project());
        let project = record.project.clone();
        record.settle(stored, self.next_revision(stored)?, now());
        record.project = project;
        known.learn(Summary::clone(record.known()));
        Ok(record)
    }

    fn document_entry(&self, record: &mut Document) -> Result<Entry, VaultError> {
        Ok(Entry::Put {
            kind: ObjectKind::Document,
            id: record.id.clone(),
            plain: self.record_plain(record)?,
        })
    }

    fn reply_entry(&self, reply: &mut Reply) -> Result<Entry, VaultError> {
        Ok(Entry::Put {
            kind: ObjectKind::Reply,
            id: reply.id.clone(),
            plain: self.record_plain(reply)?,
        })
    }

    /// The writes of the names, where they changed from `before`, and of the
    /// copies.
    fn names_entry(&self, known: &mut Known, before: &NamesFile) -> Result<Vec<Entry>, VaultError> {
        let mut entries = Vec::new();
        known.file.copied |= !known.copies.is_empty();
        if std::mem::take(&mut known.copies_unstored) {
            entries.push(self.copies_put(&known.owner, &known.copies)?);
        }
        let same = known.file.names == before.names && known.file.copied == before.copied;
        if !same || known.unstored {
            entries.push(self.names_put(known, before)?);
        }
        Ok(entries)
    }

    fn names_put(&self, known: &mut Known, before: &NamesFile) -> Result<Entry, VaultError> {
        let id = known.owner.id();
        if known.unstored && is_damaged(&self.access.names_file(id)) {
            self.set_aside(&names_path(&self.root, id))?;
        }
        known.unstored = false;
        known.file.revision = before.revision + 1;
        (known.file.version).raise(&self.access.device_id()?);
        put(ObjectKind::Names, id, &known.file)
    }

    fn commit_some(&self, lock: &WriteLock<'_>, entries: Vec<Entry>) -> Result<(), VaultError> {
        match entries.is_empty() {
            true => Ok(()),
            false => self.commit(lock, entries),
        }
    }

    /// The text of Document `id` that leaves by `way`, whole or the part that
    /// `part` picks of it. What it carried is stored before this answers.
    pub fn let_out(
        &self,
        id: &str,
        way: Way,
        part: impl FnOnce(&str) -> Option<Range<usize>>,
    ) -> Result<String, VaultError> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        let part = |text: &str| Ok::<_, VaultError>(vec![part(text).unwrap_or(0..text.len())]);
        let (texts, _, entries) = self.letting_out(&lock, &stored, way, part)?;
        self.commit_some(&lock, entries)?;
        Ok(texts.concat())
    }

    /// Each Document of `ids` and its text for an export of Project `project`,
    /// let out as a copy made by hand. The user's own copy is never refused:
    /// where it can't be brought up to date, it is as it was stored.
    pub(super) fn to_export(
        &self,
        ids: &[&str],
        project: &str,
    ) -> Result<Vec<ToExport>, VaultError> {
        let lock = self.held_lock()?;
        let load = |id: &&str| match self.load_record::<Document>(id) {
            Ok(one) if one.project.as_deref() == Some(project) => {
                let text = one.markdown.clone();
                Ok(Some((one, text)))
            }
            one => one.map(|_| None),
        };
        let mut documents: Vec<_> = ids.iter().map(load).collect();
        let mut there: Vec<_> = documents.iter_mut().flatten().flatten().collect();
        let Some((first, _)) = there.first() else {
            return Ok(documents);
        };
        let whole = |text: &str| {
            let all = 0..text.len();
            Ok::<_, VaultError>(vec![all])
        };
        let left = self.known_locked(&owner_of(first)).and_then(|mut known| {
            let rules = known.project();
            let left = there.iter().map(|(stored, _)| {
                let (_, left) = leaving(&rules, stored, Way::ByHand, whole).ok()?;
                let (texts, copy) = left.ok()?;
                Some((texts.concat(), copy))
            });
            let (texts, copies): (Vec<_>, Vec<_>) = left.map(Option::unzip).unzip();
            let copies = copies.into_iter().flatten().collect();
            let entries = self.copying(known, copies)?;
            self.commit_some(&lock, entries)?;
            Ok(texts)
        });
        for ((_, text), left) in there.iter_mut().zip(left.unwrap_or_default()) {
            if let Some(left) = left {
                *text = left;
            }
        }
        Ok(documents)
    }

    /// The parts of `stored` that `pick` picks, as they leave, what they
    /// carry, and the writes that note it.
    fn letting_out<E: From<VaultError>>(
        &self,
        lock: &WriteLock<'_>,
        stored: &Document,
        way: Way,
        pick: impl FnOnce(&str) -> Result<Vec<Range<usize>>, E>,
    ) -> Result<(Vec<String>, Copy, Vec<Entry>), E> {
        if way != Way::ByHand && stored.exclude_from_ai {
            return Err(VaultError::ExcludedFromAi.into());
        }
        let mut known = self.known_locked(&owner_of(stored))?;
        if way != Way::ByHand {
            known.has_names()?;
        }
        let project = known.project();
        let connected = matches!(way, Way::Connector(_));
        let (document, left) = leaving(&project, stored, way, pick)?;
        let counted = match connected {
            true => self.recount(stored, &project, &document, left.as_ref().err())?,
            false => None,
        };
        match left {
            Ok((texts, copy)) => {
                let mut entries = self.copying(known, vec![copy.clone()])?;
                entries.extend(counted);
                Ok((texts, copy, entries))
            }
            Err(why) => {
                // Refused is the answer, also where the counts can't be stored.
                let _ = self.commit_some(lock, counted.into_iter().collect());
                Err(refused(why).into())
            }
        }
    }

    /// `document` is `stored` as `project` reads it now, `refused` to a
    /// connected app or not. Where its last save counted otherwise whether it
    /// asks something, the write of what it counts now: a name learned
    /// elsewhere since may stand in it (#2267). The time of its last change
    /// stays, and a window that has it open saves over it as before.
    fn recount(
        &self,
        stored: &Document,
        project: &rules::Project<'_>,
        document: &rules::Document,
        refused: Option<&Refused>,
    ) -> Result<Option<Entry>, VaultError> {
        let asks = match refused {
            None => false,
            Some(Refused::Undecided) => true,
            Some(_) => return Ok(None),
        };
        if asks == stored.counts.is_some_and(|counts| counts.proposed > 0) {
            return Ok(None);
        }
        let mut record = stored.clone();
        record.counts = Some(ReviewCounts::of(document, project));
        record.settle(stored, self.next_revision(stored)?, stored.updated);
        self.document_entry(&mut record).map(Some)
    }

    /// The writes of `copies`.
    fn copying(&self, mut known: Known, copies: Vec<Copy>) -> Result<Vec<Entry>, VaultError> {
        let before = known.file.clone();
        let mut entries = self.copy_entries(&mut known, copies)?;
        entries.extend(self.names_entry(&mut known, &before)?);
        Ok(entries)
    }

    /// Stores a `copy` that the user made by hand of Document `id` as a window
    /// shows it, saved or not.
    pub fn copied_by_hand(&self, id: &str, mut copy: Copy) -> Result<(), VaultError> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        // Another window may give the id of a place that is not stored to
        // somebody else.
        let places = stored.open().state.places;
        for (number, id) in copy.aliases.iter_mut().flat_map(|sent| &mut sent.stood) {
            if !(places.iter()).any(|place| (place.id, place.number) == (*id, *number)) {
                *id = 0;
            }
        }
        let known = self.known_locked(&owner_of(&stored))?;
        let entries = self.copying(known, vec![copy])?;
        self.commit_some(&lock, entries)
    }

    /// Replace Known Names in Clipboard: `text` as it leaves, with what `owner`
    /// knows replaced, and how many names were.
    /// `roles`: the role words that detection sees in it.
    pub fn let_out_clipboard(
        &self,
        owner: &Owner,
        text: &str,
        roles: Vec<String>,
    ) -> Result<(String, usize), VaultError> {
        let lock = self.write_lock()?;
        let mut known = self.known_locked(owner)?;
        known.has_names()?;
        let before = known.file.clone();
        let (text, mut copy) = known.project().clipboard(text, roles).map_err(refused)?;
        if let Owner::Document(id) = owner {
            copy.document = Some(id.clone());
        }
        let stood = copy.aliases.iter().filter(|sent| !sent.stood.is_empty());
        let count = stood.count();
        self.access.keep_given(known.numbers)?;
        let mut entries = self.copy_entries(&mut known, vec![copy])?;
        entries.extend(self.names_entry(&mut known, &before)?);
        self.commit_some(&lock, entries)?;
        Ok((text, count))
    }

    /// The writes of `copies`, one at most of each Document, with it and with
    /// its Project: an answer finds one when the Document is moved away, or
    /// the other is gone. None where it is there already, or has no alias: no
    /// answer can be read by it.
    fn copy_entries(
        &self,
        known: &mut Known,
        mut copies: Vec<Copy>,
    ) -> Result<Vec<Entry>, VaultError> {
        copies.retain(|copy| !copy.aliases.is_empty());
        if copies.is_empty() {
            return Ok(Vec::new());
        }
        known.copies_unstored |= join(&mut known.copies, copies.clone());
        let mut entries = Vec::new();
        for copy in copies {
            let (Owner::Project(_), Some(id)) = (&known.owner, &copy.document) else {
                continue;
            };
            let own = Owner::Document(id.clone());
            let (mut stored, new) = match self.copies_there(&own)? {
                None => (Vec::new(), known.copies_of(id)),
                Some(stored) => (stored, vec![copy.clone()]),
            };
            if join(&mut stored, new) {
                entries.push(self.copies_put(&own, &stored)?);
            }
        }
        Ok(entries)
    }

    /// The Documents of `owner`, but for those that never open.
    fn members(&self, owner: &Owner) -> Result<Vec<Document>, VaultError> {
        let ids: Vec<String> = match owner {
            Owner::Project(id) => {
                let documents = self.documents_in(Some(id)).into_iter();
                documents.map(|summary| summary.id).collect()
            }
            Owner::Document(id) => vec![id.clone()],
        };
        let mut members = Vec::new();
        for id in ids {
            match self.load_record::<Document>(&id) {
                Err(VaultError::Damaged { .. }) => {}
                document => members.push(document?),
            }
        }
        Ok(members)
    }
}
