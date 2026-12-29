//! `Vault`: the mobile apps' handle on the encrypted Vault (`mdoc_vault`,
//! ADR 0125, #1091): Projects and Documents by id, Unfiled, moves, renames, deletes, and lists from the manifest's summaries.
//! `DocumentSession` opens and saves its documents (`open_from_vault`,
//! `save_into_vault`).
//!
//! The app passes the Vault's folder and key in; the core never picks a
//! path nor asks the OS for a key. The apps keep it in a
//! folder of its own beside their old storage, never inside it.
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

use crate::{
    CoreError,
    document_session::{Category, DocumentOrigin, DocumentPhase},
    projects::ProjectChange,
};
use mdoc_vault::{Colour, DocumentSummary, Filed, Known, NewProject, Owner, Project};
use std::sync::Arc;

pub struct Vault {
    store: mdoc_vault::Vault,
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
}

impl Vault {
    /// The Vault in folder `root`, sealed with `key` (32 bytes), created
    /// if needed. A folder sealed with another key is refused, and nothing
    /// is written to it.
    pub fn open(root: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        let key = vault_key(&key)?;
        Ok(Arc::new(Self {
            store: mdoc_vault::Vault::open(root, &key)?,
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

    /// The names of the Projects and Unfiled documents whose record of what
    /// left was damaged or gone, each told once.
    pub fn lost_copies(&self) -> Vec<String> {
        self.store.lost_copies()
    }

    /// The names of the Projects and Unfiled documents whose names were lost
    /// and are built again from the documents, each told once.
    pub fn lost_names(&self) -> Vec<String> {
        self.store.lost_names()
    }

    /// The titles of the documents that a Forget couldn't reach, as they don't
    /// open, each told once: the person comes back when one opens again.
    pub fn missed_by_forget(&self) -> Vec<String> {
        self.store.missed_by_forget()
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
        let names = project_names(&mut self.store.known(&Owner::Project(id.clone()))?);
        let always = (project.lists.always.iter())
            .map(|entry| ListedWording {
                wording: entry.wording.clone(),
                category: entry.category().into(),
            })
            .collect();
        Ok(ProjectPage {
            documents: document_infos(self.store.documents_in(Some(&id))),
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
        let project = self.store.project(&project_id)?;
        let listed = false;
        let change = match (always, project.lists.always_for(&wording).cloned()) {
            (true, Some(entry)) => ProjectChange::Always { entry, listed },
            (false, _) if project.lists.never_has(&wording) => {
                ProjectChange::Never { wording, listed }
            }
            _ => return Ok(self.project_info(&project)),
        };
        let project = self.store.update_project(&project_id, |project| {
            change.apply(project);
        })?;
        Ok(self.project_info(&project))
    }

    pub fn create_project(&self, name: String) -> Result<ProjectInfo, CoreError> {
        let name = project_name(&name)?;
        let project = self.store.create_project(NewProject {
            name,
            ..NewProject::default()
        })?;
        Ok(self.project_info(&project))
    }

    /// Rename Project `id`; its documents keep their titles.
    pub fn rename_project(&self, id: String, name: String) -> Result<ProjectInfo, CoreError> {
        let name = project_name(&name)?;
        let project = self.store.update_project(&id, |project| {
            ProjectChange::Name(name).apply(project);
        })?;
        Ok(self.project_info(&project))
    }

    /// Deletes Project `id` with its own AI Replies, and its documents, or
    /// moves them to Unfiled, as it was asked about: `members` its documents,
    /// `unreadable_documents` too, and `replies` its own (`replies_of_project`). False, with nothing
    /// deleted, when it holds others by now.
    pub fn delete_project_with(
        &self,
        id: String,
        documents: ProjectDocuments,
        members: Vec<String>,
        replies: Vec<String>,
    ) -> Result<bool, CoreError> {
        let asked = Some((&members[..], &replies[..]));
        Ok((self.store).discard_project(&id, documents.into(), asked)?)
    }

    /// The ids of Project `id`'s own AI Replies, deleted with it whatever
    /// becomes of its documents.
    pub fn replies_of_project(&self, id: String) -> Vec<String> {
        self.store.replies_of_project(&id)
    }

    /// Every document, most recently updated first.
    pub fn documents(&self) -> Vec<DocumentInfo> {
        document_infos(self.store.documents())
    }

    /// The documents of Project `id` that don't open, as they were last read:
    /// they are deleted with it, and keep its other documents from leaving.
    pub fn unreadable_documents(&self, id: String) -> Vec<DocumentInfo> {
        document_infos(self.store.unopened_in(Some(&id)))
    }

    /// The Unfiled documents that don't open, and those that nobody can say the
    /// Project of, which have no title: they keep every Project's documents from
    /// leaving until they are deleted (`delete_document`).
    pub fn unreadable_unfiled(&self) -> Vec<DocumentInfo> {
        document_infos(self.store.unopened_in(None))
    }

    /// Unfiled documents, most recently updated first.
    pub fn unfiled(&self) -> Vec<DocumentInfo> {
        document_infos(self.store.documents_in(None))
    }

    pub fn document(&self, id: String) -> Result<DocumentInfo, CoreError> {
        let document = self.store.document(&id)?;
        Ok(document_info(DocumentSummary::of(&document)))
    }

    /// Rename…: document `id`'s title, trimmed. A new document becomes an
    /// ordinary one: its title stops following its first line. A document
    /// open in a `DocumentSession` is renamed there instead
    /// (`rename_in_vault`): its next save would find this change made
    /// elsewhere.
    pub fn rename_document(&self, id: String, title: String) -> Result<DocumentInfo, CoreError> {
        let title = document_title(&title)?;
        let document = self.store.update_document(&id, |document| {
            document.title = title;
            if document.origin == mdoc_vault::DocumentOrigin::New {
                document.origin = mdoc_vault::DocumentOrigin::Ordinary;
            }
        })?;
        Ok(document_info(DocumentSummary::of(&document)))
    }

    /// Delete document `id`, with its original and its AI Replies.
    pub fn delete_document(&self, id: String) -> Result<(), CoreError> {
        self.delete_documents(vec![id])
    }

    /// Unfiled's multi-select delete: all of `ids`, or none.
    pub fn delete_documents(&self, ids: Vec<String>) -> Result<(), CoreError> {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        self.store.discard_documents(&ids, |_| true)?;
        Ok(())
    }

    /// Move document `id` into Project `project_id`, or Unfiled for `None`:
    /// its names go with it, under the numbers they have, and the Project it
    /// left keeps what it knows. A move back is one more move. A document open
    /// in a `DocumentSession` is moved there (`move_in_vault`).
    pub fn move_document(
        &self,
        id: String,
        project_id: Option<String>,
    ) -> Result<DocumentMove, CoreError> {
        let filed = (self.store).file_document(&id, None, project_id.as_deref())?;
        self.moved(filed)
    }

    pub(crate) fn store(&self) -> &mdoc_vault::Vault {
        &self.store
    }

    /// What a move tells the app.
    pub(crate) fn moved(&self, filed: Filed) -> Result<DocumentMove, CoreError> {
        let left = filed.from.map(|id| self.store.project(&id)).transpose()?;
        Ok(DocumentMove {
            document: document_info(DocumentSummary::of(&filed.document)),
            project: filed.project.as_ref().map(|p| self.project_info(p)),
            left: left.as_ref().map(|p| self.project_info(p)),
        })
    }

    pub(crate) fn project_info(&self, project: &Project) -> ProjectInfo {
        ProjectInfo {
            documents: self.store.documents_in(Some(&project.id)).len() as u64,
            ..summary_info(&mdoc_vault::ProjectSummary::of(project))
        }
    }
}

/// What lists read of a Vault handle: the app's (`mdoc_vault::Vault`) or
/// the Restore extension's (`mdoc_vault::ReplyHandle`).
pub(crate) trait Reads {
    fn projects(&self) -> Vec<mdoc_vault::ProjectSummary>;
    fn documents(&self) -> Vec<DocumentSummary>;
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

fn document_infos(summaries: Vec<DocumentSummary>) -> Vec<DocumentInfo> {
    summaries.into_iter().map(document_info).collect()
}

/// As lists show it: the counts its last save recorded.
fn document_info(summary: DocumentSummary) -> DocumentInfo {
    let counts = summary.counts.unwrap_or_default();
    DocumentInfo {
        phase: DocumentPhase::of(summary.scanned, counts.proposed),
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

/// The names that show as themselves, each with the words of all it is one
/// with.
fn project_names(known: &mut Known) -> Vec<ProjectName> {
    let project = known.project();
    let roots = (project.names.iter()).filter(|(_, name)| name.into.is_none());
    let row = |(number, name): (_, &mdoc_pii::rules::Name)| ProjectName {
        alias: format!("{}_{number}", name.label),
        category: name.category.into(),
        originals: project.words_of(&project.names.group(number)),
    };
    let named = |row: &ProjectName| !row.originals.is_empty();
    roots.map(row).filter(named).collect()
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
pub(crate) fn project_name(name: &str) -> Result<String, CoreError> {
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
