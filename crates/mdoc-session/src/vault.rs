//! `Vault`: the mobile apps' handle on the encrypted Vault (`mdoc_vault`,
//! ADR 0125, #1091): Projects and Documents by id, Unfiled, moves with
//! undo, renames, deletes, and lists from the manifest's summaries.
//! `DocumentSession` opens and saves its documents (`open_from_vault`,
//! `save_into_vault`).
//!
//! The app passes the Vault's folder and key in; the core never picks a
//! path nor asks the OS for a key (Decision 21). The apps keep it in a
//! sibling `vault` / `vault-dev` folder beside their old storage, chosen
//! by the same release-or-dev check, never inside the old cases or library
//! folder.
//!
//! AI Replies are saved, listed, restored and deleted here too
//! ([`replies`]); `ReplyVault` is the Restore extension's handle, which
//! writes nothing but new replies.
mod names;
mod originals;
mod replies;
#[cfg(test)]
mod tests;

pub use names::{TableName, TableRefusal};
pub use originals::OriginalFile;
pub use replies::{ReplyChoice, ReplyInfo, ReplyOwner, ReplyVault, SavedReply, SharedFrom};

use crate::document_session::ReviewDoor;
use crate::{App, jobs, projects::ProjectChange};
use crate::{
    CoreError,
    document_session::{Category, DocumentOrigin, DocumentPhase},
};
use mdoc_pii::names::NameId;
use mdoc_vault::{
    Colour, DocumentSummary, MoveUndo, Moved, NewProject, Owner, Project, VaultError,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

pub struct Vault {
    store: mdoc_vault::Vault,
    /// One check and write at a time through this handle: a document's
    /// save reads its record and Project and writes them while no move,
    /// rename or delete runs in between.
    writes: Mutex<()>,
    /// Moves Undo can still take back, and where text was shared from.
    undo: Mutex<Undo>,
    /// Run once by a document's save once it holds the write lock, before
    /// it writes.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub(crate) during_save: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

#[cfg(test)]
impl Vault {
    /// A Vault whose writes `hook` may stop as a crash would.
    pub(crate) fn open_with_hook(
        root: String,
        key: &[u8; 32],
        hook: mdoc_vault::FaultHook,
    ) -> Arc<Self> {
        let store = mdoc_vault::Vault::open_with_hook(root, key, hook).unwrap();
        Arc::new(Self {
            store,
            writes: Mutex::new(()),
            undo: Mutex::default(),
            during_save: Mutex::default(),
        })
    }
}

/// Moves to undo, by the handle `DocumentMove::undo` gives.
#[derive(Default)]
struct Undo {
    count: u64,
    /// How to move back, and the Project the move created.
    moves: HashMap<u64, (MoveUndo, Option<String>)>,
}

/// The file family a Document was made from (#1091, source kind); named
/// apart from both apps' own `SourceKind`, which Swift's tests would find
/// ambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentSourceKind {
    Pdf,
    Word,
    Spreadsheet,
    Presentation,
    Ebook,
    Image,
    /// Camera pages.
    Scan,
    Markdown,
    /// Plain text, and pasted and new documents: the origin tells them
    /// apart.
    Text,
}

/// A Project as lists and its page show it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    /// Its colour's hue in degrees (0..360): one of the eight swatches.
    pub hue: u32,
    pub pinned: bool,
    /// Seconds since the Unix epoch.
    pub created: u64,
    pub updated: u64,
    /// Its documents.
    pub documents: u64,
}

/// A Vault document as lists show it, from the manifest without opening
/// it: its review's counts and phase as of its last save. Nothing in it
/// names a person beyond the title.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentInfo {
    pub id: String,
    pub title: String,
    /// `None`: Unfiled.
    pub project_id: Option<String>,
    pub source_kind: DocumentSourceKind,
    pub origin: DocumentOrigin,
    pub exclude_from_ai: bool,
    pub phase: DocumentPhase,
    pub scanned: bool,
    /// Proposals left, as the snapshot counts them.
    pub proposed: u64,
    pub replaced: u64,
    pub kept: u64,
    /// Seconds since the Unix epoch.
    pub created: u64,
    pub updated: u64,
    /// It keeps its Source Original (`Vault::original`).
    pub has_original: bool,
}

