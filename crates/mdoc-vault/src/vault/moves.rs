//! Moving a Document into or out of a Project, and deleting a Project
//! (#1091 Decisions 4 and 9), by Document id. A move carries the names its
//! review and its replies use from the table it leaves into the table it
//! joins (docs/specs/names-moves.md).
use super::{Vault, WriteLock};
use crate::{
    VaultError,
    clock::now,
    is_id,
    names::{self, AskedName, Incoming, Owner, admit},
    records::{Document, NewProject, Project, ReplyOwner},
};
use mdoc_pii::names::NameId;
use mdoc_pii::saved::SavedReview;
use std::collections::BTreeSet;

mod carried;

/// What a move answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Move {
    Done(Box<Moved>),
    /// Nothing is written: the Project it goes to forgot these names, and
    /// the user has not agreed to each.
    Asks(Vec<AskedName>),
}

impl Move {
    /// What it did, when it asked nothing.
    pub fn done(self) -> Option<Moved> {
        match self {
            Self::Done(moved) => Some(*moved),
            Self::Asks(_) => None,
        }
    }
}

/// What a move did.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// The Document as saved in its new place, its text in the aliases it
    /// has there.
    pub document: Document,
    /// The Project it is in now; `None`: Unfiled.
    pub project: Option<Project>,
    /// The Project it left; `None` when it was Unfiled. Its table keeps
    /// every name, so replies to text already sent still restore there.
    pub left: Option<Project>,
    /// What [`Vault::undo_move`] takes to move it back.
    pub undo: MoveUndo,
    /// How many of the names its review marks took another alias.
    pub renumbered: usize,
    /// Whether the move took apart names merged where it came from: two or
    /// more groups of the table it joined hold them, and a move never links
    /// two names there, so they are apart there and can be merged again.
    /// Names of a group one group there holds arrive linked into it, with
    /// no notice (#1527 Decision 21).
    pub apart: bool,
}

/// How to move a Document back where a move took it from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveUndo {
    pub document: String,
    /// The Project it left; `None`: Unfiled.
    pub project: Option<String>,
}

/// What deleting a Project does with its Documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names it uses.
    MoveToUnfiled,
    Delete,
}

