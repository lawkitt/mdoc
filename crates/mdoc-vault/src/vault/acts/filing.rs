//! Forgetting a name, and Documents that move or go, with their names.
use super::{Known, NamesFile, owner_of};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::Record,
    names::Owner,
    records::{Document, NewProject, Project, Reply, ReplyOwner},
    vault::{ProjectDocuments, Vault, commit::Entry, document_removals, removal, reply_removals},
};
use mdoc_pii::rules::{self, Number};
use std::collections::{BTreeMap, BTreeSet};

/// A Document where a move put it.
#[derive(Clone, Debug)]
pub struct Filed {
    pub document: Document,
    /// The Project it is in now; none: Unfiled.
    pub project: Option<Project>,
    /// Where it was: a move back goes there.
    pub from: Option<String>,
    pub known: Known,
}

impl Vault {
    /// Forget: the words of `number`, and of all that are one with it, go
    /// from each Document of `owner`, its replies and its names, in one
    /// commit. An open Document's Undo is its app's to clear.
    pub fn forget(&self, owner: &Owner, number: Number) -> Result<Known, VaultError> {
        let lock = self.write_lock()?;
        let mut known = self.known_locked(owner)?;
        let before = known.file.clone();
        let stored = self.members(owner)?;
        let replies = self.replies_of(owner)?;
        let mut documents: Vec<rules::Document> = stored.iter().map(Document::open).collect();
        let mut answers: Vec<rules::Reply> = replies.iter().map(Reply::open).collect();
        (known.project()).forget(number, &mut documents, &mut answers);
        let mut entries = self.names_entry(&mut known, &before)?;
        for (stored, document) in stored.iter().zip(&documents) {
            if *document != stored.open() {
                let mut record = self.closed(stored, document, &mut known)?;
                entries.push(self.document_entry(&mut record)?);
            }
        }
        for (mut reply, answer) in replies.into_iter().zip(answers) {
            if answer != reply.open() {
                reply.close(answer);
                entries.push(self.reply_entry(&mut reply)?);
            }
        }
        self.commit_some(&lock, entries)?;
        Ok(known)
    }

    /// The replies that read the names of `owner`.
    fn replies_of(&self, owner: &Owner) -> Result<Vec<Reply>, VaultError> {
        self.current_replies()?;
        let summaries = match owner {
            Owner::Project(id) => self.project_replies(id),
            Owner::Document(id) => self.document_replies(id),
        };
        let mut replies = Vec::new();
        for summary in summaries {
            match self.load_record::<Reply>(&summary.id) {
                Err(VaultError::Damaged { .. }) => {}
                reply => replies.push(reply?),
            }
        }
        Ok(replies)
    }