/// One of a Project's names, for its `Names` segment.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectName {
    pub alias: String,
    pub category: Category,
    /// The primary wording first, the one restore puts back.
    pub originals: Vec<String>,
}

/// A wording on a Project's Always list, with the category scans propose
/// it in.
#[derive(Clone, Debug, PartialEq)]
pub struct ListedWording {
    pub wording: String,
    pub category: Category,
}

/// A Project page's data: the Project, its documents (most recently
/// updated first), its names that still restore, and its Always and Never
/// lists.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectPage {
    pub project: ProjectInfo,
    pub documents: Vec<DocumentInfo>,
    pub names: Vec<ProjectName>,
    /// Wordings its scans always propose.
    pub always: Vec<ListedWording>,
    /// Wordings its scans never propose.
    pub never: Vec<String>,
}

/// What deleting a Project does with its documents; the app asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names its text uses and its replies;
    /// the Project's own AI Replies are deleted with it.
    MoveToUnfiled,
    Delete,
}

impl From<ProjectDocuments> for mdoc_vault::ProjectDocuments {
    fn from(documents: ProjectDocuments) -> Self {
        match documents {
            ProjectDocuments::MoveToUnfiled => Self::MoveToUnfiled,
            ProjectDocuments::Delete => Self::Delete,
        }
    }
}

/// Where a move left a document.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentMove {
    /// Its text was rewritten in the aliases it has there.
    pub document: DocumentInfo,
    /// `None`: Unfiled.
    pub project: Option<ProjectInfo>,
    /// The Project it left, which keeps its names; `None`: it was Unfiled.
    pub left: Option<ProjectInfo>,
    /// For `undo_move`, while this handle lives.
    pub undo: u64,
    /// It took apart names merged where it came from: the place it joined
    /// holds them apart, and they can be merged again there (#1527
    /// Decision 21).
    pub apart: bool,
}

/// What a move answers.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one answer at a time crosses to the app"
)]
pub enum MoveAnswer {
    Done {
        moved: DocumentMove,
    },
    /// Nothing moved: the Project it goes to forgot these names, which
    /// restore nothing there. The user's Move calls again with their ids.
    Asks {
        names: Vec<ForgottenThere>,
    },
}

#[cfg(test)]
impl MoveAnswer {
    /// What it did, when it asked nothing.
    pub(crate) fn done(self) -> Option<DocumentMove> {
        match self {
            Self::Done { moved } => Some(moved),
            Self::Asks { .. } => None,
        }
    }
}

/// A name the document restores, forgotten where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct ForgottenThere {
    pub id: String,
    /// Its fullest wording, else its alias.
    pub text: String,
}

/// Whether a document may leave for an AI now (#1091 Decision 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Never saved while Ready: not scanned, or proposals were left.
    NotReviewed,
    /// Its text is not the text it saved while Ready.
    ChangedSinceReview,
    /// Its text still holds this many names its Project knows (its own
    /// names while Unfiled) by an original wording.
    NamesNotReplaced {
        count: u64,
    },
}

impl Vault {
    /// The Vault in folder `root`, sealed with `key` (32 bytes), created
    /// if needed. A folder sealed with another key is refused, and nothing
    /// is written to it.
    pub fn open(root: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        let key = vault_key(&key)?;
        Ok(Arc::new(Self {
            store: mdoc_vault::Vault::open(root, &key)?,
            writes: Mutex::new(()),
            undo: Mutex::default(),
            #[cfg(test)]
            during_save: Mutex::default(),
        }))
    }

    /// Take in what another handle wrote (the Restore extension's
    /// replies); true when anything changed.
    pub fn refresh(&self) -> Result<bool, CoreError> {
        Ok(self.store.refresh()?)
    }

    /// Object files that do not open: damaged, or sealed with another key.
    pub fn unreadable(&self) -> u64 {
        self.store.damaged().len() as u64
    }

    /// Every Project, pinned first, then most recently updated.
    pub fn projects(&self) -> Vec<ProjectInfo> {
        project_infos(&self.store)
    }

    pub fn project(&self, id: String) -> Result<ProjectInfo, CoreError> {
        Ok(self.project_info(&self.store.project(&id)?))
    }

