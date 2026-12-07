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
pub use replies::{ReplyInfo, ReplyOwner, ReplyVault, SavedReply, SharedFrom};

use crate::document_session::ReviewDoor;
use crate::{
    CoreError,
    document_session::{Category, DocumentOrigin, DocumentPhase},
};
use mdoc_vault::{
    Colour, DocumentSummary, MoveUndo, Moved, NewProject, Owner, Project, VaultError,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(uniffi::Object)]
pub struct Vault {
    store: mdoc_vault::Vault,
    /// One check and write at a time through this handle: a document's
    /// save reads its record and Project and writes them while no move,
    /// rename or delete runs in between.
    writes: Mutex<()>,
    /// Moves Undo can still take back, and where text was shared from.
    undo: Mutex<Undo>,
    /// Each mapping's numbering, by its owner (a Project's id, or an
    /// Unfiled Document's), shared by every session of this handle that
    /// has it open, so two never give one alias.
    numbers: Mutex<HashMap<String, Arc<mdoc_pii::local_names::LocalNames>>>,
    /// Run once by a document's save once it holds the write lock, before
    /// it writes.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub(crate) during_save: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Reviews act through the Vault's table (`door_for`,
    /// `set_table_names`).
    table_names: std::sync::atomic::AtomicBool,
}

/// Moves to undo, by the handle `DocumentMove::undo` gives, each with the
/// share count when it was made; and the last share from each place
/// (a Project, or Unfiled for `None`).
#[derive(Default)]
struct Undo {
    count: u64,
    moves: HashMap<u64, (MoveUndo, u64)>,
    shared: HashMap<Option<String>, u64>,
}

/// The file family a Document was made from (#1091, source kind); named
/// apart from both apps' own `SourceKind`, which Swift's tests would find
/// ambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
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
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ProjectName {
    pub alias: String,
    pub category: Category,
    /// The primary wording first, the one restore puts back.
    pub originals: Vec<String>,
}

/// A wording on a Project's Always list, with the category scans propose
/// it in.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ListedWording {
    pub wording: String,
    pub category: Category,
}

/// A Project page's data: the Project, its documents (most recently
/// updated first), its names that still restore, and its Always and Never
/// lists.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names its text uses and its replies;
    /// the Project's own AI Replies are deleted with it.
    MoveToUnfiled,
    Delete,
}

/// Where a move left a document.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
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

/// Whether a document may leave for an AI now (#1091 Decision 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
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

#[uniffi::export]
impl Vault {
    /// The Vault in folder `root`, sealed with `key` (32 bytes), created
    /// if needed. A folder sealed with another key is refused, and nothing
    /// is written to it.
    #[uniffi::constructor]
    pub fn open(root: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        let key = vault_key(&key)?;
        Ok(Arc::new(Self {
            store: mdoc_vault::Vault::open(root, &key)?,
            writes: Mutex::new(()),
            undo: Mutex::default(),
            numbers: Mutex::default(),
            #[cfg(test)]
            during_save: Mutex::default(),
            table_names: Default::default(),
        }))
    }

