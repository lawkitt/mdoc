//! Forgetting a name, and Documents that move or go, with their names.
use super::{Known, NamesFile, Unsaved, damaged, join, lost, owner_of};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::Record,
    records::{Document, DocumentSummary, NewProject, Owner, Project, Reply, ReplyOwner},
    vault::{Vault, commit::Entry, document_removals, removal, reply_removals},
};
use mdoc_pii::rules::{self, Number, Summary};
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
    /// The Document as it is open there, with the Undo and Redo of the
    /// `unsaved` one that was moved.
    pub open: rules::Document,
}

/// What deleting a Project does with its Documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names it uses.
    MoveToUnfiled,
    Delete,
}

impl Vault {
    /// The ids of Project `id`'s own AI Replies, the ones deleted with it
    /// whatever becomes of its Documents, whose replies follow them.
    pub fn replies_of_project(&self, id: &str) -> Vec<String> {
        let own = ReplyOwner::Project(id.to_string());
        (self.replies().into_iter())
            .filter(|reply| reply.owner == own)
            .map(|reply| reply.id)
            .collect()
    }

    /// Forget: the words of `number`, and of all that are one with it, go
    /// from each Document of `owner`, its replies, its names and its lists, in
    /// one commit. An open Document's Undo is its app's to clear.
    pub fn forget(
        &self,
        owner: &Owner,
        number: Number,
        seen: Option<&Known>,
    ) -> Result<Known, VaultError> {
        let lock = self.write_lock()?;
        // One that can't be read only now would keep the words.
        self.retry_unopened::<Document>()?;
        self.retry_unopened::<Reply>()?;
        let mut known = self.known_as_seen(owner, seen)?;
        let before = known.file.clone();
        let stored = self.members(owner)?;
        let replies = self.replies_of(owner)?;
        let mut documents: Vec<rules::Document> = stored.iter().map(Document::open).collect();
        let mut answers: Vec<rules::Reply> = (replies.iter())
            .flat_map(|reply| [reply.open(), reply.open_title()])
            .collect();
        let group = known.names().group(number);
        let words = known.project().words_of(&group);
        if seen.is_some_and(|seen| seen.clone().project().words_of(&group) != words) {
            return Err(VaultError::Changed);
        }
        (known.project()).forget(number, &mut documents, &mut answers);
        let mut entries = self.names_entry(&mut known, &before)?;
        if let Owner::Project(id) = owner {
            let stored: Project = self.load_record(id)?;
            let mut project = stored.clone();
            for words in &words {
                project.lists.remove_always(words);
                project.lists.remove_never(words);
            }
            if project.lists != stored.lists {
                let revision = self.next_revision(&stored)?;
                project.settle(&stored, revision, crate::clock::now());
                entries.push(Entry::Put {
                    kind: ObjectKind::Project,
                    id: id.clone(),
                    plain: self.record_plain(&mut project)?,
                });
            }
        }
        for (stored, document) in stored.iter().zip(&documents) {
            if *document != stored.open() {
                let mut record = self.closed(stored, document, &mut known)?;
                record.written_revision = stored.written_revision;
                entries.push(self.document_entry(&mut record)?);
            }
        }
        let mut answers = answers.into_iter();
        for mut reply in replies {
            if let (Some(answer), Some(title)) = (answers.next(), answers.next())
                && (answer != reply.open() || title != reply.open_title())
            {
                reply.close(answer);
                reply.title_names = title.state.names;
                entries.push(self.reply_entry(&mut reply)?);
            }
        }
        self.commit_some(&lock, entries)?;
        let mut state = self.state();
        // Those that don't open are in the manifest alone.
        let last = (state.manifest.documents.damaged.values_mut())
            .filter_map(|unopened| unopened.last.as_mut())
            .filter(|last| last.is_of(owner));
        let mut missed = Vec::new();
        for last in last {
            let mut places = last.known.places.iter();
            if places.any(|used| used.words.is_some() && group.contains(&used.number)) {
                missed.push(last.title.clone());
            }
            let there = |number: Number| known.names().get(number).is_some();
            (last.known.places).retain(|used| there(used.number));
            last.names.retain(|number, _| there(*number));
        }
        state.missed_by_forget.extend(missed);
        state.dirty = true;
        drop(state);
        self.write_manifest_now()?;
        Ok(known)
    }