    /// A Project page: the Project, its documents and its names.
    pub fn project_page(&self, id: String) -> Result<ProjectPage, CoreError> {
        let project = self.store.project(&id)?;
        let table = self.store.names(&Owner::Project(id.clone()))?;
        let names = project_names(&mdoc_pii::names::Names::names(table.as_ref()));
        let always = (project.lists.always.iter())
            .map(|entry| ListedWording {
                wording: entry.wording.clone(),
                category: entry.category().into(),
            })
            .collect();
        Ok(ProjectPage {
            documents: self.infos(self.store.documents_in(Some(&id))),
            project: self.project_info(&project),
            names,
            always,
            never: project.lists.never.clone(),
        })
    }

    /// Remove `wording` from Project `project_id`'s Always list, or its
    /// Never list when `always` is false, as the lists compare wordings
    /// (case and spacing aside). Nothing else changes: its documents keep
    /// their names. Removing a wording not on the list changes nothing.
    pub fn remove_listed(
        &self,
        project_id: String,
        wording: String,
        always: bool,
    ) -> Result<ProjectInfo, CoreError> {
        let _writes = self.lock_writes();
        let project = self.store.project(&project_id)?;
        let listed = if always {
            project.lists.always_for(&wording).is_some()
        } else {
            project.lists.never_has(&wording)
        };
        if !listed {
            return Ok(self.project_info(&project));
        }
        let change = ProjectChange::Unlist { always, wording };
        let project = self.store.update_project(&project_id, |project| {
            change.apply(project);
        })?;
        Ok(self.project_info(&project))
    }

    pub fn create_project(&self, name: String) -> Result<ProjectInfo, CoreError> {
        let name = project_name(&name)?;
        let _writes = self.lock_writes();
        let project = self.store.create_project(NewProject {
            name,
            ..NewProject::default()
        })?;
        Ok(self.project_info(&project))
    }

    /// Rename Project `id`; its documents keep their titles.
    pub fn rename_project(&self, id: String, name: String) -> Result<ProjectInfo, CoreError> {
        let name = project_name(&name)?;
        let _writes = self.lock_writes();
        let project = self.store.update_project(&id, |project| {
            ProjectChange::Name(name).apply(project);
        })?;
        Ok(self.project_info(&project))
    }

    /// Delete Project `id`, first moving its documents to Unfiled, which
    /// deletes the Project's own AI Replies, or deleting them with theirs.
    /// A delete stopped part way is finished by deleting again.
    pub fn delete_project(&self, id: String, documents: ProjectDocuments) -> Result<(), CoreError> {
        let _writes = self.lock_writes();
        // The ones that moved keep no counts until their next save, so lists
        // read them from their record (`document_info`).
        Ok(self.store.delete_project(&id, documents.into())?)
    }

    /// `delete_project` as it was asked about: `members` its documents and
    /// `replies` its own AI Replies (`replies_of_project`). False, with
    /// nothing deleted, when it holds others by now.
    pub fn delete_project_with(
        &self,
        id: String,
        documents: ProjectDocuments,
        members: Vec<String>,
        replies: Vec<String>,
    ) -> Result<bool, CoreError> {
        let _writes = self.lock_writes();
        Ok((self.store).delete_project_with(&id, documents.into(), &members, &replies)?)
    }

    /// The ids of Project `id`'s own AI Replies, deleted with it whatever
    /// becomes of its documents.
    pub fn replies_of_project(&self, id: String) -> Vec<String> {
        self.store.replies_of_project(&id)
    }

    /// Every document, most recently updated first.
    pub fn documents(&self) -> Vec<DocumentInfo> {
        self.infos(self.store.documents())
    }

    /// Unfiled documents, most recently updated first.
    pub fn unfiled(&self) -> Vec<DocumentInfo> {
        self.infos(self.store.documents_in(None))
    }

    pub fn document(&self, id: String) -> Result<DocumentInfo, CoreError> {
        let document = self.store.document(&id)?;
        Ok(self.info(mdoc_vault::DocumentSummary::of(&document)))
    }

    /// Rename…: document `id`'s title, trimmed. A new document becomes an
    /// ordinary one: its title stops following its first line. A document
    /// open in a `DocumentSession` is renamed there instead
    /// (`rename_in_vault`): its next save would find this change made
    /// elsewhere.
    pub fn rename_document(&self, id: String, title: String) -> Result<DocumentInfo, CoreError> {
        let title = document_title(&title)?;
        let _writes = self.lock_writes();
        let document = self.store.update_document(&id, |document| {
            document.title = title;
            if document.origin == mdoc_vault::DocumentOrigin::New {
                document.origin = mdoc_vault::DocumentOrigin::Ordinary;
            }
        })?;
        Ok(self.info(mdoc_vault::DocumentSummary::of(&document)))
    }

