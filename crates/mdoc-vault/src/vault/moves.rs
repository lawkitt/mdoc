//! Moving a Document into or out of a Project, and deleting a Project
//! (#1091 Decisions 4 and 9), by Document id. A move carries the names its
//! review and its replies use from the table it leaves into the table it
//! joins (docs/specs/names-moves.md).
use super::{Vault, WriteLock};
use crate::{
    ObjectKind, VaultError,
    clock::now,
    is_id,
    names::{self, AskedName, Incoming, Owner, admit},
    records::{Document, NewProject, Project, ReplyOwner},
};
use mdoc_pii::names::NameId;
use mdoc_pii::saved::SavedReview;
use std::collections::BTreeSet;

mod carried;
use carried::Landed;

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
        self.move_locked(&lock, document, target, agreed)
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
        let (landed, moved) = self.plan_unasked(document, target)?;
        self.commit_moves(&lock, landed.entries, &[landed.to])?;
        Ok(moved)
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
        self.move_locked(&lock, &undo.document, target, agreed)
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

    /// Delete a Project with its own AI Replies, its AI activity and the exit
    /// records made under it, and move its Documents to Unfiled or delete
    /// them; a Document's replies follow it, and its own exit records, which
    /// still name the Project (#1955 correction 5). One commit: a refusal or a
    /// crash leaves all of it done or none. Later saves of it by this handle
    /// are skipped. A Document or reply that cannot be read for now refuses
    /// the delete, as it may be the Project's; one that never will (another
    /// key, damaged) is passed over.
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
        self.load_record::<Project>(id)?;
        let (replies, _) = self.current_replies()?;
        self.retry_unopened::<Document>()?;
        // A Project that can't be read for now may be where a document's
        // records go: refuse, as for a document (#2034).
        self.retry_unopened::<Project>()?;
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
        // Handed on from what the retries just read, before planning the
        // moves reads the folder again and a Project unreadable since then
        // would drop out of it (Astra on #2035).
        let (mut entries, mut to) = (self.hand_on_records(id)?, Vec::new());
        for document in self.documents_in(Some(id)) {
            match documents {
                ProjectDocuments::MoveToUnfiled => {
                    let (landed, _) = self.plan_unasked(&document.id, Target::Unfiled)?;
                    entries.extend(landed.entries);
                    to.push(landed.to);
                }
                ProjectDocuments::Delete => {
                    entries.extend(super::document_removals(&document.id, &replies));
                }
            }
        }
        entries.extend(super::reply_removals(
            &ReplyOwner::Project(id.to_string()),
            &replies,
        ));
        entries.extend(
            [
                ObjectKind::Activity,
                ObjectKind::ProjectRecords,
                ObjectKind::Project,
                ObjectKind::Names,
            ]
            .map(|kind| super::removal(kind, id)),
        );
        self.commit_moves(&lock, entries, &to)?;
        Ok(true)
    }

    /// A move to a table no list shows, so none forgot a name in it: a new
    /// Project's, or an Unfiled document's own.
    fn plan_unasked(
        &self,
        document: &str,
        target: Target<'_>,
    ) -> Result<(Landed, Moved), VaultError> {
        self.plan_move(document, target, None)?
            .map_err(|_| unreachable!("it was not to ask"))
    }

    fn move_locked(
        &self,
        lock: &WriteLock<'_>,
        document: &str,
        target: Target<'_>,
        agreed: &[NameId],
    ) -> Result<Move, VaultError> {
        let (landed, moved) = match self.plan_move(document, target, Some(agreed))? {
            Ok(planned) => planned,
            Err(asks) => return Ok(Move::Asks(asks)),
        };
        self.commit_moves(lock, landed.entries, &[landed.to])?;
        Ok(Move::Done(Box::new(moved)))
    }

    /// What a move of `document` writes and answers, worked out and not
    /// written, or the names it asks about first. `agreed`: `None` asks
    /// nothing.
    fn plan_move(
        &self,
        document: &str,
        target: Target<'_>,
        agreed: Option<&[NameId]>,
    ) -> Result<Result<(Landed, Moved), Vec<AskedName>>, VaultError> {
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
            Err(asks) => return Ok(Err(asks)),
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
        let landed = self.landed(moved, made.as_ref(), &to_owner, &carried)?;
        let moved = Moved {
            undo: MoveUndo {
                document: stored.id.clone(),
                project: stored.project.clone(),
            },
            document: landed.document.clone(),
            project: joined,
            left,
            renumbered: carried.renumbered,
            apart: carried.apart,
        };
        Ok(Ok((landed, moved)))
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