    /// For the UI suite only: reviews act through the Vault's table from
    /// now on (`on`), not the mapping-seeded stand-in, so the suite can
    /// seed real table names. The app calls it only in a Debug build
    /// (`RealLibrary.useTableNames`): the core it links is built for
    /// release, so Rust does not gate it. True: it took. Deleted with
    /// #1622 part 2b, which puts every review on the table.
    pub fn set_table_names(&self, on: bool) -> bool {
        (self.table_names).store(on, std::sync::atomic::Ordering::Relaxed);
        true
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
        let names = (project.mapping.exported().into_iter())
            .map(|identity| ProjectName {
                alias: identity.alias,
                category: identity.category.into(),
                originals: identity.originals.iter().map(|o| o.to_string()).collect(),
            })
            .collect();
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
        let project = self.store.update_project(&project_id, |project| {
            if always {
                project.lists.remove_always(&wording);
            } else {
                project.lists.remove_never(&wording);
            }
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
        let project = self
            .store
            .update_project(&id, |project| project.name = name)?;
        Ok(self.project_info(&project))
    }

    /// Delete Project `id`, first moving its documents to Unfiled, which
    /// deletes the Project's own AI Replies, or deleting them with theirs.
    /// A delete stopped part way is finished by deleting again.
    pub fn delete_project(&self, id: String, documents: ProjectDocuments) -> Result<(), CoreError> {
        let _writes = self.lock_writes();
        let documents = match documents {
            ProjectDocuments::MoveToUnfiled => mdoc_vault::ProjectDocuments::MoveToUnfiled,
            ProjectDocuments::Delete => mdoc_vault::ProjectDocuments::Delete,
        };
        // The ones that moved keep no counts until their next save, so lists
        // read them from their record (`document_info`).
        Ok(self.store.delete_project(&id, documents)?)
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
    /// there are proposed), its text is rewritten with them, and its saved
    /// review goes, as its ranges were of the old text. The Project it left
    /// keeps its names. Refused for a document already there. A document
    /// open in a `DocumentSession` is opened again afterwards.
    pub fn move_document(
        &self,
        id: String,
        project_id: Option<String>,
    ) -> Result<DocumentMove, CoreError> {
        let _writes = self.lock_writes();
        let moved = match project_id.as_deref() {
            // An alias the Project's open sessions gave and have not saved
            // yet is taken too.
            Some(project) => {
                let live = self.numbers(project, &self.store.project(project)?.mapping);
                let moved = self
                    .store
                    .move_document_past(&id, project, &live.numbers())?;
                if let Some(joined) = &moved.project {
                    // What the move brought is never given again.
                    self.numbers(project, &joined.mapping);
                }
                moved
            }
            None => self.store.move_document(&id, None)?,
        };
        self.moved(moved)
    }

    /// `move_document` into a new Project named `name`.
    pub fn move_document_to_new_project(
        &self,
        id: String,
        name: String,
    ) -> Result<DocumentMove, CoreError> {
        let name = project_name(&name)?;
        let _writes = self.lock_writes();
        let moved = self.store.move_document_to_new_project(
            &id,
            NewProject {
                name,
                ..NewProject::default()
            },
        )?;
        self.moved(moved)
    }

    /// Undo of a move (`DocumentMove::undo`): the document moves back and
    /// its names take their old aliases there. The names the move added
    /// where it went go again where nothing there uses them, unless text
    /// was shared from there since (`text_for_ai`): a reply to it may name
    /// them.
    pub fn undo_move(&self, undo: u64) -> Result<DocumentMove, CoreError> {
        let _writes = self.lock_writes();
        let (mut back, made) = self
            .lock_undo()
            .moves
            .remove(&undo)
            .ok_or_else(|| CoreError::invalid("That move can no longer be undone."))?;
        let now = self.store.document(&back.document)?.project;
        if self
            .lock_undo()
            .shared
            .get(&now)
            .is_some_and(|at| *at > made)
        {
            back.added.clear();
        }
        let moved = self.store.undo_move(&back)?;
        self.moved(moved)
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
    /// Ready now and not excluded from AI; nothing of it is stored. What
    /// the apps' Copy for AI and Share send, as text and as a file.
    pub fn text_for_ai(&self, id: String) -> Result<String, CoreError> {
        #[cfg(test)]
        let text = if crate::exits::taken_out(crate::exits::Gate::TextForAi) {
            // A test of the exits suite took the check out: the saved text.
            let document = self.store.document(&id)?;
            mdoc_pii::handoff::for_ai(&document.markdown, std::iter::empty())
        } else {
            self.store.text_for_ai(&id)?
        };
        #[cfg(not(test))]
        let text = self.store.text_for_ai(&id)?;
        let place = self.store.document(&id)?.project;
        let mut undo = self.lock_undo();
        undo.count += 1;
        let count = undo.count;
        undo.shared.insert(place, count);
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
    fn moved(&self, moved: Moved) -> Result<DocumentMove, CoreError> {
        let document = moved.document;
        let mut undo = self.lock_undo();
        undo.count += 1;
        let handle = undo.count;
        undo.moves.insert(handle, (moved.undo, handle));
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
    fn project(&self, id: &str) -> Result<Project, VaultError>;
    fn document(&self, id: &str) -> Result<mdoc_vault::Document, VaultError>;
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
            fn project(&self, id: &str) -> Result<Project, VaultError> {
                <$handle>::project(self, id)
            }
            fn document(&self, id: &str) -> Result<mdoc_vault::Document, VaultError> {
                <$handle>::document(self, id)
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

/// Document `id` as opening it counts it, and whether its record was
/// saved Ready (has a Ready fingerprint).
fn count(
    store: &impl Reads,
    id: &str,
) -> Result<(crate::document_session::Counts, bool), CoreError> {
    let document = store.document(id)?;
    let project = match &document.project {
        Some(project) => Some(store.project(project)?),
        None => None,
    };
    Ok((
        crate::document_session::vault_counts(&document, project.as_ref()),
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

/// A mapping's names for its door: each with its own aliases and
/// wordings, and the ids linked or folded into it, so a fresh door holds
/// each name as the mapping does (#1632's review, round 3, finding 3).
pub(crate) fn door_names(
    mapping: &mdoc_vault::Mapping,
) -> Vec<mdoc_pii::restore::ExportedIdentity> {
    (mapping.identities.iter())
        .filter_map(|identity| {
            let mut name = identity.exported()?;
            let linked = (mapping.identities.iter())
                .filter(|other| other.merged_into.as_deref() == Some(identity.id.as_str()));
            name.absorbed.extend(linked.map(|other| other.id.clone()));
            Some(name)
        })
        .collect()
}

/// The names `mapping` forgot, each id folded into one too, for its door
/// to hold forgotten.
pub(crate) fn forgotten_names(
    mapping: &mdoc_vault::Mapping,
) -> Vec<(String, String, mdoc_pii::Category)> {
    (mapping.identities.iter())
        .filter(|identity| identity.originals.is_empty())
        .filter_map(|identity| {
            let category =
                (mdoc_pii::Category::ALL.iter()).find(|c| c.token() == identity.category)?;
            // The ids folded into a forgotten name are forgotten with it
            // (#1645, item 8).
            let folded = (mapping.is_forgotten(identity))
                .then_some(&identity.folded)
                .into_iter()
                .flatten();
            let ids = std::iter::once(&identity.id).chain(folded);
            Some(ids.map(|id| (id.clone(), identity.alias.clone(), *category)))
        })
        .flatten()
        .collect()
}

impl Vault {
    /// Where a review of `document` (`None`: not saved yet) in `owner`
    /// finds its names: `owner`'s table in the Vault, each action checking
    /// that `document` is still `owner`'s (#1642).
    pub(crate) fn door_for(
        &self,
        document: Option<&str>,
        owner: &Owner,
        mapping: &mdoc_vault::Mapping,
    ) -> Result<ReviewDoor, CoreError> {
        // Fallback while saves write the mapping: a stand-in seeded from it.
        // Goes with #1622 part 2b, which switches saves to format 3.
        if !self.names_from_table() {
            return Ok(ReviewDoor::Mapping(self.numbers(owner.id(), mapping)));
        }
        Ok(ReviewDoor::Table(match document {
            Some(document) => self.store.names_of(document, owner)?,
            None => self.store.names(owner)?,
        }))
    }

    /// Whether reviews act through the Vault's table: only where
    /// `set_table_names` turned it on, until #1622 part 2b.
    fn names_from_table(&self) -> bool {
        (self.table_names).load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The door to the names of the mapping `owner` holds (a Project's id,
    /// or an Unfiled Document's), made from `mapping` the first time and
    /// taught what it holds every time after: `door_for`'s stand-in for
    /// the Vault's table until #1622 part 2b.
    pub(crate) fn numbers(
        &self,
        owner: &str,
        mapping: &mdoc_vault::Mapping,
    ) -> Arc<mdoc_pii::local_names::LocalNames> {
        let mut all = self.numbers.lock().unwrap_or_else(|e| e.into_inner());
        let exported = door_names(mapping);
        let names = (all.entry(owner.to_string()))
            .or_insert_with(|| {
                mdoc_pii::local_names::LocalNames::seeded(&mapping.numbers(0), &exported)
            })
            .clone();
        names.adopt(&exported);
        names.hold_forgotten(&forgotten_names(mapping));
        names.learn(
            (mapping.identities.iter())
                .flat_map(|i| std::iter::once(i.alias.clone()).chain(i.previous.iter().cloned())),
        );
        names.learn_given(mapping.numbers(0).given());
        names
    }
}