    /// Delete document `id`, with its original and its AI Replies.
    pub fn delete_document(&self, id: String) -> Result<(), CoreError> {
        let _writes = self.lock_writes();
        Ok(self.store.delete_document(&id)?)
    }

    /// Unfiled's multi-select delete: each of `ids`, in order; the first
    /// that fails stops it, and the ones before it stay deleted.
    pub fn delete_documents(&self, ids: Vec<String>) -> Result<(), CoreError> {
        let _writes = self.lock_writes();
        for id in ids {
            self.store.delete_document(&id)?;
        }
        Ok(())
    }

    /// Move document `id` into Project `project_id`, or Unfiled for
    /// `None`: its names line up with the ones there (a name known there
    /// takes its alias, a clashing alias the next unused number, the others
    /// there are proposed), its text and its review are rewritten with
    /// them. The Project it left keeps its names. Refused for a document
    /// already there. A document open in a `DocumentSession` is opened
    /// again afterwards.
    ///
    /// Asks, and moves nothing, while the Project it goes to forgot a name
    /// it restores that is not in `agreed`: the user's Move calls again
    /// with the ids it asked about.
    pub fn move_document(
        &self,
        id: String,
        project_id: Option<String>,
        agreed: Vec<String>,
    ) -> Result<MoveAnswer, CoreError> {
        names::name_ids(&agreed)?;
        let _writes = self.lock_writes();
        // The names its open sessions gave are in the table already.
        let answer = (self.store).move_document(&id, project_id.as_deref(), &agreed)?;
        self.answer(answer)
    }

    /// `move_document` into a new Project named `name`. Android's path
    /// until it moves to the session method
    /// (`DocumentSession::move_to_new_project_in_vault`); carries no
    /// dismissals.
    pub fn move_document_to_new_project(
        &self,
        id: String,
        name: String,
    ) -> Result<DocumentMove, CoreError> {
        self.move_to_new_project(&id, &name, Vec::new())
    }

    /// Undo of a move (`DocumentMove::undo`): the document moves back and
    /// its names take their old aliases there. The names the move added
    /// where it went stay in that table. Asks as `move_document` does, and
    /// can then still be undone.
    pub fn undo_move(&self, undo: u64, agreed: Vec<String>) -> Result<MoveAnswer, CoreError> {
        names::name_ids(&agreed)?;
        let _writes = self.lock_writes();
        let back = (self.lock_undo().moves.remove(&undo))
            .ok_or_else(|| CoreError::invalid("That move can no longer be undone."))?;
        let (undo_of, made) = &back;
        let (answer, _) =
            jobs::undo_move(App::Phone, &self.store, undo_of, made.as_deref(), &agreed)?;
        if matches!(answer, mdoc_vault::Move::Asks(_)) {
            self.lock_undo().moves.insert(undo, back);
        }
        self.answer(answer)
    }

    /// Whether document `id` may leave for an AI now, checked against its
    /// Project's names as they are now.
    pub fn readiness(&self, id: String) -> Result<Readiness, CoreError> {
        Ok(match self.store.readiness(&id)? {
            mdoc_vault::Readiness::Ready => Readiness::Ready,
            mdoc_vault::Readiness::NotReviewed => Readiness::NotReviewed,
            mdoc_vault::Readiness::ChangedSinceReview => Readiness::ChangedSinceReview,
            mdoc_vault::Readiness::NamesNotReplaced(count) => Readiness::NamesNotReplaced {
                count: count as u64,
            },
        })
    }

    /// Copy for AI's text of document `id` as saved, refused unless it is
    /// Ready now and not excluded from AI: what the apps' Copy for AI and
    /// Share send, as text and as a file. Called at the exit only: the
    /// aliases it carries are recorded (`Vault::exit`, #1955 decision 7),
    /// never the text.
    pub fn text_for_ai(&self, id: String) -> Result<String, CoreError> {
        #[cfg(test)]
        let text = if crate::exits::taken_out(crate::exits::Gate::TextForAi) {
            // A test of the exits suite took the check out: the saved text.
            let document = self.store.document(&id)?;
            mdoc_pii::handoff::for_ai(&document.markdown, std::iter::empty())
        } else {
            self.copy_for_ai(&id)?
        };
        #[cfg(not(test))]
        let text = self.copy_for_ai(&id)?;
        Ok(text)
    }