/// Where a move goes.
enum Target<'a> {
    Project(&'a str),
    /// A new Project, set up before its first write.
    New(NewProject, Box<dyn FnOnce(&mut Project) + 'a>),
    Unfiled,
}

/// Where a move goes, loaded.
enum Landing {
    Project(Project),
    /// A Project the move makes: its first write is in the move's commit.
    New(Project),
    Unfiled,
}

impl Vault {
    /// Move a Document into Project `to`, or Unfiled for `None`. What its
    /// review and its own replies use comes into the table it joins, each
    /// name under its own id, a clashing alias taking the next free number;
    /// its text is rewritten with the aliases they have there. The table it
    /// left keeps every name. Refused for a Document already there.
    ///
    /// It asks when a name live where it is, which its text or its replies
    /// restore, is forgotten where it goes: `agreed` holds those the user
    /// was told of, read under the write lock, so a Forget since asks again.
    ///
    /// The Document, the new Project when the move makes one and the table
    /// it joins are written as one commit: a failure or a crash leaves the
    /// move whole or not at all. A copy of the Document saved after the
    /// move is skipped as stale: open it again.
    pub fn move_document(
        &self,
        document: &str,
        to: Option<&str>,
        agreed: &[NameId],
    ) -> Result<Move, VaultError> {
        let lock = self.write_lock()?;
        let target = to.map_or(Target::Unfiled, Target::Project);
        self.move_locked(&lock, document, target, Some(agreed))
    }

    /// [`Self::move_document`] into a new Project, whose first write is in
    /// the move's commit: a move that fails or crashes leaves no new
    /// Project behind.
    pub fn move_document_to_new_project(
        &self,
        document: &str,
        new: NewProject,
    ) -> Result<Moved, VaultError> {
        self.move_document_to_new_project_with(document, new, |_| {})
    }

    /// [`Self::move_document_to_new_project`], the new Project set up by
    /// `setup` (its categories, its dismissed hints) before its first
    /// write.
    pub fn move_document_to_new_project_with(
        &self,
        document: &str,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<Moved, VaultError> {
        let lock = self.write_lock()?;
        let target = Target::New(new, Box::new(setup));
        self.move_unasked(&lock, document, target)
    }

    /// Undo a move: the Document moves back as [`Self::move_document`]
    /// moves it, and asks as it asks. Every name the move brought stays
    /// where it went, as replies saved there may name it. Never refused for
    /// what changed since (docs/specs/names-moves.md, Undo): back already,
    /// it stays, and the answer is where it is.
    pub fn undo_move(&self, undo: &MoveUndo, agreed: &[NameId]) -> Result<Move, VaultError> {
        let lock = self.write_lock()?;
        if !is_id(&undo.document) {
            return Err(VaultError::InvalidId);
        }
        let stored: Document = self.load_record(&undo.document)?;
        if stored.project == undo.project {
            let project = (stored.project.as_deref())
                .map(|id| self.load_record::<Project>(id))
                .transpose()?;
            return Ok(Move::Done(Box::new(Moved {
                undo: MoveUndo {
                    document: stored.id.clone(),
                    project: stored.project.clone(),
                },
                document: stored,
                project,
                left: None,
                renumbered: 0,
                apart: false,
            })));
        }
        let target = undo
            .project
            .as_deref()
            .map_or(Target::Unfiled, Target::Project);
        self.move_locked(&lock, &undo.document, target, Some(agreed))
    }

    /// A review begun before the Vault (on a `MemoryNames`, or a phone's
    /// stand-in) joins `owner`'s table (docs/specs/names-commit.md,
    /// Before the Vault): `incoming`, its names, admitted in one
    /// transaction under `.lock`, written whole or not at all, and shown by
    /// the owner's door. `owner` must stand: a new Unfiled Document's
    /// record is made first.
    pub fn admit_new(&self, owner: &Owner, incoming: &Incoming) -> Result<(), VaultError> {
        if !is_id(owner.id()) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.write_lock()?;
        names::check_owner(&self.access, owner, None)?;
        let stored = names::read_table(&self.access, owner)?;
        let mut table = stored.clone();
        (self.access).numbering(|numbers| {
            admit(incoming, &mut table, numbers)
                .map_err(|error| VaultError::Names(error.to_string()))
        })?;
        if table != stored {
            table.revision = stored.revision + 1;
            if let Err(error) = names::write_table(&self.access, owner, &stored, &mut table) {
                if let (Some(door), Ok(now)) = (
                    self.name_doors().get(owner),
                    names::read_table(&self.access, owner),
                ) {
                    door.publish(now);
                }
                return Err(error);
            }
        }
        if let Some(door) = self.name_doors().get(owner) {
            door.publish(table);
        }
        Ok(())
    }

    /// Delete a Project, first moving its Documents to Unfiled or deleting
    /// them, then its own AI Replies; a Document's replies follow it. Later
    /// saves of it by this handle are skipped. A crash part way leaves the
    /// Project with the Documents and replies not yet done; deleting again
    /// finishes. A Document that cannot be read for now refuses the delete,
    /// as it may be in the Project; one that never will (another key,
    /// damaged) is passed over.
    pub fn delete_project(&self, id: &str, documents: ProjectDocuments) -> Result<(), VaultError> {
        self.delete_project_of(id, documents, None).map(|_| ())
    }

    /// [`Self::delete_project`], only while the Project's Documents are
    /// still `members` and its own AI Replies `replies`, the ones the user
    /// was asked about: compared under the write lock, so one filed in
    /// meanwhile is never deleted unasked. `Ok(false)` when they differ,
    /// and nothing is changed.
    pub fn delete_project_with(
        &self,
        id: &str,
        documents: ProjectDocuments,
        members: &[String],
        replies: &[String],
    ) -> Result<bool, VaultError> {
        self.delete_project_of(id, documents, Some((members, replies)))
    }

    /// The ids of Project `id`'s own AI Replies, the ones deleted with it
    /// whatever becomes of its Documents, whose replies follow them.
    pub fn replies_of_project(&self, id: &str) -> Vec<String> {
        let own = ReplyOwner::Project(id.to_string());
        (self.replies().into_iter())
            .filter(|reply| reply.owner == own)
            .map(|reply| reply.id)
            .collect()
    }

    fn delete_project_of(
        &self,
        id: &str,
        documents: ProjectDocuments,
        asked: Option<(&[String], &[String])>,
    ) -> Result<bool, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        if let Err(error) = self.load_record::<Project>(id) {
            // A delete whose record's or table's removal failed after its
            // record went: deleting again forgets the Project and its door
            // and removes the table (rollup #1617 review, #1625 review).
            if matches!(error, VaultError::NotFound { .. }) {
                let listed = {
                    let state = self.state();
                    let projects = &state.manifest.projects;
                    projects.ok.contains_key(id) || projects.damaged.contains_key(id)
                };
                if listed {
                    self.forget_deleted::<Project>(id)?;
                }
                self.name_doors().remove(&Owner::Project(id.to_string()));
                self.delete_orphan_names(&lock, id)?;
            }
            return Err(error);
        }
        self.rescan()?;
        let unopened: Vec<String> =
            (self.state().manifest.documents.damaged.keys().cloned()).collect();
        for document in unopened {
            match self.load_record::<Document>(&document) {
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                _ => continue,
            }
        }
        if let Some((members, replies)) = asked {
            let documents: BTreeSet<String> = (self.documents_in(Some(id)).into_iter())
                .map(|summary| summary.id)
                .collect();
            let own: BTreeSet<String> = self.replies_of_project(id).into_iter().collect();
            if documents != members.iter().cloned().collect()
                || own != replies.iter().cloned().collect()
            {
                return Ok(false);
            }
        }
        // Its AI activity and the exit records made under it first: a
        // failure there leaves the Project whole. Its documents keep their
        // own copies, which still name it (#1955 correction 5).
        self.delete_activity_locked(&lock, id)?;
        self.check_alive()?;
        super::remove_sealed(&crate::manifest::project_records_path(&self.root, id))?;
        for document in self.documents_in(Some(id)) {
            match documents {
                ProjectDocuments::MoveToUnfiled => {
                    self.move_unasked(&lock, &document.id, Target::Unfiled)?;
                }
                ProjectDocuments::Delete => self.delete_document_locked(&lock, &document.id)?,
            }
        }
        // Its own replies go with it; its Documents' follow them.
        // Its table of names after its record, as a Document's.
        self.delete_replies_of(&lock, &ReplyOwner::Project(id.to_string()))?;
        super::remove_sealed(&crate::manifest::project_path(&self.root, id))?;
        // The delete has committed: the Project leaves memory before its
        // table goes, so a failed removal there holds nothing up.
        self.forget_deleted::<Project>(id)?;
        self.delete_names_locked(&lock, &Owner::Project(id.to_string()))?;
        Ok(true)
    }

    /// A move to a table no list shows, so none forgot a name in it: a new
    /// Project's, or an Unfiled document's own.
    fn move_unasked(
        &self,
        lock: &WriteLock<'_>,
        document: &str,
        target: Target<'_>,
    ) -> Result<Moved, VaultError> {
        match self.move_locked(lock, document, target, None)? {
            Move::Done(moved) => Ok(*moved),
            Move::Asks(_) => unreachable!("it was not to ask"),
        }
    }

    /// `agreed`: `None` asks nothing.
    fn move_locked(
        &self,
        lock: &WriteLock<'_>,
        document: &str,
        target: Target<'_>,
        agreed: Option<&[NameId]>,
    ) -> Result<Move, VaultError> {
        if !is_id(document) {
            return Err(VaultError::InvalidId);
        }
        let stored: Document = self.load_record(document)?;
        self.next_revision(&stored)?;
        let left: Option<Project> = match &stored.project {
            Some(id) => match self.load_record(id) {
                Err(VaultError::NotFound { .. }) => None,
                loaded => Some(loaded?),
            },
            None => None,
        };
        let mut to = match target {
            Target::Project(id) if stored.project.as_deref() == Some(id) => {
                return Err(VaultError::AlreadyThere);
            }
            Target::Project(id) => Landing::Project(self.load_record(id)?),
            Target::New(new, setup) => Landing::New(Self::new_project(new, setup)?),
            Target::Unfiled if stored.project.is_none() => return Err(VaultError::AlreadyThere),
            Target::Unfiled => Landing::Unfiled,
        };
        // What its review and its own replies use comes into the table it
        // joins, read before anything is written: a move it refuses writes
        // nothing.
        let to_owner = match &to {
            Landing::Project(project) | Landing::New(project) => Owner::Project(project.id.clone()),
            Landing::Unfiled => Owner::Document(stored.id.clone()),
        };
        let review = stored.review.clone().unwrap_or_default();
        let carried = match self.carry_names(&stored, &review, &to_owner, agreed)? {
            Ok(carried) => carried,
            Err(asks) => return Ok(Move::Asks(asks)),
        };
        // A new Project keeps the dismissed hints between the names its
        // document marks, one merged away where it was too; its old
        // Project's other names, which the review knows of but its text
        // does not hold, stay behind (names-moves.md, The move). Their
        // ids hold there: every name enters an empty table as itself.
        if let Landing::New(project) = &mut to {
            let marked = marked_names(&review);
            (project.dismissed_hint_ids).retain(|(a, b)| marked.contains(a) && marked.contains(b));
        }
        let mut moved = stored.clone();
        // Its text and review as they read in the table it joins.
        moved.markdown = carried.text.clone();
        moved.project = match &to {
            Landing::Project(project) | Landing::New(project) => Some(project.id.clone()),
            Landing::Unfiled => None,
        };
        // Readiness was of the text in the table it left.
        moved.ready_fingerprint = None;
        // And the user's check below the floor was of that text.
        moved.names_checked_by_hand = false;
        // Its review comes along, as it reads there: Keeps, Not a
        // name and the wording of each occurrence stay. One still finding
        // its names comes too (#1527 Decision 17: its Keeps survive), and
        // the next open scans again.
        moved.scanned &= !carried.review.awaiting_discovery;
        moved.review = (stored.review.as_ref()).map(|_| carried.review.clone());
        // Its counts were of the names where it was.
        moved.counts = None;
        // Its text is still to be made, though the move writes it.
        moved.unconverted = stored.pending_conversion();
        let (joined, made) = match to {
            Landing::Project(project) => (Some(project), None),
            Landing::New(project) => (Some(project.clone()), Some(project)),
            Landing::Unfiled => (None, None),
        };
        let moved = self.commit_carried(lock, moved, made.as_ref(), &to_owner, &carried)?;
        Ok(Move::Done(Box::new(Moved {
            undo: MoveUndo {
                document: stored.id.clone(),
                project: stored.project.clone(),
            },
            document: moved,
            project: joined,
            left,
            renumbered: carried.renumbered,
            apart: carried.apart,
        })))
    }

    /// `document` as the next revision over its stored one, keeping the
    /// Project it names: only a move changes that.
    fn settled(&self, mut document: Document) -> Result<Document, VaultError> {
        let stored: Document = self.load_record(&document.id)?;
        let project = document.project.take();
        crate::manifest::Record::settle(
            &mut document,
            &stored,
            self.next_revision(&stored)?,
            now(),
        );
        document.project = project;
        Ok(document)
    }
}

/// The names `review` marks in its document's text: applied, or picked for
/// a wording it mentions.
fn marked_names(review: &SavedReview) -> std::collections::HashSet<NameId> {
    let pending: std::collections::HashSet<u64> = review
        .pending
        .iter()
        .map(|mention| mention.wording)
        .collect();
    let mentioned = (review.wordings.iter())
        .filter(|wording| !wording.mentions.is_empty() || pending.contains(&wording.id))
        .filter_map(|wording| wording.name.as_ref());
    let forms = (review
        .wordings
        .iter()
        .filter_map(|wording| wording.form_of.clone()))
    .chain(
        review
            .applied
            .iter()
            .filter_map(|applied| applied.form_of.clone()),
    );
    (review.applied.iter().map(|applied| &applied.name))
        .chain(mentioned)
        .map(|name| name.name.clone())
        .chain(forms)
        .collect()
}
