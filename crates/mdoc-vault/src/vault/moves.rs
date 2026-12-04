//! Moving a Document into or out of a Project, and deleting a Project
//! (#1091 Decisions 4 and 9), by Document id.
use super::{Vault, WriteLock};
use crate::{
    VaultError,
    clock::now,
    is_id,
    mapping::{Identity, Mapping, Standing},
    records::{Document, NewProject, Project, Reply, ReplyOwner},
};
use std::{collections::HashSet, sync::Arc};

use mdoc_pii::{
    Category, Review,
    numbering::Numbers,
    restore::{ExportedIdentity, Linking, RestoreMap, plan_join_past, sole_holder},
    saved::RestoreError,
    saved::SavedReview,
};

/// What a move did.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// The Document as saved in its new place, its text in the aliases it
    /// has there.
    pub document: Document,
    /// The Project it is in now; `None`: Unfiled.
    pub project: Option<Project>,
    /// The Project it left, as stored after it left; `None` when it was
    /// Unfiled. It keeps its identities, so replies to text already sent
    /// still restore with it.
    pub left: Option<Project>,
    /// What [`Vault::undo_move`] takes to move it back.
    pub undo: MoveUndo,
    /// Whether the move took apart names merged where it came from: two or
    /// more groups of the place it joined hold them, and a move never links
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
    /// Its own mapping when it left Unfiled, so its names take their old
    /// aliases again; empty when it left a Project.
    pub mapping: Mapping,
    /// Ids of the identities the move added where it went. Moving back
    /// takes out those nothing there uses; a caller clears them when text
    /// shared from there since may name them.
    pub added: Vec<String>,
    /// The Project the move put it in; `None`: Unfiled.
    pub went: Option<String>,
    /// The names where it went, and where it left when that was a
    /// Project, right after the move: once either differs, the move is no
    /// longer undone (#1527 Decision 20). An Unfiled source is
    /// [`Self::mapping`] and cannot change.
    pub names_went: Names,
    pub names_left: Option<Names>,
}

/// A mapping's names, as a move compares them: its identities in id order
/// and its Not a name notes, not the numbers it gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names(Box<Mapping>);

impl Names {
    pub fn of(mapping: &Mapping) -> Self {
        let mut names = Mapping {
            given: Vec::new(),
            ..mapping.clone()
        };
        names.identities.sort_by(|a, b| a.id.cmp(&b.id));
        (names.not_names).sort_by(|a, b| {
            (&a.document, &a.identity, &a.wording).cmp(&(&b.document, &b.identity, &b.wording))
        });
        Self(Box::new(names))
    }
}

/// What deleting a Project does with its Documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names its text uses.
    MoveToUnfiled,
    Delete,
}

/// Where a move goes.
enum Target<'a> {
    /// A Project, with the numbering its open members share now, when
    /// this handle has one: its unsaved aliases are taken too.
    Project(&'a str, Option<&'a Numbers>),
    /// A new Project, set up before its first write.
    New(NewProject, Box<dyn FnOnce(&mut Project) + 'a>),
    /// Unfiled, starting from this mapping of its own.
    Unfiled(Mapping),
}

/// Where a move goes, loaded.
enum Landing {
    Project(Project),
    Unfiled(Mapping),
}

impl Landing {
    fn mapping(&self) -> &Mapping {
        match self {
            Self::Project(project) => &project.mapping,
            Self::Unfiled(mapping) => mapping,
        }
    }
}

impl Vault {
    /// Move a Document into Project `to`, or Unfiled for `None`. Its names
    /// line up with the mapping it joins: a name known there takes its
    /// alias, a clashing alias the next unused number, the other names
    /// there are proposed, and its text is rewritten with the new aliases.
    /// The Project it left keeps its identities. Refused for a Document
    /// already there.
    ///
    /// The Project joined is saved first, then the Document, then the
    /// Project left; a step that fails puts the earlier ones back, and a
    /// crash between them leaves at most unused names in the Project
    /// joined. A copy of the Document saved after the move is skipped as
    /// stale: open it again.
    pub fn move_document(&self, document: &str, to: Option<&str>) -> Result<Moved, VaultError> {
        let lock = self.write_lock()?;
        let target = match to {
            Some(id) => Target::Project(id, None),
            None => Target::Unfiled(Mapping::default()),
        };
        self.move_locked(&lock, document, target, &[])
    }

    /// [`Self::move_document`] into Project `to`, whose open members share
    /// `live`: an alias it gave a member that has not saved yet is taken
    /// too, by number, so the moved Document never keeps it.
    pub fn move_document_past(
        &self,
        document: &str,
        to: &str,
        live: &Numbers,
    ) -> Result<Moved, VaultError> {
        let lock = self.write_lock()?;
        self.move_locked(&lock, document, Target::Project(to, Some(live)), &[])
    }

    /// [`Self::move_document`] into a new Project. A move that fails leaves
    /// no new Project behind; a crash may leave it, empty.
    pub fn move_document_to_new_project(
        &self,
        document: &str,
        new: NewProject,
    ) -> Result<Moved, VaultError> {
        self.move_document_to_new_project_with(document, new, |_| {})
    }