    /// The name of the `.md` file Share sends for document `id`, and so of
    /// the share sheet's subject and preview title: a neutral name,
    /// "Document 3 – 2026-11-25.md" (`mdoc_vault::Vault::share_name`), with
    /// nothing of its stored title, which may hold a name nobody reviewed
    /// (#1205). It goes with [`Self::text_for_ai`]'s text, which decides
    /// whether anything leaves.
    pub fn share_file_name(&self, id: String) -> Result<String, CoreError> {
        #[cfg(test)]
        if crate::exits::taken_out(crate::exits::Gate::ShareFileName) {
            // A test of the exits suite took the neutral name out: the
            // title as saved.
            return Ok(md_file_name(&self.store.document(&id)?.title));
        }
        Ok(md_file_name(&self.store.share_name(&id)?))
    }
}

/// A shared `.md` file's name for `title`: the characters a path splits on
/// become `-`.
fn md_file_name(title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| if "/\\:".contains(c) { '-' } else { c })
        .collect();
    format!("{}.md", title.trim())
}

impl Vault {
    pub(crate) fn store(&self) -> &mdoc_vault::Vault {
        &self.store
    }

    /// Copy for AI's exit of document `id` (`Vault::exit`).
    fn copy_for_ai(&self, id: &str) -> Result<String, CoreError> {
        Ok(crate::leaving::copy_for_ai(&self.store, id)?)
    }

    /// Held across a check and the writes it decides; never across a
    /// suspension, nor while waiting for a session's document lock.
    pub(crate) fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.writes.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_undo(&self) -> MutexGuard<'_, Undo> {
        self.undo.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn project_info(&self, project: &Project) -> ProjectInfo {
        ProjectInfo {
            documents: self.store.documents_in(Some(&project.id)).len() as u64,
            ..summary_info(&mdoc_vault::ProjectSummary::of(project))
        }
    }

    pub(crate) fn infos(&self, summaries: Vec<DocumentSummary>) -> Vec<DocumentInfo> {
        document_infos(&self.store, summaries)
    }

    fn info(&self, summary: DocumentSummary) -> DocumentInfo {
        document_info(&self.store, summary)
    }

    /// What a move tells the app; the caller holds `writes`. The move
    /// cleared the document's counts, and they stay cleared until its next
    /// save: lists read it from its record meanwhile, so they see it is not
    /// Ready until then (#1292).
    /// Document `id` into a new Project named `name`, which keeps those
    /// of the merge hints `dismissed` whose two names come with it.
    pub(crate) fn move_to_new_project(
        &self,
        id: &str,
        name: &str,
        dismissed: Vec<(NameId, NameId)>,
    ) -> Result<DocumentMove, CoreError> {
        let name = project_name(name)?;
        let _writes = self.lock_writes();
        let new = NewProject {
            name,
            ..NewProject::default()
        };
        // No category is off in it: the phones have no such setting.
        let moved = jobs::move_to_new_project(&self.store, id, new, Vec::new(), dismissed)?;
        let made = moved.project.as_ref().map(|project| project.id.clone());
        self.moved(moved, made)
    }

    fn answer(&self, answer: mdoc_vault::Move) -> Result<MoveAnswer, CoreError> {
        Ok(match answer {
            mdoc_vault::Move::Done(moved) => MoveAnswer::Done {
                moved: self.moved(*moved, None)?,
            },
            mdoc_vault::Move::Asks(names) => MoveAnswer::Asks {
                names: (names.into_iter())
                    .map(|name| ForgottenThere {
                        id: name.id,
                        text: name.text,
                    })
                    .collect(),
            },
        })
    }

    fn moved(&self, moved: Moved, made: Option<String>) -> Result<DocumentMove, CoreError> {
        let document = moved.document;
        let mut undo = self.lock_undo();
        undo.count += 1;
        let handle = undo.count;
        undo.moves.insert(handle, (moved.undo, made));
        drop(undo);
        Ok(DocumentMove {
            document: self.info(mdoc_vault::DocumentSummary::of(&document)),
            project: moved.project.as_ref().map(|p| self.project_info(p)),
            left: moved.left.as_ref().map(|p| self.project_info(p)),
            undo: handle,
            apart: moved.apart,
        })
    }
}

