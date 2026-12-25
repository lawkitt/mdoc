//! What the user does with names, over the stored records: each action
//! reads under `.lock`, applies one rule of [`mdoc_pii::rules`] and writes
//! the documents, names, replies and copies it changed as one commit. What a
//! rule refuses writes nothing.
use super::{Vault, WriteLock, commit::Entry};
use crate::{
    ObjectKind, VaultError,
    clock::now,
    is_id,
    manifest::{Record, names_path, project_records_path, records_path},
    names::Owner,
    records::{Document, Project, Reply},
    seal::{Unseal, read_limited},
    vault::Access,
};
use mdoc_pii::{
    names::Version,
    rules::{self, Copy, Names, Number, Numbers, Refused, Summary, Way},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fs::File, io, ops::Range};

mod answers;
mod filing;

pub use filing::Filed;

/// `names/<owner id>.enc`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NamesFile {
    pub(crate) names: Names,
    /// Raised by each write.
    revision: u64,
    #[serde(default, skip_serializing_if = "Version::is_empty")]
    version: Version,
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
}

impl Known {
    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    pub fn names(&self) -> &Names {
        &self.file.names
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
            documents: &self.documents,
            copies: &self.copies,
        }
    }

    /// `summary` in place of the one its Document had.
    fn learn(&mut self, summary: Summary) {
        (self.documents).retain(|other| other.document != summary.document);
        self.documents.push(summary);
    }
}

/// A Document as its writer has it, not all of it saved.
#[derive(Clone, Copy, Debug)]
pub struct Unsaved<'a> {
    /// The Project and the revision that the writer read it at.
    pub project: Option<&'a str>,
    pub revision: u64,
    pub document: &'a rules::Document,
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

fn owner_of(document: &Document) -> Owner {
    match &document.project {
        Some(project) => Owner::Project(project.clone()),
        None => Owner::Document(document.id.clone()),
    }
}

/// The file with every copy of `owner`: a Project's has those of its
/// Documents too.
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