    /// The replies that read the names of `owner`, as of the last check of the
    /// folder.
    fn replies_of(&self, owner: &Owner) -> Result<Vec<Reply>, VaultError> {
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

    /// Moves Document `id`, or what its writer has of it, into Project `to`,
    /// or to Unfiled, with its names and the replies saved for it. A move back
    /// is one more move.
    pub fn file_document(
        &self,
        id: &str,
        unsaved: Option<Unsaved<'_>>,
        to: Option<&str>,
    ) -> Result<Filed, VaultError> {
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
        let mut open = self.opened_by(&stored, unsaved, &mut from)?;
        let (document, mut entries) = self.filing(&stored, &mut open, &mut from, &mut known)?;
        if from.owner != Owner::Document(stored.id.clone()) {
            entries.extend(self.names_entry(&mut from, &was)?);
        }
        self.commit_some(&lock, entries)?;
        Ok(Filed {
            document,
            project,
            from: stored.project,
            known,
            open,
        })
    }

    /// [`Self::file_document`] into a new Project, set up by `setup`, in the
    /// one commit.
    pub fn file_in_new_project(
        &self,
        id: &str,
        unsaved: Option<Unsaved<'_>>,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<Filed, VaultError> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(id)?;
        let mut project = Self::new_project(new, setup)?;
        let mut known = self.empty(Owner::Project(project.id.clone()))?;
        let mut from = self.known_locked(&owner_of(&stored))?;
        let was = from.file.clone();
        let mut open = self.opened_by(&stored, unsaved, &mut from)?;
        let (document, mut entries) = self.filing(&stored, &mut open, &mut from, &mut known)?;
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
            open,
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
            unread: None,
            unstored: false,
            copies_unstored: false,
            read: super::Read::now(),
        })
    }

    /// `stored` to be moved from `from`, or what its writer has of it with its
    /// Undo and Redo: a step back after the move stays one.
    fn opened_by(
        &self,
        stored: &Document,
        unsaved: Option<Unsaved<'_>>,
        from: &mut Known,
    ) -> Result<rules::Document, VaultError> {
        let mut open = self.current(stored, unsaved, from.names())?;
        if let Some(Unsaved { document, .. }) = unsaved {
            from.project().saved(&stored.open(), &open);
            // One with somebody who was forgotten meanwhile brings nobody back.
            let mut steps = document.undo.iter().chain(&document.redo);
            if steps.all(|step| lost([step], from.names()).is_empty()) {
                open.undo.clone_from(&document.undo);
                open.redo.clone_from(&document.redo);
            }
        }
        Ok(open)
    }

    /// `document`, which is `stored`, as it is once it went from `from` to
    /// `to`, and its writes, with the names of `to`. An Unfiled Document's own
    /// names go with it; those of a Project stay to be written.
    fn filing(
        &self,
        stored: &Document,
        document: &mut rules::Document,
        from: &mut Known,
        to: &mut Known,
    ) -> Result<(Document, Vec<Entry>), VaultError> {
        self.current_replies()?;
        let replies = self.replies_of(&Owner::Document(stored.id.clone()))?;
        let replies: Vec<rules::Reply> = (replies.iter())
            .flat_map(|reply| [reply.open(), reply.open_title()])
            .collect();
        let was = to.file.clone();
        (from.project()).move_document(&mut to.project(), document, &replies);
        (from.documents).retain(|other| other.document != stored.id);
        let mut entries = Vec::new();
        let owner = Owner::Document(stored.id.clone());
        let own = match self.copies_there(&owner)? {
            Some(own) => own,
            // Its Project has them too.
            None if stored.project.is_some() => {
                let own = from.copies_of(&stored.id);
                if !own.is_empty() {
                    entries.push(self.copies_put(&owner, &own)?);
                }
                own
            }
            None => Vec::new(),
        };
        if !own.is_empty() {
            let new = join(&mut to.copies, own);
            // An Unfiled Document's own are in its file already.
            to.copies_unstored |= new && matches!(to.owner, Owner::Project(_));
            to.file.copies = to.copies.len();
        }
        // Without a file, the names of a Project are lost, and so are those of
        // places that have a number.
        let due = matches!(to.owner, Owner::Project(_)) || !document.state.places.is_empty();
        to.unstored |= due && self.access.names_there(to.owner.id())?.is_none();
        entries.extend(self.names_entry(to, &was)?);
        if stored.project.is_none() {
            entries.push(removal(ObjectKind::Names, &stored.id));
        }
        let mut moved = stored.clone();
        moved.project = match &to.owner {
            Owner::Project(id) => Some(id.clone()),
            Owner::Document(_) => None,
        };
        moved.close(document, &to.project());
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
        let mut projects: BTreeMap<String, Vec<Summary>> = BTreeMap::new();
        for id in ids.iter().collect::<BTreeSet<_>>() {
            match self.load_record::<Document>(id) {
                Ok(document) if !still(&document) => return Ok(false),
                Ok(document) => {
                    if let Some(project) = &document.project {
                        let known = DocumentSummary::of(&document).known();
                        (projects.entry(project.clone()).or_default()).push(known);
                    }
                }
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                Err(_) => {
                    let table = &self.state().manifest.documents;
                    let last = table.damaged.get(*id);
                    if let Some(last) = last.and_then(|unopened| unopened.last.as_ref())
                        && let Some(project) = &last.project
                    {
                        (projects.entry(project.clone()).or_default()).push(last.known());
                    }
                }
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
                known.project().remove(document);
            }
            entries.extend(self.names_entry(&mut known, &before)?);
        }
        self.commit(&lock, entries)?;
        self.write_manifest_now()?;
        Ok(true)
    }

    /// The Documents of `project` that don't open, or for `None` the Unfiled
    /// ones, as they were last read. One that nobody can say anything of is
    /// among the Unfiled ones, without a title.
    pub fn unopened_in(&self, project: Option<&str>) -> Vec<DocumentSummary> {
        let mut unopened = self.unopened();
        unopened.retain(|one| one.project.as_deref() == project);
        unopened
    }

    /// Those of every Project, and the Unfiled ones.
    pub fn unopened(&self) -> Vec<DocumentSummary> {
        let state = self.state();
        (state.manifest.documents.damaged.iter())
            .map(|(id, one)| (one.last.clone()).unwrap_or_else(|| DocumentSummary::unknown(id)))
            .collect()
    }

    /// The titles of the Documents that kept somebody at a Forget, as they
    /// didn't open, each once, for the user to be told: that person comes back
    /// when one opens again.
    pub fn missed_by_forget(&self) -> Vec<String> {
        std::mem::take(&mut self.state().missed_by_forget)
    }

    /// Deletes Project `id` with its names, its own replies, its activity and
    /// its copies, and deletes its Documents or moves them to Unfiled, in one
    /// commit. One of [`Self::unopened_in`] goes with it, and can't be moved.
    /// `asked`: only while its Documents, those too, and its own replies are
    /// the ones the user was asked about; false when they differ.
    pub fn discard_project(
        &self,
        id: &str,
        documents: ProjectDocuments,
        asked: Option<(&[String], &[String])>,
    ) -> Result<bool, VaultError> {
        let lock = self.write_lock()?;
        // One that can't be read only now would stay in a Project that is gone.
        self.retry_unopened::<Document>()?;
        let owner = Owner::Project(id.to_owned());
        let mut known = self.known_locked(&owner)?;
        let (replies, _) = self.current_replies()?;
        let unopened = self.unopened_in(Some(id));
        if let Some(document) = unopened.first()
            && documents == ProjectDocuments::MoveToUnfiled
        {
            return Err(damaged(ObjectKind::Document, &document.id));
        }
        let members = self.documents_in(Some(id)).into_iter().chain(unopened);
        let members: Vec<String> = members.map(|summary| summary.id).collect();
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
                    let (mut to, mut open) = (
                        self.empty(Owner::Document(stored.id.clone()))?,
                        stored.open(),
                    );
                    entries.extend(self.filing(&stored, &mut open, &mut known, &mut to)?.1);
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
        self.write_manifest_now()?;
        Ok(true)
    }
}