/// What lists read of a Vault handle: the app's (`mdoc_vault::Vault`) or
/// the Restore extension's (`mdoc_vault::ReplyHandle`).
pub(crate) trait Reads {
    fn projects(&self) -> Vec<mdoc_vault::ProjectSummary>;
    fn documents(&self) -> Vec<DocumentSummary>;
    fn document(&self, id: &str) -> Result<mdoc_vault::Document, VaultError>;
    fn names_table(
        &self,
        owner: &mdoc_vault::ReplyOwner,
    ) -> Result<mdoc_vault::NamesTable, VaultError>;
}

macro_rules! reads {
    ($handle:ty) => {
        impl Reads for $handle {
            fn projects(&self) -> Vec<mdoc_vault::ProjectSummary> {
                <$handle>::projects(self)
            }
            fn documents(&self) -> Vec<DocumentSummary> {
                <$handle>::documents(self)
            }
            fn document(&self, id: &str) -> Result<mdoc_vault::Document, VaultError> {
                <$handle>::document(self, id)
            }
            fn names_table(
                &self,
                owner: &mdoc_vault::ReplyOwner,
            ) -> Result<mdoc_vault::NamesTable, VaultError> {
                <$handle>::names_table(self, owner)
            }
        }
    };
}
reads!(mdoc_vault::Vault);
reads!(mdoc_vault::ReplyHandle);

/// The key as the app passes it: 32 bytes.
fn vault_key(key: &[u8]) -> Result<[u8; 32], CoreError> {
    key.try_into()
        .map_err(|_| CoreError::invalid("The Vault key must be 32 bytes."))
}

/// Every Project with its count of documents, pinned first, then most
/// recently updated.
fn project_infos(store: &impl Reads) -> Vec<ProjectInfo> {
    let documents = store.documents();
    (store.projects().iter())
        .map(|project| ProjectInfo {
            documents: (documents.iter())
                .filter(|d| d.project.as_deref() == Some(project.id.as_str()))
                .count() as u64,
            ..summary_info(project)
        })
        .collect()
}

fn document_infos(store: &impl Reads, summaries: Vec<DocumentSummary>) -> Vec<DocumentInfo> {
    summaries
        .into_iter()
        .map(|s| document_info(store, s))
        .collect()
}

/// As lists show it: the counts its last save recorded, or, when none
/// did (a move clears them), as opening it would count them. Such a
/// record scanned with nothing proposed but no Ready fingerprint (moved
/// since its last save) is `Reviewing` with nothing proposed, not Ready:
/// its next save makes it Ready again (#1292).
fn document_info(store: &impl Reads, summary: DocumentSummary) -> DocumentInfo {
    let (counts, saved_ready): (crate::document_session::Counts, bool) = match summary.counts {
        Some(counts) => (counts.into(), true),
        None => count(store, &summary.id).unwrap_or_default(),
    };
    let phase = match DocumentPhase::of(summary.scanned, counts.proposed) {
        DocumentPhase::Ready if !saved_ready => DocumentPhase::Reviewing,
        phase => phase,
    };
    DocumentInfo {
        phase,
        id: summary.id,
        title: summary.title,
        project_id: summary.project,
        source_kind: summary.source_kind.into(),
        origin: summary.origin.into(),
        exclude_from_ai: summary.exclude_from_ai,
        scanned: summary.scanned,
        proposed: counts.proposed,
        replaced: counts.replaced,
        kept: counts.kept,
        created: summary.created,
        updated: summary.updated,
        has_original: summary.source_sha256.is_some(),
    }
}