impl Access {
    /// The `T` of `kind` and `id` at `path`; none where there is no file.
    fn sealed<T: DeserializeOwned>(
        &self,
        kind: ObjectKind,
        id: &str,
        path: &std::path::Path,
    ) -> Result<Option<T>, VaultError> {
        let damaged = || VaultError::Damaged {
            kind,
            id: id.to_owned(),
        };
        let mut file = match File::open(path) {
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

    pub(crate) fn names_file(&self, owner: &str) -> Result<NamesFile, VaultError> {
        let path = names_path(&self.root, owner);
        Ok((self.sealed(ObjectKind::Names, owner, &path)?).unwrap_or_default())
    }

    /// The copies in a Document's or a Project's file. A damaged file has
    /// none: what was sent can't be worked out again, and the Project goes
    /// on without it.
    pub(crate) fn copies_file(&self, kind: ObjectKind, id: &str) -> Result<Vec<Copy>, VaultError> {
        let path = match kind {
            ObjectKind::ProjectRecords => project_records_path(&self.root, id),
            _ => records_path(&self.root, id),
        };
        match self.sealed::<CopiesFile>(kind, id, &path) {
            Err(VaultError::Damaged { .. }) => Ok(Vec::new()),
            file => Ok(file?.unwrap_or_default().copies),
        }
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
        // One that can't be read for now may be this Project's.
        self.retry_unopened::<Document>()?;
        let project = match owner {
            Owner::Project(id) => {
                self.load_record::<Project>(id)?;
                Some(id.as_str())
            }
            Owner::Document(_) => None,
        };
        let state = self.state();
        let documents: Vec<Summary> = (state.manifest.documents.ok.values())
            .map(|entry| &entry.summary)
            .filter(|summary| match owner {
                Owner::Project(_) => summary.project.as_deref() == project,
                Owner::Document(id) => summary.id == *id && summary.project.is_none(),
            })
            .map(|summary| Summary {
                document: summary.id.clone(),
                ..summary.known.clone()
            })
            .collect();
        drop(state);
        if let (Owner::Document(id), true) = (owner, documents.is_empty()) {
            return Err(super::not_found::<Document>(id));
        }
        let (kind, id) = copies_of(owner);
        let copies = self.access.copies_file(kind, id)?;
        Ok(Known {
            owner: owner.clone(),
            file: self.access.names_file(owner.id())?,
            numbers: self.access.device()?.given,
            documents,
            copies,
        })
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
        let document = unsaved.document;
        let known = |number: Number| names.get(number).is_some();
        let state = &document.state;
        let gone = (state.places.iter().filter(|place| place.words.is_some()))
            .map(|place| place.number)
            .chain(state.once.iter().map(|once| once.number))
            .any(|number| !known(number));
        if stored.content_revision > unsaved.revision || gone {
            return Err(VaultError::Changed);
        }
        Ok(rules::Document {
            id: stored.id.clone(),
            state: state.clone(),
            given: document.given.max(stored.open().given),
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
        let mut document = self.current(&stored, unsaved, known.names())?;
        let before = known.file.clone();
        let mut project = known.project();
        if unsaved.is_some() {
            project.saved(&stored.open(), &document);
        }
        let answer = action(&mut project, &mut document).map_err(refused)?;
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
    /// category, Add name, Combine and Separate.
    pub fn act_on_names<T>(
        &self,
        owner: &Owner,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
    ) -> Result<(T, Known), VaultError> {
        let lock = self.write_lock()?;
        let mut known = self.known_locked(owner)?;
        let before = known.file.clone();
        let answer = action(&mut known.project()).map_err(refused)?;
        self.access.keep_given(known.numbers)?;
        let entries = self.names_entry(&mut known, &before)?;
        self.commit_some(&lock, entries)?;
        Ok((answer, known))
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

    /// The write of the names, where they changed from `before`.
    fn names_entry(&self, known: &mut Known, before: &NamesFile) -> Result<Vec<Entry>, VaultError> {
        if known.file.names == before.names {
            return Ok(Vec::new());
        }
        known.file.revision = before.revision + 1;
        (known.file.version).raise(&self.access.device_id()?);
        Ok(vec![put(ObjectKind::Names, known.owner.id(), &known.file)?])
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
        let (text, entries) = self.letting_out(&stored, way, part)?;
        self.commit_some(&lock, entries)?;
        Ok(text)
    }

    fn letting_out(
        &self,
        stored: &Document,
        way: Way,
        part: impl FnOnce(&str) -> Option<Range<usize>>,
    ) -> Result<(String, Vec<Entry>), VaultError> {
        if way != Way::ByHand && stored.exclude_from_ai {
            return Err(VaultError::ExcludedFromAi);
        }
        let owner = owner_of(stored);
        let mut known = self.known_locked(&owner)?;
        let project = known.project();
        let mut document = stored.open();
        project.refresh(&mut document);
        let part = part(&document.state.text);
        let (text, copy) = (project.let_out(&mut document, way, part)).map_err(refused)?;
        Ok((text, self.copy_entries(&owner, copy)?))
    }

    /// Replace Known Names in Clipboard: `text` as it leaves, with what
    /// `project` knows replaced.
    pub fn let_out_clipboard(&self, project: &str, text: &str) -> Result<String, VaultError> {
        let lock = self.write_lock()?;
        let owner = Owner::Project(project.to_owned());
        let mut known = self.known_locked(&owner)?;
        let before = known.file.clone();
        let (text, copy) = known.project().clipboard(text).map_err(refused)?;
        self.access.keep_given(known.numbers)?;
        let mut entries = self.names_entry(&mut known, &before)?;
        entries.extend(self.copy_entries(&owner, copy)?);
        self.commit_some(&lock, entries)?;
        Ok(text)
    }

    /// The writes of `copy`, with its Document and with its Project: an
    /// answer finds it when the one is moved away, or the other is gone.
    /// None where it is there already.
    fn copy_entries(&self, owner: &Owner, copy: Copy) -> Result<Vec<Entry>, VaultError> {
        let document = (copy.document.clone()).map(Owner::Document);
        let mut entries = Vec::new();
        for owner in document.iter().chain(
            [owner]
                .into_iter()
                .filter(|o| document.as_ref() != Some(*o)),
        ) {
            entries.extend(self.with_copies(owner, vec![copy.clone()])?);
        }
        Ok(entries)
    }

    /// The write that adds those of `new` that `owner` lacks.
    fn with_copies(&self, owner: &Owner, new: Vec<Copy>) -> Result<Option<Entry>, VaultError> {
        let (kind, id) = copies_of(owner);
        let mut copies = self.access.copies_file(kind, id)?;
        let before = copies.len();
        for copy in new {
            if !copies.contains(&copy) {
                copies.push(copy);
            }
        }
        match copies.len() == before {
            true => Ok(None),
            false => put(kind, id, &CopiesFile { copies }).map(Some),
        }
    }

    /// The Documents of `project` that may not leave now, by their ids, and
    /// why.
    pub fn undecided_documents(&self, project: &str) -> Result<Vec<(String, Refused)>, VaultError> {
        let _lock = self.held_lock()?;
        let mut known = self.known_locked(&Owner::Project(project.to_owned()))?;
        let mut undecided = Vec::new();
        for document in self.members(&known.owner)? {
            if let Err(why) = known.project().ready(&document.open()) {
                undecided.push((document.id, why));
            }
        }
        Ok(undecided)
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