    /// Moves Document `id` into Project `to`, or to Unfiled, with its names
    /// and the replies saved for it. A move back is one more move.
    pub fn file_document(&self, id: &str, to: Option<&str>) -> Result<Filed, VaultError> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        if stored.project.as_deref() == to {
            return Err(VaultError::AlreadyThere);
        }
        let (project, mut known) = match to {
            Some(id) => {
                let project = self.load_record::<Project>(id)?;
                (
                    Some(project),
                    self.known_locked(&Owner::Project(id.into()))?,
                )
            }
            None => (None, self.empty(Owner::Document(id.into()))?),
        };
        let mut from = self.known_locked(&owner_of(&stored))?;
        let was = from.file.clone();
        let (document, mut entries) = self.filing(&stored, &mut from, &mut known)?;
        if from.owner != Owner::Document(stored.id.clone()) {
            entries.extend(self.names_entry(&mut from, &was)?);
        }
        self.commit_some(&lock, entries)?;
        Ok(Filed {
            document,
            project,
            from: stored.project,
            known,
        })
    }

    /// [`Self::file_document`] into a new Project, set up by `setup`, in the
    /// one commit.
    pub fn file_in_new_project(
        &self,
        id: &str,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<Filed, VaultError> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        let mut project = Self::new_project(new, setup)?;
        let mut known = self.empty(Owner::Project(project.id.clone()))?;
        let mut from = self.known_locked(&owner_of(&stored))?;
        let was = from.file.clone();
        let (document, mut entries) = self.filing(&stored, &mut from, &mut known)?;
        if from.owner != Owner::Document(stored.id.clone()) {
            entries.extend(self.names_entry(&mut from, &was)?);
        }
        entries.push(Entry::Put {
            kind: ObjectKind::Project,
            id: project.id.clone(),
            plain: self.record_plain(&mut project)?,
        });
        self.commit(&lock, entries)?;
        Ok(Filed {
            document,
            project: Some(project),
            from: stored.project,
            known,
        })
    }

    /// Nothing known yet: a new Project's, or a Document's that is Unfiled
    /// from now on.
    pub(super) fn empty(&self, owner: Owner) -> Result<Known, VaultError> {
        Ok(Known {
            owner,
            file: NamesFile::default(),
            numbers: self.access.device()?.given,
            documents: Vec::new(),
            copies: Vec::new(),
        })
    }

    /// `stored` as it is once it went from `from` to `to`, and its writes,
    /// with the names of `to`. An Unfiled Document's own names go with it;
    /// those of a Project stay to be written.
    fn filing(
        &self,
        stored: &Document,
        from: &mut Known,
        to: &mut Known,
    ) -> Result<(Document, Vec<Entry>), VaultError> {
        let replies = self.replies_of(&Owner::Document(stored.id.clone()))?;
        let replies: Vec<rules::Reply> = replies.iter().map(Reply::open).collect();
        let was = to.file.clone();
        let mut document = stored.open();
        (from.project()).move_document(&mut to.project(), &mut document, &replies);
        (from.documents).retain(|other| other.document != stored.id);
        let mut entries = self.names_entry(to, &was)?;
        if let Owner::Project(_) = to.owner {
            let own = (self.access).copies_file(ObjectKind::Records, &stored.id)?;
            entries.extend(self.with_copies(&to.owner, own)?);
        }
        if stored.project.is_none() {
            entries.push(removal(ObjectKind::Names, &stored.id));
        }
        let mut moved = stored.clone();
        moved.project = match &to.owner {
            Owner::Project(id) => Some(id.clone()),
            Owner::Document(_) => None,
        };
        moved.close(&document, &to.project());
        let project = moved.project.clone();
        moved.settle(stored, self.next_revision(stored)?, crate::clock::now());
        moved.project = project;
        to.learn(moved.known().clone());
        entries.push(self.document_entry(&mut moved)?);
        Ok((moved, entries))
    }

    /// Deletes Documents `ids` with all that is in their folders and the
    /// replies saved for them, only while each that can be read is `still` as
    /// the user saw it. What a Project knew by one it goes on knowing. False
    /// when one is not, and nothing is deleted.
    pub fn discard_documents(
        &self,
        ids: &[&str],
        still: impl Fn(&Document) -> bool,
    ) -> Result<bool, VaultError> {
        if !ids.iter().all(|id| is_id(id)) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let (replies, _) = self.current_replies()?;
        let mut entries = Vec::new();
        let mut projects: BTreeMap<String, Vec<Document>> = BTreeMap::new();
        for id in ids.iter().collect::<BTreeSet<_>>() {
            match self.load_record::<Document>(id) {
                Ok(document) if !still(&document) => return Ok(false),
                Ok(document) => {
                    if let Some(project) = &document.project {
                        (projects.entry(project.clone()).or_default()).push(document);
                    }
                }
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                Err(_) => {}
            }
            entries.extend(document_removals(id, &replies));
        }
        for (project, documents) in projects {
            let mut known = match self.known_locked(&Owner::Project(project)) {
                Err(VaultError::NotFound { .. }) => continue,
                known => known?,
            };
            let before = known.file.clone();
            for document in &documents {
                known.project().remove(&document.open());
            }
            entries.extend(self.names_entry(&mut known, &before)?);
        }
        self.commit(&lock, entries)?;
        Ok(true)
    }

    /// Deletes Project `id` with its names, its own replies, its activity and
    /// its copies, and deletes its Documents or moves them to Unfiled, in one
    /// commit. `asked`: only while its Documents and its own replies are the
    /// ones the user was asked about; false when they differ.
    pub fn discard_project(
        &self,
        id: &str,
        documents: ProjectDocuments,
        asked: Option<(&[String], &[String])>,
    ) -> Result<bool, VaultError> {
        let lock = self.write_lock()?;
        let owner = Owner::Project(id.to_owned());
        let mut known = self.known_locked(&owner)?;
        let (replies, _) = self.current_replies()?;
        let members: Vec<String> = (self.documents_in(Some(id)).into_iter())
            .map(|summary| summary.id)
            .collect();
        if let Some((documents, own)) = asked {
            let set = |ids: &[String]| ids.iter().cloned().collect::<BTreeSet<_>>();
            if set(documents) != set(&members) || set(own) != set(&self.replies_of_project(id)) {
                return Ok(false);
            }
        }
        let mut entries = Vec::new();
        match documents {
            ProjectDocuments::Delete => {
                for member in &members {
                    entries.extend(document_removals(member, &replies));
                }
            }
            ProjectDocuments::MoveToUnfiled => {
                for stored in self.members(&owner)? {
                    let mut to = self.empty(Owner::Document(stored.id.clone()))?;
                    entries.extend(self.filing(&stored, &mut known, &mut to)?.1);
                }
            }
        }
        entries.extend(reply_removals(
            &ReplyOwner::Project(id.to_owned()),
            &replies,
        ));
        let own = [
            ObjectKind::Activity,
            ObjectKind::ProjectRecords,
            ObjectKind::Names,
            ObjectKind::Project,
        ];
        entries.extend(own.map(|kind| removal(kind, id)));
        self.commit(&lock, entries)?;
        Ok(true)
    }
}