/// Each name of a table's `names` that shows as itself, with the wordings
/// of every name linked into it, each once, in the table's order: one read
/// of the table, each link followed once (#1653, item 10).
fn project_names(names: &[mdoc_pii::names::NameView]) -> Vec<ProjectName> {
    let at: HashMap<&str, usize> = (names.iter().enumerate())
        .map(|(index, name)| (name.id.as_str(), index))
        .collect();
    // The name each shows as: the end of its links.
    let mut root: Vec<Option<usize>> = vec![None; names.len()];
    for start in 0..names.len() {
        let mut path = Vec::new();
        let mut here = start;
        let found = loop {
            if let Some(found) = root[here] {
                break found;
            }
            path.push(here);
            match (names[here].merged_into.as_deref()).and_then(|into| at.get(into)) {
                Some(&into) if path.len() <= names.len() => here = into,
                _ => break here,
            }
        };
        for index in path {
            root[index] = Some(found);
        }
    }
    let mut wordings: Vec<Vec<String>> = vec![Vec::new(); names.len()];
    for (index, name) in names.iter().enumerate() {
        let group = &mut wordings[root[index].unwrap_or(index)];
        for (_, wording) in &name.wordings {
            if !group.iter().any(|w| w == wording.as_ref()) {
                group.push(wording.to_string());
            }
        }
    }
    (names.iter().zip(wordings))
        .filter(|(name, originals)| name.merged_into.is_none() && !originals.is_empty())
        .map(|(name, originals)| ProjectName {
            alias: name.alias.clone(),
            category: name.category.into(),
            originals,
        })
        .collect()
}

/// Document `id` as opening it counts it, and whether its record was
/// saved Ready (has a Ready fingerprint).
fn count(
    store: &impl Reads,
    id: &str,
) -> Result<(crate::document_session::Counts, bool), CoreError> {
    let document = store.document(id)?;
    let table = store.names_table(&mdoc_vault::ReplyOwner::Document(document.id.clone()))?;
    let names = crate::document_session::ReviewDoor::Table(mdoc_vault::MemoryNames::of(table));
    Ok((
        crate::document_session::vault_counts(&document, names)?,
        document.ready_fingerprint.is_some(),
    ))
}

fn summary_info(project: &mdoc_vault::ProjectSummary) -> ProjectInfo {
    ProjectInfo {
        id: project.id.clone(),
        name: project.name.clone(),
        hue: project
            .colour
            .unwrap_or_else(|| Colour::for_id(&project.id))
            .hue(),
        pinned: project.pinned,
        created: project.created,
        updated: project.updated,
        documents: 0,
    }
}

/// A Project name as typed, trimmed; a blank one is refused.
fn project_name(name: &str) -> Result<String, CoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CoreError::invalid("A Project needs a name."));
    }
    Ok(name.into())
}

/// A document title as typed, trimmed; a blank one is refused.
pub(crate) fn document_title(title: &str) -> Result<String, CoreError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(CoreError::invalid("A document needs a title."));
    }
    Ok(title.into())
}

impl From<mdoc_vault::SourceKind> for DocumentSourceKind {
    fn from(kind: mdoc_vault::SourceKind) -> Self {
        use mdoc_vault::SourceKind as K;
        match kind {
            K::Pdf => Self::Pdf,
            K::Word => Self::Word,
            K::Spreadsheet => Self::Spreadsheet,
            K::Presentation => Self::Presentation,
            K::Ebook => Self::Ebook,
            K::Image => Self::Image,
            K::Scan => Self::Scan,
            K::Markdown => Self::Markdown,
            K::Text => Self::Text,
        }
    }
}

impl From<DocumentSourceKind> for mdoc_vault::SourceKind {
    fn from(kind: DocumentSourceKind) -> Self {
        match kind {
            DocumentSourceKind::Pdf => Self::Pdf,
            DocumentSourceKind::Word => Self::Word,
            DocumentSourceKind::Spreadsheet => Self::Spreadsheet,
            DocumentSourceKind::Presentation => Self::Presentation,
            DocumentSourceKind::Ebook => Self::Ebook,
            DocumentSourceKind::Image => Self::Image,
            DocumentSourceKind::Scan => Self::Scan,
            DocumentSourceKind::Markdown => Self::Markdown,
            DocumentSourceKind::Text => Self::Text,
        }
    }
}

impl Vault {
    /// Where a review of `document` (`None`: not saved yet) in `owner`
    /// finds its names: `owner`'s table in the Vault, each action checking
    /// that `document` is still `owner`'s (#1642).
    pub(crate) fn door_for(
        &self,
        document: Option<&str>,
        owner: &Owner,
    ) -> Result<ReviewDoor, CoreError> {
        Ok(ReviewDoor::Table(match document {
            Some(document) => self.store.names_of(document, owner)?,
            None => self.store.names(owner)?,
        }))
    }
}