    /// [`Self::move_document_to_new_project`], the new Project set up by
    /// `setup` (its categories, its dismissed hints) before its first
    /// write: one move, so a failure leaves neither the Project nor the
    /// move behind.
    pub fn move_document_to_new_project_with(
        &self,
        document: &str,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<Moved, VaultError> {
        let lock = self.write_lock()?;
        self.move_locked(&lock, document, Target::New(new, Box::new(setup)), &[])
    }

    /// Undo a move: the Document moves back as [`Self::move_document`]
    /// moves it, its names taking their old aliases there (a name added
    /// meanwhile takes a fresh number). From where it leaves now, the
    /// identities the move added go again unless another Document there
    /// still uses their alias.
    ///
    /// Refused with [`VaultError::ChangedSinceMove`], writing nothing, once
    /// the names where it went or where it left differ from right after the
    /// move (#1527 Decision 20): moving back would line them up with names
    /// the user has changed since.
    pub fn undo_move(&self, undo: &MoveUndo) -> Result<Moved, VaultError> {
        let lock = self.write_lock()?;
        self.check_undo(undo)?;
        let target = match &undo.project {
            Some(id) => Target::Project(id, None),
            None => Target::Unfiled(undo.mapping.clone()),
        };
        self.move_locked(&lock, &undo.document, target, &undo.added)
    }

    /// Whether the names the move left behind still stand (Decision 20),
    /// under the write lock. A document no longer where the move put it
    /// counts as changed, unless it is back where it came from: the move
    /// refuses that, as any move does.
    fn check_undo(&self, undo: &MoveUndo) -> Result<(), VaultError> {
        if !is_id(&undo.document) {
            return Err(VaultError::InvalidId);
        }
        let stored: Document = self.load_record(&undo.document)?;
        if stored.project == undo.project {
            return Ok(());
        }
        if stored.project != undo.went {
            return Err(VaultError::ChangedSinceMove);
        }
        let went = match &stored.project {
            Some(id) => Names::of(&self.load_record::<Project>(id)?.mapping),
            None => Names::of(&stored.mapping),
        };
        if went != undo.names_went {
            return Err(VaultError::ChangedSinceMove);
        }
        // A Project it cannot read now is not judged unchanged: the move
        // would read it again, and might find it changed.
        if let (Some(id), Some(names)) = (&undo.project, &undo.names_left)
            && Names::of(&self.load_record::<Project>(id)?.mapping) != *names
        {
            return Err(VaultError::ChangedSinceMove);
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
    /// still `members`, the ones the user was asked about: compared under
    /// the write lock, so a Document filed in meanwhile is never deleted
    /// unasked. `Ok(false)` when they differ, and nothing is changed.
    pub fn delete_project_with(
        &self,
        id: &str,
        documents: ProjectDocuments,
        members: &[String],
    ) -> Result<bool, VaultError> {
        self.delete_project_of(id, documents, Some(members))
    }

    fn delete_project_of(
        &self,
        id: &str,
        documents: ProjectDocuments,
        members: Option<&[String]>,
    ) -> Result<bool, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        self.load_record::<Project>(id)?;
        self.refresh()?;
        let unopened: Vec<String> =
            (self.state().manifest.documents.damaged.keys().cloned()).collect();
        for document in unopened {
            match self.load_record::<Document>(&document) {
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                _ => continue,
            }
        }
        if let Some(members) = members {
            let mut now: Vec<String> = (self.documents_in(Some(id)).into_iter())
                .map(|summary| summary.id)
                .collect();
            let mut asked = members.to_vec();
            now.sort();
            asked.sort();
            if now != asked {
                return Ok(false);
            }
        }
        // Its AI activity first: a failure there leaves the Project whole.
        self.delete_activity_locked(&lock, id)?;
        for document in self.documents_in(Some(id)) {
            match documents {
                ProjectDocuments::MoveToUnfiled => {
                    let target = Target::Unfiled(Mapping::default());
                    self.move_locked(&lock, &document.id, target, &[])?;
                }
                ProjectDocuments::Delete => self.delete_document_locked(&lock, &document.id)?,
            }
        }
        // Its own replies go with its mapping; its Documents' follow them.
        self.delete_replies_of(&lock, &ReplyOwner::Project(id.to_string()))?;
        self.check_alive()?;
        super::remove_sealed(&crate::manifest::project_path(&self.root, id))?;
        self.forget_deleted::<Project>(id)?;
        Ok(true)
    }

    fn move_locked(
        &self,
        lock: &WriteLock<'_>,
        document: &str,
        target: Target<'_>,
        take_back: &[String],
    ) -> Result<Moved, VaultError> {
        if !is_id(document) {
            return Err(VaultError::InvalidId);
        }
        let stored: Document = self.load_record(document)?;
        self.next_revision(&stored)?;
        let from: Option<Project> = match &stored.project {
            Some(id) => match self.load_record(id) {
                Err(VaultError::NotFound { .. }) => None,
                loaded => Some(loaded?),
            },
            None => None,
        };
        let (live_aliases, live_given) = match &target {
            Target::Project(_, Some(live)) => (live.aliases(), live.given()),
            _ => (Vec::new(), Vec::new()),
        };
        let (to, made) = match target {
            Target::Project(id, _) if stored.project.as_deref() == Some(id) => {
                return Err(VaultError::AlreadyThere);
            }
            Target::Project(id, _) => (Landing::Project(self.load_record(id)?), None),
            Target::New(new, setup) => {
                let project = self.create_project_locked(lock, new, setup)?;
                (Landing::Project(project.clone()), Some(project.id))
            }
            Target::Unfiled(_) if stored.project.is_none() => return Err(VaultError::AlreadyThere),
            Target::Unfiled(mapping) => (Landing::Unfiled(mapping), None),
        };
        let live = (live_aliases.as_slice(), live_given.as_slice());
        let moved = self.move_into(lock, &stored, from, &to, take_back, live);
        if moved.is_err()
            && self.check_alive().is_ok()
            && let Some(made) = made
        {
            let _ = super::remove_sealed(&crate::manifest::project_path(&self.root, &made));
            let _ = self.forget_deleted::<Project>(&made);
        }
        moved
    }

    /// The move's writes, each putting the earlier ones back when it fails.
    fn move_into(
        &self,
        lock: &WriteLock<'_>,
        stored: &Document,
        from: Option<Project>,
        to: &Landing,
        take_back: &[String],
        live: (&[String], &[(Category, u64)]),
    ) -> Result<Moved, VaultError> {
        let from_mapping = from.as_ref().map_or(&stored.mapping, |p| &p.mapping);
        let still_finding = still_finding(stored).map_err(VaultError::Names)?;
        // Every name its replies are bound to: a wording one of them shares
        // with a name of its text is no one name's on the moving side
        // (round 3, finding 5).
        let replying: Vec<ExportedIdentity> =
            (self.reply_identities(&stored.id, from_mapping, &[])?)
                .iter()
                .filter_map(|identity| identity.exported())
                .collect();
        // A move never links two names the place it joins holds (#1527
        // Decision 21): a merged group whose names two groups there hold
        // came apart in `realias`. One that arrives whole brings its records
        // with their links; the names of one joining a group there arrive
        // as records linked into it (`linked`).
        let Realiased {
            text,
            exported,
            review,
            apart,
            linked,
            strays,
            mut renamed,
        } = realias(stored, from_mapping, to.mapping(), live, &replying)
            .map_err(VaultError::Names)?;
        // Each link `from` holds, by the ids the names arrive under: one
        // `to` knows was given a new id in `realias` (#1527 Decision 28).
        let now = |id: String| match renamed.iter().find(|(old, _)| *old == id) {
            Some((_, new)) => new.clone(),
            None => id,
        };
        let unknown = |id: &str| matches!(to.mapping().standing(id), Standing::Unknown);
        let mut links: Vec<(ExportedIdentity, String)> = (from_mapping.links().into_iter())
            .filter_map(|(mut own, into)| {
                own.id = now(std::mem::take(&mut own.id));
                // A name `to` holds stays as it is held there.
                if !unknown(&own.id) {
                    return None;
                }
                let group =
                    (exported.iter()).find(|e| e.absorbed.contains(&own.id) && unknown(&e.id))?;
                // A root `to` knows arrives under a new id (#1569): its
                // names link into that, never into the one `to` keeps
                // (review of #1576, finding 2).
                let into = now(into);
                let into = match unknown(&into) {
                    true => into,
                    false => group.id.clone(),
                };
                Some((own, into))
            })
            .collect();
        // What the document brings, with each name's wordings as `from`
        // knows them: none of them is a holder for a reply-only name.
        let brought: Vec<ExportedIdentity> = (exported.iter().cloned())
            .chain(exported.iter().filter_map(|e| {
                let root = (std::iter::once(&e.id).chain(&e.absorbed))
                    .find_map(|id| from_mapping.bound(id))?;
                from_mapping.export_of(&root.id)
            }))
            .collect();
        // Its replies follow it, so the names they are bound to come along
        // even where its text no longer uses them.
        let ids: Vec<Vec<String>> = (exported.iter())
            .map(|e| {
                std::iter::once(e.id.clone())
                    .chain(e.absorbed.iter().cloned())
                    .collect()
            })
            .collect();
        let bound = self.reply_identities(&stored.id, from_mapping, &ids)?;
        let mut added = Vec::new();
        let mut gather = |before: &Mapping, after: &Mapping| {
            added = (after.identities.iter())
                .filter(|i| before.identity(&i.id).is_none())
                .map(|i| i.id.clone())
                .collect();
        };
        // The reply-only names that came in by another id than a forgotten
        // one their replies are bound to (#1527 Decision 28).
        let mut adopted = Vec::new();
        let (joined, local) = match to {
            Landing::Project(project) => {
                let joined = self.update_locked::<Project>(lock, &project.id, |joined| {
                    let before = joined.mapping.clone();
                    // The forgotten aliases its text shows first, so no
                    // name the move adds takes one (#1550).
                    joined.mapping.reserve_strays(&strays);
                    links.extend(joined.mapping.arriving(&linked, live.0));
                    joined.mapping.fold_document(&exported, &links, None);
                    adopted = joined.mapping.adopt(&bound, &before, &brought, live.0);
                    gather(&before, &joined.mapping);
                })?;
                (Some(joined), Mapping::default())
            }
            Landing::Unfiled(mapping) => {
                let mut local = mapping.clone();
                local.reserve_strays(&strays);
                links.extend(local.arriving(&linked, live.0));
                local.fold_document(&exported, &links, None);
                adopted = local.adopt(&bound, mapping, &brought, live.0);
                gather(mapping, &local);
                (None, local)
            }
        };
        // The Project joined as it was, to put back when a later step fails.
        let before = match to {
            Landing::Project(project) => Some(project),
            Landing::Unfiled(_) => None,
        };
        let mut moved = stored.clone();
        moved.markdown = text;
        moved.mapping = local;
        moved.project = joined.as_ref().map(|p| p.id.clone());
        // Readiness was of the text in the mapping it left.
        moved.ready_fingerprint = None;
        // And the user's check below the floor was of that text.
        moved.names_checked_by_hand = false;
        // Without that review its names are not looked for yet.
        moved.scanned &= !still_finding;
        // Its review comes along, renumbered with its text: Keeps, Not a
        // name and the wording of each occurrence stay. One still finding
        // its names comes too (#1527 Decision 17: its Keeps survive), and
        // the next open scans again; one that no longer fits is cleared.
        moved.review = review;
        // Its counts were of the names where it was.
        moved.counts = None;
        // Its text is still to be made, though the move writes it.
        moved.unconverted = stored.pending_conversion();
        // Its replies follow its names to the ids they arrive under.
        renamed.extend(adopted);
        let rebound = match self.rebind_replies(lock, &stored.id, &renamed) {
            Ok(rebound) => rebound,
            Err(error) => {
                if let Some(before) = before {
                    let _ = self.put_back(lock, before);
                }
                return Err(error);
            }
        };
        let moved = match self.place_document(lock, moved) {
            Ok(moved) => moved,
            Err(error) => {
                self.put_back_replies(lock, &rebound);
                if let Some(before) = before {
                    let _ = self.put_back(lock, before);
                }
                return Err(error);
            }
        };
        let left = match from {
            Some(from) => match self.drop_unused(lock, &from, &stored.id, take_back) {
                Ok(left) => Some(left),
                Err(error) => {
                    self.put_back_replies(lock, &rebound);
                    let _ = self.place_document(lock, stored.clone());
                    if let Some(before) = before {
                        let _ = self.put_back(lock, before);
                    }
                    return Err(error);
                }
            },
            None => None,
        };
        Ok(Moved {
            undo: MoveUndo {
                document: stored.id.clone(),
                project: stored.project.clone(),
                mapping: stored.mapping.clone(),
                added,
                went: moved.project.clone(),
                names_went: Names::of(joined.as_ref().map_or(&moved.mapping, |p| &p.mapping)),
                names_left: left.as_ref().map(|p| Names::of(&p.mapping)),
            },
            document: moved,
            project: joined,
            left,
            apart,
        })
    }

    /// Save `document` over its file as the next revision, with the Project
    /// and mapping it carries: only a move changes those.
    fn place_document(
        &self,
        lock: &WriteLock<'_>,
        mut document: Document,
    ) -> Result<Document, VaultError> {
        let stored: Document = self.load_record(&document.id)?;
        let project = document.project.take();
        let mapping = std::mem::take(&mut document.mapping);
        crate::manifest::Record::settle(
            &mut document,
            &stored,
            self.next_revision(&stored)?,
            now(),
        );
        document.project = project;
        document.mapping = mapping;
        self.write_record(lock, &document)?;
        Ok(document)
    }

    /// Bind `document`'s replies by the ids its names arrive under where
    /// they go (`renamed`, #1527 Decision 28), so each restores the name it
    /// meant. Returns the replies as they were, for a later step's failure.
    fn rebind_replies(
        &self,
        lock: &WriteLock<'_>,
        document: &str,
        renamed: &[(String, String)],
    ) -> Result<Vec<Reply>, VaultError> {
        let mut before = Vec::new();
        if renamed.is_empty() {
            return Ok(before);
        }
        // Every reply is read before any is written, so a read that fails
        // leaves them all as they were (review of #1587's redo, round 2).
        let (replies, _) = self.current_replies()?;
        let mut read = Vec::new();
        for summary in replies {
            if !matches!(&summary.owner, ReplyOwner::Document(id) if id == document) {
                continue;
            }
            match self.load_record::<Reply>(&summary.id) {
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                Err(_) => continue,
                Ok(reply) => read.push(reply),
            }
        }
        for mut reply in read {
            let was = reply.clone();
            for binding in &mut reply.bindings {
                if let Some((_, new)) = renamed.iter().find(|(old, _)| *old == binding.identity) {
                    binding.identity = new.clone();
                }
            }
            if reply != was {
                if let Err(error) = self.write_reply(lock, &reply) {
                    self.put_back_replies(lock, &before);
                    return Err(error);
                }
                before.push(was);
            }
        }
        Ok(before)
    }

    /// Write `replies` back as they were: a later step of a move failed.
    fn put_back_replies(&self, lock: &WriteLock<'_>, replies: &[Reply]) {
        for reply in replies {
            let _ = self.write_reply(lock, reply);
        }
    }

    /// Save `before` over its Project as stored now: a later step failed.
    fn put_back(&self, lock: &WriteLock<'_>, before: &Project) -> Result<Project, VaultError> {
        self.update_locked::<Project>(lock, &before.id, |project| {
            *project = before.clone();
        })
    }

    /// Take out of `project` the identities named by `ids` (a move added
    /// them) that nothing there uses: no other Document's text holds their
    /// alias and no reply restoring there is bound to them. A Document or
    /// reply that cannot be read counts as using them, and so does one that
    /// does not open, as it may be the Project's. The Project as stored
    /// after.
    fn drop_unused(
        &self,
        lock: &WriteLock<'_>,
        project: &Project,
        leaving: &str,
        ids: &[String],
    ) -> Result<Project, VaultError> {
        let candidates: Vec<(String, ExportedIdentity)> = (project.mapping.identities.iter())
            .filter(|i| ids.contains(&i.id))
            .filter_map(|i| Some((i.id.clone(), project.mapping.export_of(&i.id)?)))
            .collect();
        if candidates.is_empty() {
            return Ok(project.clone());
        }
        let map = RestoreMap::new(candidates.iter().map(|(_, e)| e.clone()).collect());
        let mut used = vec![false; candidates.len()];
        self.refresh()?;
        if !self.state().manifest.documents.damaged.is_empty() {
            return Ok(project.clone());
        }
        let members: Vec<String> = (self.documents_in(Some(&project.id)).into_iter())
            .map(|summary| summary.id)
            .filter(|id| id != leaving)
            .collect();
        for member in &members {
            let Ok(document) = self.load_record::<Document>(member) else {
                return Ok(project.clone());
            };
            for token in map.tokens(&document.markdown) {
                if let Some(index) = token.identity {
                    used[index] = true;
                }
            }
        }
        // A reply that restores here and is bound to one uses it too; one
        // that does not open, or cannot be read, may be such a reply.
        let (replies, unopened) = self.current_replies()?;
        if unopened {
            return Ok(project.clone());
        }
        for summary in replies {
            let restores_here = match &summary.owner {
                ReplyOwner::Project(id) => *id == project.id,
                ReplyOwner::Document(id) => members.contains(id),
            };
            if !restores_here {
                continue;
            }
            let Ok(reply) = self.load_record::<Reply>(&summary.id) else {
                return Ok(project.clone());
            };
            for binding in &reply.bindings {
                let Some(identity) = project.mapping.bound(&binding.identity) else {
                    continue;
                };
                if let Some(at) = candidates.iter().position(|(id, _)| *id == identity.id) {
                    used[at] = true;
                }
            }
        }
        let unused: Vec<&str> = (candidates.iter().zip(&used))
            .filter(|(_, used)| !**used)
            .map(|((id, _), _)| id.as_str())
            .collect();
        if unused.is_empty() {
            return Ok(project.clone());
        }
        self.update_locked::<Project>(lock, &project.id, |project| {
            // The numbers they held stay given, in the same write: none is
            // given again, after a restart too.
            let given = project.mapping.high_water();
            (project.mapping.identities).retain(|i| !unused.contains(&i.id.as_str()));
            project.mapping.keep_given(&given);
        })
    }
}

/// Whether `document`'s saved review was still finding its names again in a
/// changed text when it was saved: it may know names no mapping has, and the
/// move clears it (#1513). An error while it can't be read.
fn still_finding(document: &Document) -> Result<bool, String> {
    let Some(saved) = (document.review.as_ref()).filter(|review| review.awaits_discovery()) else {
        return Ok(false);
    };
    match Review::restore(saved.clone(), &document.markdown, 0) {
        Err(error @ RestoreError::Newer(_)) => Err(error.to_string()),
        _ => Ok(true),
    }
}

/// What [`realias`] makes of a moving Document.
struct Realiased {
    text: String,
    exported: Vec<ExportedIdentity>,
    review: Option<SavedReview>,
    /// Whether a merged group came apart (two or more groups there held
    /// its names).
    apart: bool,
    /// Each name not held where it goes, of a group whose other names one
    /// group there holds: its own record, and the id of that group, which
    /// it arrives linked into (#1527 Decision 21).
    linked: Vec<(ExportedIdentity, String)>,
    /// Forgotten names' aliases its text shows, each as it reads now, to
    /// stay reserved where it goes (#1550): records with no wordings.
    strays: Vec<Identity>,
    /// Each id the destination knows (forgotten there) and the new one the
    /// name arrives under in its place (#1527 Decision 28): a link `from`
    /// holds by the old one is made by the new.
    renamed: Vec<(String, String)>,
}

/// The aliases of names `from` forgot that `text` still shows (a Forget
/// leaves its alias in the text, #1527 Decision 16): what keeps each from
/// naming another where the text goes, in `to` with `live` and `given`
/// (as [`realias`] reads them) and the aliases `taken` there. Read only as
/// written, never in a looser form. One `to` forgot under the same id takes
/// the alias it has there; one `to` reads as no one, and has not given,
/// stays; one `to` reads as another name, or may have given, and a custom
/// one that reads as a generated alias, is rewritten to one `to` never
/// gave. The edits to the text, and the records that keep each reserved in
/// `to`.
fn stray_aliases(
    text: &str,
    from: &Mapping,
    to: &Mapping,
    live: &[String],
    given: &[(Category, u64)],
    taken: &HashSet<String>,
    own: (&[String], &[std::ops::Range<usize>]),
) -> (Vec<(std::ops::Range<usize>, String)>, Vec<Identity>) {
    let gone: Vec<(&Identity, &String)> = (from.identities.iter())
        .filter(|i| from.is_forgotten(i))
        .flat_map(|i| {
            std::iter::once(&i.alias)
                .chain(&i.previous)
                .map(move |a| (i, a))
        })
        .collect();
    if gone.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let category = |token: &str| {
        (Category::ALL.into_iter())
            .find(|c| c.token() == token)
            .unwrap_or(Category::Person)
    };
    // A map of aliases alone, each read as a restore reads it.
    let reader = |aliases: Vec<(String, Category, bool)>| {
        RestoreMap::new(
            (aliases.into_iter())
                .map(|(alias, category, custom)| ExportedIdentity {
                    id: String::new(),
                    absorbed: Vec::new(),
                    originals: vec![Arc::from(alias.as_str())],
                    alias,
                    previous: Vec::new(),
                    category,
                    custom,
                })
                .collect(),
        )
    };
    // The entry of `map` that reads all of `written`, if one does.
    let reads = |map: &RestoreMap, written: &str| {
        (map.tokens(written).into_iter())
            .find(|token| token.range == (0..written.len()))
            .and_then(|token| token.identity)
    };
    // Read with the live names' aliases, of `from` and of the document
    // (`own`), so a forgotten alias inside a live one ("WITNESS" in
    // "KEY-WITNESS") is the live one's text (review of #1576, finding 3).
    let live_here: Vec<(String, Category, bool)> = (from.identities.iter())
        .filter(|i| !from.is_forgotten(i))
        .flat_map(|i| {
            let c = category(&i.category);
            std::iter::once((i.alias.clone(), c, i.custom))
                .chain(i.previous.iter().map(move |a| (a.clone(), c, false)))
        })
        .chain(own.0.iter().map(|a| {
            let parsed = mdoc_pii::restore::parse_alias(a);
            (
                a.clone(),
                parsed.map_or(Category::Person, |(c, _)| c),
                parsed.is_none(),
            )
        }))
        .collect();
    let map = reader(
        (gone.iter())
            .map(|(i, a)| {
                (
                    (*a).clone(),
                    category(&i.category),
                    i.custom && **a == i.alias,
                )
            })
            .chain(live_here)
            .collect(),
    );
    // Each stray alias as written, and where.
    let mut strays: Vec<(&Identity, &String, Vec<std::ops::Range<usize>>)> = Vec::new();
    for token in map.tokens(text) {
        let Some((identity, alias)) = token.identity.and_then(|at| gone.get(at).copied()) else {
            continue;
        };
        if text[token.range.clone()] != **alias
            || (own.1.iter()).any(|r| r.start < token.range.end && token.range.start < r.end)
        {
            continue;
        }
        match strays.iter_mut().find(|(_, a, _)| *a == alias) {
            Some((_, _, ranges)) => ranges.push(token.range),
            None => strays.push((identity, alias, vec![token.range])),
        }
    }
    // What `to` reads each alias as: its names' aliases, then those its
    // open members hold unsaved.
    let held: Vec<(Option<&Identity>, String, Category, bool)> = (to.identities.iter())
        .flat_map(|i| {
            let current = (Some(i), i.alias.clone(), category(&i.category), i.custom);
            let earlier = (i.previous.iter())
                .map(move |a| (Some(i), a.clone(), category(&i.category), false));
            std::iter::once(current).chain(earlier)
        })
        .chain(live.iter().map(|a| {
            let c = mdoc_pii::restore::parse_alias(a).map_or(Category::Person, |(c, _)| c);
            (
                None,
                a.clone(),
                c,
                mdoc_pii::restore::parse_alias(a).is_none(),
            )
        }))
        .collect();
    let destination = reader(
        held.iter()
            .map(|(_, a, c, custom)| (a.clone(), *c, *custom))
            .collect(),
    );
    let forgotten = |i: &Identity| to.is_forgotten(i);
    // Only the names `to` restores: one of them reading any part of an
    // alias is a clash, whatever a forgotten one reads it as (review of
    // #1576, finding 4).
    let live_there: Vec<usize> = (0..held.len())
        .filter(|at| !held[*at].0.is_some_and(forgotten))
        .collect();
    let restoring = reader(
        (live_there.iter())
            .map(|at| {
                let (_, a, c, custom) = &held[*at];
                (a.clone(), *c, *custom)
            })
            .collect(),
    );
    let clashes = |written: &str| (restoring.tokens(written).iter()).any(|t| t.identity.is_some());
    let highest = |category: Category| {
        (given.iter())
            .filter(|(c, _)| *c == category)
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(0)
    };
    // Whether `written`, a custom alias, may read as a generated one
    // ("PERSON-1", "Person 1"): such a one is always rewritten.
    let generated_look = |written: &str| {
        let mut canonical: String = (written.trim().chars())
            .map(|ch| {
                if ch.is_ascii_alphanumeric() {
                    ch.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect();
        if let Some(at) = canonical.find(|ch: char| ch.is_ascii_digit())
            && at > 0
            && !canonical[..at].ends_with('_')
        {
            canonical.insert(at, '_');
        }
        mdoc_pii::restore::parse_alias(&canonical).is_some()
    };
    // Whether `written` reads as a generated alias other than as written:
    // in a looser form ("PERSON-1", "PERSON_01"), or holding one
    // ("MR-PERSON_1"). Such a one is always rewritten (review of #1576,
    // finding 4).
    let bare = RestoreMap::new(Vec::new());
    let loose = |written: &str| match mdoc_pii::restore::parse_alias(written) {
        Some((c, n)) => written != format!("{}_{n}", c.token()),
        None => generated_look(written) || !bare.tokens(written).is_empty(),
    };
    // The aliases strays take as those `to` forgot under the same id: no
    // other stray takes one.
    let by_id: HashSet<String> = (strays.iter())
        .filter_map(|(identity, _, _)| to.identity(&identity.id).filter(|i| forgotten(i)))
        .map(|there| there.alias.clone())
        .collect();
    // First what stays, so no replacement takes an alias that stays.
    enum Fate {
        /// The alias `to` has for the same forgotten name.
        Same(String),
        Stays,
        Rewritten,
    }
    let fates: Vec<Fate> = (strays.iter())
        .map(|(identity, alias, _)| {
            if let Some(there) = to.identity(&identity.id).filter(|i| forgotten(i)) {
                return Fate::Same(there.alias.clone());
            }
            if clashes(alias) || loose(alias) {
                return Fate::Rewritten;
            }
            match reads(&destination, alias).map(|at| held[at].0) {
                Some(Some(holder))
                    if forgotten(holder) && holder.names(alias) && !by_id.contains(*alias) =>
                {
                    Fate::Same((*alias).clone())
                }
                Some(_) => Fate::Rewritten,
                None => match mdoc_pii::restore::parse_alias(alias) {
                    Some((c, n)) if n <= highest(c) => Fate::Rewritten,
                    _ => Fate::Stays,
                },
            }
        })
        .collect();
    let mut blocked: HashSet<String> = taken.clone();
    for ((_, alias, _), fate) in strays.iter().zip(&fates) {
        match fate {
            Fate::Same(now) => {
                blocked.insert(now.clone());
            }
            Fate::Stays => {
                blocked.insert((*alias).clone());
            }
            Fate::Rewritten => {}
        }
    }
    let mut edits = Vec::new();
    let mut records: Vec<Identity> = Vec::new();
    for ((identity, alias, ranges), fate) in strays.iter().zip(&fates) {
        let now = match fate {
            Fate::Same(now) => now.clone(),
            Fate::Stays => (*alias).clone(),
            Fate::Rewritten => {
                let c = category(&identity.category);
                let now = (highest(c) + 1..)
                    .map(|n| format!("{}_{n}", c.token()))
                    .find(|a| {
                        !blocked.contains(a)
                            && reads(&destination, a).is_none()
                            && !clashes(a)
                            && !to.identities.iter().any(|i| i.names(a))
                    })
                    .expect("a free number");
                blocked.insert(now.clone());
                now
            }
        };
        if !matches!(fate, Fate::Same(_)) {
            // Its id where `to` has none of it, else a new one.
            let free = matches!(to.standing(&identity.id), Standing::Unknown)
                && !records.iter().any(|r| r.id == identity.id);
            records.push(Identity {
                id: if free {
                    identity.id.clone()
                } else {
                    crate::mapping::identity_id()
                },
                alias: now.clone(),
                previous: Vec::new(),
                category: identity.category.clone(),
                custom: identity.custom && matches!(fate, Fate::Stays) && **alias == identity.alias,
                originals: Vec::new(),
                not_a_name_by: None,
                folded: Vec::new(),
                merged_into: None,
            });
        }
        if now != **alias {
            edits.extend(ranges.iter().map(|range| (range.clone(), now.clone())));
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    (edits, records)
}

/// A Document's text, the identities it brings and its review, moving from
/// mapping `from` into `to`: opened in `from` as it would reopen there, its
/// saved review where that still fits its text, its Not a name wordings
/// `from` keeps for others left off. Then joined to `to`
/// (`plan_join_past`): names `to` knows by id, or by a wording only one of them
/// holds, take its aliases and ids, clashing aliases its next free
/// numbers, and the text and review are rewritten with them. The
/// identities carry no earlier aliases: those name `from`'s history, which
/// can mean other people in `to`. Each keeps its id, and the ids folded
/// into it come as absorbed.
fn realias(
    document: &Document,
    from: &Mapping,
    to: &Mapping,
    (live, live_given): (&[String], &[(Category, u64)]),
    replying: &[ExportedIdentity],
) -> Result<Realiased, String> {
    let text = document.markdown.as_str();
    // Retired aliases, those its open members hold unsaved, and every
    // number given there, gaps included, compared as numbers: an alias the
    // document brings may keep none of them.
    let mut reserved = to.reserved_aliases();
    reserved.extend(live.iter().cloned());
    let mut given = to.high_water();
    for &(category, number) in live_given {
        match given.iter_mut().find(|(c, _)| *c == category) {
            Some((_, kept)) => *kept = (*kept).max(number),
            None => given.push((category, number)),
        }
    }
    let saved = (document.review.clone()).and_then(|saved| Review::restore(saved, text, 0).ok());
    let kept = saved.is_some();
    let mut review = saved.unwrap_or_default();
    review.reserve_aliases(&from.reserved_aliases());
    // A move adds names to `to`; it never links two names `to` holds or
    // changes one (#1527 Decision 21). The group `to` shows a name in: the one of its
    // id, else the one group alone holding a wording of its own. Records
    // linked into one group are that one holder of their wordings. Every id
    // the document brings is read once against `to` (#1527 Decision 28):
    // live there, forgotten there, or unknown. A forgotten id, of a group or
    // of a name inside one that still shows, holds no name: its wordings may
    // be another's there now (seeds 882 and 1894), and the name arrives
    // under a new id.
    let to_groups = to.exported();
    let forgotten = |key: &str| matches!(to.standing(key), Standing::Forgotten);
    // The groups of `to` as a move reads them: no forgotten id among the
    // ids merged into each, so no step (the merges `to` holds, the join, a
    // seed) gives a name to a group by one (review of #1587, finding 2).
    let to_live = || {
        let mut groups = to.exported();
        for group in &mut groups {
            group.absorbed.retain(|key| !forgotten(key));
        }
        groups
    };
    let held_in = |key: &str, own: &[Arc<str>]| {
        let live = match to.standing(key) {
            Standing::Live(root) => Some(root.id.clone()),
            Standing::Forgotten | Standing::Unknown => None,
        };
        (live.filter(|root| to_groups.iter().any(|group| group.id == *root)))
            .or_else(|| sole_holder(&to_groups, own).map(|at| to_groups[at].id.clone()))
    };
    // A name `to` holds in several groups, by its wordings (one wording on
    // two records, #1568): held there, apart, so no group of `to` is its one
    // holder. A merged group with such a name comes apart: linking it into
    // one group, or bringing it merged, would leave it merged and apart
    // there (#1551).
    let several_in = |key: &str, own: &[Arc<str>]| {
        if held_in(key, own).is_some() {
            return false;
        }
        let groups = (to_groups.iter())
            .filter(|group| (group.originals.iter()).any(|o| own.contains(o)))
            .count();
        groups > 1
    };
    // A record of this review's own wordings but those of `but`.
    let own_of = |review: &Review, record: u64, but: &[Arc<str>]| -> Vec<Arc<str>> {
        (review.variants().iter())
            .filter(|v| v.identity == record && !but.contains(&v.original))
            .map(|v| v.original.clone())
            .collect()
    };
    // Where `to` holds a record of this review, by its own wordings but
    // those of `but`.
    let place = |review: &Review, record: u64, but: &[Arc<str>]| {
        held_in(&review.identity(record)?.key, &own_of(review, record, but))
    };
    let several = |review: &Review, record: u64, but: &[Arc<str>]| {
        (review.identity(record)).is_some_and(|i| several_in(&i.key, &own_of(review, record, but)))
    };
    // The groups of `to` holding names of a merged group (#1527 Decision
    // 21). It comes apart once two or more groups there hold its names; with
    // one, the names it does not hold arrive linked into that one.
    let holders = |places: &[Option<String>]| {
        let mut held: Vec<&String> = places.iter().flatten().collect();
        held.sort();
        held.dedup();
        held.len()
    };
    let comes_apart = |places: &[Option<String>]| holders(places) > 1;
    let mut apart = false;
    let from_exported = from.exported();
    if kept {
        // As it would reopen in `from`: what `from` forgot since it was
        // saved goes, the names and wordings it learned are proposed, and
        // an alias of `from` pasted as text means whom it means there.
        for key in from.forgotten_ids() {
            review.forget_project_identity(&key);
        }
        let missing: Vec<_> = (from_exported.iter())
            .filter_map(|name| {
                if review.identity_by_key(&name.id).is_none() {
                    return Some(name.clone());
                }
                let mut name = name.clone();
                (name.originals).retain(|o| !review.variants().iter().any(|v| v.original == *o));
                (!name.originals.is_empty()).then_some(name)
            })
            .collect();
        review.seed(&missing, text);
        let (bound, ids): (Vec<_>, Vec<_>) = (from_exported.iter())
            .filter_map(|name| Some((name.clone(), review.identity_by_key(&name.id)?)))
            .unzip();
        review.relink(text, &bound, &ids, 0);
    } else {
        // Nothing better is known: each token relinks to its primary wording.
        review.refresh(text);
        let seeded = review.seed(&from_exported, text);
        review.relink(text, &from_exported, &seeded, 0);
    }
    // A merge `from` made since the save (a link, #1527 Decision 15) is
    // followed here first: the merged name's occurrences go with the name
    // it went into.
    let mut merges: Vec<(u64, u64)> = Vec::new();
    // Each id `to` knows that a name arrives under a new one in place of.
    let mut renamed: Vec<(String, String)> = Vec::new();
    if kept {
        for (local, own) in review.export_identities_with_ids() {
            let into = (from.identity(&own.id))
                .and_then(|_| from.bound(&own.id))
                .filter(|root| root.id != own.id)
                .and_then(|root| review.identity_by_key(&root.id));
            let pair = |into: u64| [place(&review, local, &[]), place(&review, into, &[])];
            let held_apart = |into: u64| {
                comes_apart(&pair(into))
                    || several(&review, local, &[])
                    || several(&review, into, &[])
            };
            if let Some(into) = into.filter(|into| *into != local && !held_apart(*into)) {
                review.follow_merge(local, into)?;
                merges.push((local, into));
            }
        }
    }
    // A name `to` holds in another group than the one it is in here goes
    // there: what the Project holds wins (review of the last step of
    // #1542, findings 1 and 3).
    let mut moved = Vec::new();
    for root in to_live() {
        let Some(local) = review.identity_by_key(&root.id) else {
            continue;
        };
        for key in &root.absorbed {
            if !review.absorbed_keys(local).contains(key)
                && let Some(move_out) = review.move_merged(key, local)
            {
                moved.push(move_out);
            }
        }
    }
    // A group with names two groups of `to` hold comes apart: each name
    // goes its own way, one held there to its match, one not as a new name
    // (seeds 672 and 453). With names one group there holds, the others
    // arrive as new records linked into it, and the group shows its alias
    // (#1527 Decision 21): that group's records stay as they are.
    let mut linked: Vec<(ExportedIdentity, String)> = Vec::new();
    for (local, group) in review.export_identities_with_ids() {
        // Each merged name: its record here, or, for a group taken in whole
        // (seeded after the merge), its record in `from`.
        let records: Vec<(&String, Option<u64>, Option<ExportedIdentity>)> =
            (group.absorbed.iter())
                .map(
                    |key| match review.identity_by_key(key).filter(|r| *r != local) {
                        Some(record) => (key, Some(record), None),
                        None => (key, None, from.identity(key).and_then(|i| i.exported())),
                    },
                )
                .filter(|(_, record, own)| record.is_some() || own.is_some())
                .collect();
        if records.is_empty() {
            continue;
        }
        // A name merged into another of the group first: each split then
        // takes that record's own wordings, and its occurrences follow it
        // (property test seed 684).
        let mut records = records;
        let depth = |key: &str| {
            (records.iter())
                .filter_map(|(_, record, _)| *record)
                .filter(|record| review.absorbed_keys(*record).iter().any(|k| k == key))
                .count()
        };
        let depths: Vec<usize> = records.iter().map(|(key, ..)| depth(key)).collect();
        let mut order: Vec<usize> = (0..records.len()).collect();
        order.sort_by_key(|at| std::cmp::Reverse(depths[*at]));
        records = order.into_iter().map(|at| records[at].clone()).collect();
        let whole: Vec<Arc<str>> = (records.iter())
            .flat_map(|(_, _, own)| own.iter().flat_map(|o| o.originals.clone()))
            .collect();
        let mut places = vec![place(&review, local, &whole)];
        places.extend(
            records
                .iter()
                .map(|(key, record, own)| match (record, own) {
                    (Some(record), _) => place(&review, *record, &[]),
                    (None, Some(own)) => held_in(key, &own.originals),
                    (None, None) => None,
                }),
        );
        let held_apart = several(&review, local, &whole)
            || records
                .iter()
                .any(|(key, record, own)| match (record, own) {
                    (Some(record), _) => several(&review, *record, &[]),
                    (None, Some(own)) => several_in(key, &own.originals),
                    (None, None) => false,
                });
        if holders(&places) == 1 && !held_apart {
            let Some(target) = places.iter().flatten().next().cloned() else {
                continue;
            };
            // Each name not held there, with its own wordings only: a held
            // record never takes another name's.
            let newcomer = |key: &str, record: u64, but: &[Arc<str>]| {
                let identity = review.identity(record)?;
                let originals: Vec<Arc<str>> = (review.variants().iter())
                    .filter(|v| {
                        v.identity == record
                            && review.variant_identity(v.id) == Some(local)
                            && !but.contains(&v.original)
                    })
                    .map(|v| v.original.clone())
                    .collect();
                (!originals.is_empty()).then(|| ExportedIdentity {
                    id: key.to_string(),
                    absorbed: Vec::new(),
                    alias: identity.alias.clone(),
                    previous: Vec::new(),
                    category: identity.category,
                    custom: false,
                    originals,
                })
            };
            let own_root = (places[0].is_none())
                .then(|| review.identity(local).map(|i| i.key.clone()))
                .flatten()
                .and_then(|key| newcomer(&key, local, &whole));
            let mut arriving: Vec<(Option<u64>, ExportedIdentity)> = Vec::new();
            for ((key, record, own), place) in records.iter().zip(&places[1..]) {
                if place.is_some() {
                    continue;
                }
                match (record, own) {
                    (Some(record), _) => {
                        arriving
                            .extend(newcomer(key, *record, &[]).map(|own| (Some(*record), own)));
                    }
                    (None, Some(own)) => arriving.push((
                        None,
                        ExportedIdentity {
                            absorbed: Vec::new(),
                            previous: Vec::new(),
                            custom: false,
                            ..own.clone()
                        },
                    )),
                    (None, None) => {}
                }
            }
            // Its own name arriving too: the group takes the id of the one
            // there, so it joins that one. Where this review has that one
            // already, the group follows it into that one: one id is one
            // identity (#1551). One merged into this group comes out first
            // and stays that name (review of #1587, round 2, finding 2).
            if let Some(own) = own_root {
                match review
                    .identity_by_key(&target)
                    .filter(|there| *there != local)
                {
                    Some(there) => {
                        if review.absorbed_keys(local).contains(&target) {
                            moved.extend(review.split_merged(&target));
                        }
                        review.follow_merge(local, there)?;
                        merges.push((local, there));
                        arriving.push((Some(local), own));
                    }
                    None => {
                        review.rekey(local, &target)?;
                        arriving.push((None, own));
                    }
                }
            }
            for (record, mut own) in arriving {
                // An id `to` knows (forgotten there, by its own record or
                // one it was folded into) is no one's there now: the name
                // arrives under a new one (seed 882; review of #1587,
                // round 2, finding 1).
                if !matches!(to.standing(&own.id), Standing::Unknown) {
                    let new = crate::mapping::identity_id();
                    renamed.push((std::mem::replace(&mut own.id, new), own.id.clone()));
                    if let Some(record) = record {
                        review.rekey(record, &own.id)?;
                    }
                }
                linked.push((own, target.clone()));
            }
            continue;
        }
        if !comes_apart(&places) && !held_apart {
            continue;
        }
        for (key, record, own) in &records {
            let split = match (record, own) {
                (Some(_), _) => review.split_merged(key),
                (None, Some(own)) => review.split_wordings(own),
                (None, None) => None,
            };
            apart |= split.is_some();
            moved.extend(split);
        }
    }
    // A name matched by a wording only one group of `to` holds is the
    // record of that group holding it, and follows the group as a merged
    // name (seed 453). Where the group's target holds it too, it is the
    // target's.
    let mut records: Vec<(u64, String)> = Vec::new();
    // A name taken out of a group holds its wordings alone, though its
    // occurrences show the group's alias until the rewrite.
    let names_now = |review: &Review| {
        let mut names = review.export_identities_with_ids();
        for (from, held) in &moved {
            let theirs: Vec<Arc<str>> = (review.variants().iter())
                .filter(|v| review.variant_identity(v.id) == Some(*from))
                .map(|v| v.original.clone())
                .collect();
            for (_, name) in names.iter_mut().filter(|(id, _)| id == held) {
                name.originals.retain(|o| !theirs.contains(o));
            }
            // With no occurrence of its own yet, it counts all the same.
            if let Some(identity) = review.identity(*from)
                && !theirs.is_empty()
                && !names.iter().any(|(id, _)| id == from)
            {
                names.push((
                    *from,
                    ExportedIdentity {
                        id: identity.key.clone(),
                        absorbed: review.absorbed_keys(*from).to_vec(),
                        alias: identity.alias.clone(),
                        previous: Vec::new(),
                        category: identity.category,
                        custom: identity.custom_alias,
                        originals: theirs,
                    },
                ));
            }
        }
        names
    };
    let names = names_now(&review);
    for (local, name) in &names {
        let known = |key: &str| !matches!(to.standing(key), Standing::Unknown);
        if known(&name.id) || name.absorbed.iter().any(|k| known(k)) {
            continue;
        }
        let own: Vec<&Arc<str>> = (name.originals.iter())
            .filter(|o| !(names.iter()).any(|(other, d)| other != local && d.originals.contains(o)))
            .collect();
        let Some(group) = sole_holder(&to_groups, &own).map(|at| &to_groups[at]) else {
            continue;
        };
        let holders: Vec<&str> = (std::iter::once(&group.id).chain(&group.absorbed))
            .filter_map(|id| to.identity(id))
            .filter(|i| (i.originals.iter()).any(|o| own.iter().any(|w| w.as_ref() == o)))
            .map(|i| i.id.as_str())
            .collect();
        let record = match holders[..] {
            [one] => one,
            _ if holders.contains(&group.id.as_str()) => group.id.as_str(),
            _ => continue,
        };
        records.push((*local, record.to_string()));
    }
    // Two names here that one record there holds are one there: the first
    // takes its id, the others follow it.
    for (at, (local, key)) in records.iter().enumerate() {
        match records[..at].iter().find(|(_, k)| k == key) {
            Some((first, _)) => {
                review.follow_merge(*local, *first)?;
                merges.push((*local, *first));
            }
            None => review.rekey(*local, key)?,
        }
    }
    // A name whose id `to` forgot is no one's there now: it arrives under a
    // new id, as a linked one does (seed 882), so the Project takes it in
    // and restores the alias it shows (#1569; #1527 Decisions 21 and 28).
    // So does a name merged into one of its groups, so the link it arrives
    // with is made under its new id.
    for (local, name) in names_now(&review) {
        if forgotten(&name.id) {
            let new = crate::mapping::identity_id();
            review.rekey(local, &new)?;
            renamed.push((name.id.clone(), new));
        }
        for key in name.absorbed.iter().filter(|key| forgotten(key)) {
            if renamed.iter().any(|(old, _)| old == key) {
                continue;
            }
            // Its record here takes the new id; a group taken in whole has
            // none, and its link in `from` is made by the new id all the
            // same (review of #1587's redo, round 1, finding 2).
            let new = crate::mapping::identity_id();
            if let Some(record) = review.identity_by_key(key).filter(|r| *r != local) {
                review.rekey(record, &new)?;
            }
            renamed.push((key.clone(), new));
        }
    }
    review.leave_off(&from.not_names_of(&document.id));
    let mut document = names_now(&review);
    let own: Vec<u64> = document.iter().map(|(id, _)| *id).collect();
    // The names only its replies use count for whether a wording is one
    // name's here, and take nothing of the plan.
    let reply_only = (replying.iter())
        .filter(|e| !(document.iter()).any(|(_, d)| d.id == e.id || d.absorbed.contains(&e.id)))
        .cloned()
        .collect::<Vec<_>>();
    for (at, e) in reply_only.into_iter().enumerate() {
        let entry = ExportedIdentity {
            alias: String::new(),
            previous: Vec::new(),
            ..e
        };
        document.push((u64::MAX - at as u64, entry));
    }
    // Forgotten names' aliases the text still shows stay reserved where it
    // goes, rewritten where `to` gives them another name (#1550). None of
    // the document's names takes one.
    let taken: HashSet<String> = (reserved.iter().cloned())
        .chain(document.iter().map(|(_, d)| d.alias.clone()))
        .collect();
    let own_aliases: Vec<String> = (document.iter())
        .map(|(_, d)| d.alias.clone())
        .filter(|a| !a.is_empty())
        .collect();
    let applied: Vec<std::ops::Range<usize>> =
        (review.applied().iter()).map(|a| a.range.clone()).collect();
    let (stray_edits, strays) = stray_aliases(
        text,
        from,
        to,
        live,
        &given,
        &taken,
        (&own_aliases, &applied),
    );
    reserved.extend(strays.iter().map(|r| r.alias.clone()));
    reserved.extend(stray_edits.iter().map(|(_, now)| now.clone()));
    let mut plan = plan_join_past(&to_live(), &document, &reserved, &given, Linking::ByWording);
    plan.changes.retain(|c| own.contains(&c.0));
    plan.keys.retain(|k| own.contains(&k.0));
    plan.merges
        .retain(|(from, into)| own.contains(from) && own.contains(into));
    review.reserve_aliases(&reserved);
    for (from, into) in &plan.merges {
        review.follow_merge(*from, *into)?;
    }
    merges.extend(plan.merges.iter().copied());
    for (id, key) in &plan.keys {
        review.rekey(*id, key)?;
    }
    review.reassign_aliases(&plan.changes)?;
    // A name no mention uses here whose id `to` holds, and no name of the
    // plan has, takes the alias it has there: proposed again below, it
    // would carry its old one into the Project and rename the name held
    // there (#1551, property test seed 3853).
    let planned =
        |key: &str| (own.iter()).any(|local| review.identity(*local).is_some_and(|i| i.key == key));
    let idle: Vec<(u64, String, Category, bool)> = (to.exported().into_iter())
        .filter(|group| !planned(&group.id))
        .filter_map(|group| {
            let local = review.identity_by_key(&group.id)?;
            let identity = review.identity(local)?;
            (identity.key == group.id && identity.alias != group.alias)
                .then(|| (local, group.alias.clone(), group.category, group.custom))
        })
        .collect();
    if !idle.is_empty() {
        review.reassign_aliases(&idle)?;
    }
    // An earlier alias `to` gives another name is not this one's there
    // (property test seed 692).
    let held: Vec<(String, Vec<String>)> = (to.identities.iter())
        .flat_map(|i| {
            let ids: Vec<String> = i.ids().cloned().collect();
            (std::iter::once(&i.alias).chain(&i.previous)).map(move |a| (a.clone(), ids.clone()))
        })
        .collect();
    review.drop_retired_aliases_held(&held);
    // A name no mention uses here (a cancelled mark, one merged away) that
    // holds an alias `to` gives another takes one `to` never gave (property
    // test seed 819).
    review.set_numbering(std::sync::Arc::new(to.numbers(0)));
    review.renumber_idle_held(&held, &reserved);
    let mut corrections = review.alias_corrections(text)?;
    // A name `to` merged into another shows that one's alias, every
    // occurrence of it included.
    let (merged, pins) = review.merged_occurrences(&merges);
    for plan in merged.into_iter().chain(review.moved_occurrences(&moved)) {
        corrections.retain(|c| c.range != plan.range);
        corrections.push(plan);
    }
    // One edit of disjoint spans, or none: overlapping rewrites would
    // leave part of one alias in the text.
    corrections.sort_by_key(|plan| plan.range.start);
    let mut spans: Vec<std::ops::Range<usize>> = (corrections.iter())
        .map(|plan| plan.range.clone())
        .chain(stray_edits.iter().map(|(range, _)| range.clone()))
        .collect();
    spans.sort_by_key(|range| range.start);
    if (spans.windows(2)).any(|pair| pair[0].end > pair[1].start) {
        return Err("The document's aliases overlap. Open it and check its names first.".into());
    }
    let out = review.rewrite_with(text, &corrections, &stray_edits, 0);
    // An occurrence pinned to a merged name is pinned to the one it went
    // into, where the rewrite moved it.
    for (range, identity) in pins {
        let shift: isize = (corrections.iter())
            .map(|c| (&c.range, c.after.len()))
            .chain(stray_edits.iter().map(|(r, now)| (r, now.len())))
            .filter(|(r, _)| r.end <= range.start)
            .map(|(r, len)| len as isize - r.len() as isize)
            .sum();
        let range =
            range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift);
        review.commit_assignment(1, range, identity);
    }
    // The names `to` knows that this document does not are proposed, and
    // the wordings it lacks of a name it matched: seeded together against
    // all of `to`, so a wording two of them hold goes to neither.
    let to_exported = to_live();
    let unknown: Vec<_> = (to_exported.iter())
        .filter_map(|name| {
            if review.identity_by_key(&name.id).is_none() {
                return Some(name.clone());
            }
            let mut name = name.clone();
            (name.originals).retain(|o| !review.variants().iter().any(|v| v.original == *o));
            (!name.originals.is_empty()).then_some(name)
        })
        .collect();
    review.seed(&unknown, &out);
    // A wording still only proposed that two or more names of `to` hold is
    // its own name there: proposed under none of them.
    let shared: Vec<(u64, Category)> = (review.candidates().iter())
        .filter_map(|candidate| {
            let variant = review.variant(candidate.variant)?;
            let holders = (to_exported.iter())
                .filter(|name| name.originals.contains(&variant.original))
                .count();
            let identity = review.identity(review.variant_identity(variant.id)?)?;
            (holders > 1 && to_exported.iter().any(|name| name.id == identity.key))
                .then_some((variant.id, identity.category))
        })
        .collect();
    let mut detached = HashSet::new();
    for (group, category) in shared {
        if detached.insert(group) {
            let own = review.new_identity(category);
            review.assign_variant(group, own)?;
        }
    }
    // A Keep of a name `to` knows is proposed again there, after the
    // rewrite (state 1).
    review.repropose_kept(&to.exported(), 1);
    let exported = (review.export_identities().into_iter())
        .map(|mut identity| {
            identity.previous.clear();
            // An id `to` forgot names no one there: a name bringing it would
            // link or fold into the record that keeps it. The group holds
            // its name by the new id instead (#1527 Decision 28).
            for key in &mut identity.absorbed {
                if let Some((_, new)) = renamed.iter().find(|(old, _)| old == key) {
                    *key = new.clone();
                }
            }
            let own = identity.id.clone();
            let mut seen = HashSet::new();
            (identity.absorbed)
                .retain(|key| *key != own && !forgotten(key) && seen.insert(key.clone()));
            // The wording the group restores as in `from` stays first, so
            // a reply bound to it restores the same name (round 3,
            // finding 4).
            let primary = (std::iter::once(&identity.id).chain(&identity.absorbed))
                .find_map(|id| from.bound(id))
                .and_then(|root| from.export_of(&root.id))
                .map(|e| e.originals[0].clone());
            if let Some(at) =
                primary.and_then(|primary| identity.originals.iter().position(|o| *o == primary))
            {
                let primary = identity.originals.remove(at);
                identity.originals.insert(0, primary);
            }
            identity
        })
        .collect();
    Ok(Realiased {
        text: out,
        exported,
        review: kept.then(|| review.save()),
        apart,
        linked,
        strays,
        renamed,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        DocumentOrigin, NewDocument, NewProject, OriginalInfo, ProjectDocuments, SourceKind, Vault,
    };

    /// A Document imported before `unconverted` existed (revision 1, no
    /// text, the flag absent) reads as waiting for its conversion, and
    /// stays so through a write of something else and the move a Project
    /// delete makes.
    #[test]
    fn an_import_from_before_the_flag_stays_unconverted_through_a_move() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let (project, id) = {
            let vault = Vault::open(&root, &[7; 32]).unwrap();
            let project = (vault.create_project(NewProject {
                name: "Lease".into(),
                ..NewProject::default()
            }))
            .unwrap();
            let new = NewDocument {
                project: Some(project.id.clone()),
                title: "Brief".into(),
                source_kind: SourceKind::Pdf,
                origin: DocumentOrigin::Ordinary,
                markdown: String::new(),
            };
            let info = OriginalInfo {
                file_name: "a.pdf".into(),
                ..OriginalInfo::default()
            };
            let mut legacy = vault.import_document(new, &b"source"[..], info).unwrap();
            // As an import wrote it before the flag.
            legacy.unconverted = false;
            let lock = vault.write_lock().unwrap();
            vault.write_record(&lock, &legacy).unwrap();
            (project.id, legacy.id)
        };
        let vault = Vault::open(&root, &[7; 32]).unwrap();
        let stored = vault.document(&id).unwrap();
        assert!(stored.unconverted && stored.revision == 1, "filled in");
        let renamed = (vault.update_document(&id, |d| d.title = "Lease brief".into())).unwrap();
        assert!(renamed.revision > 1);
        assert!(renamed.unconverted && renamed.pending_conversion());
        vault
            .delete_project(&project, ProjectDocuments::MoveToUnfiled)
            .unwrap();
        let moved = vault.document(&id).unwrap();
        assert!(moved.revision > 1 && moved.project.is_none());
        assert!(moved.unconverted && moved.pending_conversion());
        // A save of text clears it, whoever saves.
        let saved = (vault.update_document(&id, |d| d.markdown = "# Brief".into())).unwrap();
        assert!(!saved.unconverted && !saved.pending_conversion());
    }
}
