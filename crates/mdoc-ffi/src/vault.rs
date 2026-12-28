//! The bindings of the core's Vault (`mdoc_session::vault`): its records,
//! and the objects the app and the Restore extension hold.
use crate::{
    CoreError,
    document_session::{Category, DocumentOrigin, DocumentPhase},
    text::RestoredReply,
};
pub use mdoc_session::{
    DocumentInfo, DocumentMove, DocumentSourceKind, ListedWording, OriginalFile, ProjectDocuments,
    ProjectInfo, ProjectName, ProjectPage, ReplyChoice, ReplyInfo, ReplyOwner, SavedReply,
    SharedFrom, TableName, TableRefusal,
};
use mdoc_session::{ReplyVault as CoreReplyVault, Vault as CoreVault};
use std::sync::Arc;

/// The Restore extension's handle on the Vault: it reads the Projects and
/// documents and saves new replies, and writes nothing else. It never
/// writes the manifest, not even one it finds stale or missing; the app
/// takes a reply in through `Vault::refresh`.
#[derive(uniffi::Object)]
pub struct ReplyVault(pub(crate) Arc<CoreReplyVault>);
/// The encrypted Vault: the core's `Vault`.
#[derive(uniffi::Object)]
pub struct Vault(pub(crate) Arc<CoreVault>);

/// The file family a Document was made from (#1091, source kind); named
/// apart from both apps' own `SourceKind`, which Swift's tests would find
/// ambiguous.
#[uniffi::remote(Enum)]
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
#[uniffi::remote(Record)]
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
#[uniffi::remote(Record)]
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
#[uniffi::remote(Record)]
pub struct ProjectName {
    pub alias: String,
    pub category: Category,
    /// The primary wording first.
    pub originals: Vec<String>,
}

/// A wording on a Project's Always list, with the category scans propose
/// it in.
#[uniffi::remote(Record)]
pub struct ListedWording {
    pub wording: String,
    pub category: Category,
}

/// A Project page's data: the Project, its documents (most recently
/// updated first), its names that still restore, and its Always and Never
/// lists.
#[uniffi::remote(Record)]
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
#[uniffi::remote(Enum)]
pub enum ProjectDocuments {
    /// Each becomes Unfiled with the names its text uses and its replies;
    /// the Project's own AI Replies are deleted with it.
    MoveToUnfiled,
    Delete,
}

/// Where a move left a document.
#[uniffi::remote(Record)]
pub struct DocumentMove {
    /// Its text was rewritten in the aliases it has there.
    pub document: DocumentInfo,
    /// `None`: Unfiled.
    pub project: Option<ProjectInfo>,
    /// The Project it left, which keeps its names; `None`: it was Unfiled.
    pub left: Option<ProjectInfo>,
}

/// One name of a Project.
#[uniffi::remote(Record)]
pub struct TableName {
    /// Its number.
    pub id: String,
    /// Its own, also while it shows as the one it was combined into.
    pub alias: String,
    pub category: Category,
    /// Its words in the Project's documents: first those it goes by, the
    /// fullest first.
    pub wordings: Vec<String>,
    /// How many of `wordings` it goes by; the others stand only where the
    /// user put them under it.
    pub called: u64,
    /// The name it was combined into, which it shows as.
    pub merged_into: Option<String>,
}

/// Why the names refused an action: it changed nothing. Named apart from
/// the app's own `NameRefusal`, which Swift's tests would find ambiguous.
#[uniffi::remote(Error)]
pub enum TableRefusal {
    NoLabel,
    KnownWord,
    /// Combine across categories: `category` is the other name's.
    OtherCategory {
        category: Category,
    },
    /// The name changed under the action: combined, forgotten or gone.
    Changed,
    /// The Project is gone.
    Gone,
    /// Reading or writing the names failed.
    Store {
        message: String,
    },
}

/// What a document keeps of its Source Original beside its bytes.
#[uniffi::remote(Record)]
pub struct OriginalFile {
    /// The file name it was imported from, without its folder.
    pub file_name: String,
    /// Its length in bytes.
    pub length: u64,
    /// Kept locked, as imported: viewing it asks for the
    /// password again.
    pub password_protected: bool,
    /// The import's warning, as shown when it was imported.
    pub import_warning: Option<String>,
    /// What else the Markdown leaves out, counted.
    pub left_out: Option<String>,
}

/// Where the text a reply answers was shared from.
#[uniffi::remote(Enum)]
pub enum SharedFrom {
    /// A Project as a whole: its page.
    Project { id: String },
    /// A document: its Project's when it is in one, else Unfiled.
    Document { id: String },
}

/// Whose a saved reply is: what it restores with.
#[uniffi::remote(Enum)]
pub enum ReplyOwner {
    /// It restores with the Project's names.
    Project { id: String },
    /// An Unfiled document's when saved: it restores with the document's
    /// own names while Unfiled and its Project's once moved into one.
    Document { id: String },
}

/// A saved reply as lists show it; no text.
#[uniffi::remote(Record)]
pub struct ReplyInfo {
    pub id: String,
    pub owner: ReplyOwner,
    pub title: String,
    /// The app it came from, when known.
    pub source_app: Option<String>,
    /// Seconds since the Unix epoch.
    pub created: u64,
}

/// A saved reply with its text as received: aliases, not restored text.
#[uniffi::remote(Record)]
pub struct SavedReply {
    pub info: ReplyInfo,
    pub markdown: String,
}

/// A name an alias may be given in one saved reply (#1785), and the words it
/// reads as there.
#[uniffi::remote(Record)]
pub struct ReplyChoice {
    pub name: String,
    pub wording: String,
}

#[uniffi::export]
impl Vault {
    /// The Vault in folder `root`, sealed with `key` (32 bytes), created
    /// if needed. A folder sealed with another key is refused, and nothing
    /// is written to it.
    #[uniffi::constructor]
    pub fn open(root: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        CoreVault::open(root, key).map(|it| Arc::new(Self(it)))
    }

    /// Take in what another handle wrote (the Restore extension's
    /// replies); true when anything changed.
    pub fn refresh(&self) -> Result<bool, CoreError> {
        self.0.refresh()
    }

    /// Object files that do not open: damaged, or sealed with another key.
    pub fn unreadable(&self) -> u64 {
        self.0.unreadable()
    }

    /// The names of the Projects and Unfiled documents whose names were lost
    /// and are built again from the documents, each told once.
    pub fn lost_names(&self) -> Vec<String> {
        self.0.lost_names()
    }

    /// The titles of the documents that a Forget couldn't reach, as they don't
    /// open, each told once: the person comes back when one opens again.
    pub fn missed_by_forget(&self) -> Vec<String> {
        self.0.missed_by_forget()
    }

    /// The names of the Projects and Unfiled documents whose record of what
    /// left was damaged or gone, each told once.
    pub fn lost_copies(&self) -> Vec<String> {
        self.0.lost_copies()
    }

    /// Every Project, pinned first, then most recently updated.
    pub fn projects(&self) -> Vec<ProjectInfo> {
        self.0.projects()
    }

    pub fn project(&self, id: String) -> Result<ProjectInfo, CoreError> {
        self.0.project(id)
    }

    /// A Project page: the Project, its documents and its names.
    pub fn project_page(&self, id: String) -> Result<ProjectPage, CoreError> {
        self.0.project_page(id)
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
        self.0.remove_listed(project_id, wording, always)
    }

    pub fn create_project(&self, name: String) -> Result<ProjectInfo, CoreError> {
        self.0.create_project(name)
    }

    /// Rename Project `id`; its documents keep their titles.
    pub fn rename_project(&self, id: String, name: String) -> Result<ProjectInfo, CoreError> {
        self.0.rename_project(id, name)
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
        (self.0).delete_project_with(id, documents, members, replies)
    }

    /// The ids of Project `id`'s own AI Replies, deleted with it whatever
    /// becomes of its documents.
    pub fn replies_of_project(&self, id: String) -> Vec<String> {
        self.0.replies_of_project(id)
    }

    /// Every document, most recently updated first.
    pub fn documents(&self) -> Vec<DocumentInfo> {
        self.0.documents()
    }

    /// The documents of Project `id` that don't open, as they were last read:
    /// they are deleted with it, and keep its other documents from leaving.
    pub fn unreadable_documents(&self, id: String) -> Vec<DocumentInfo> {
        self.0.unreadable_documents(id)
    }

    /// The Unfiled documents that don't open, and those that nobody can say the
    /// Project of, which have no title: they keep every Project's documents from
    /// leaving until they are deleted (`delete_document`).
    pub fn unreadable_unfiled(&self) -> Vec<DocumentInfo> {
        self.0.unreadable_unfiled()
    }

    /// Unfiled documents, most recently updated first.
    pub fn unfiled(&self) -> Vec<DocumentInfo> {
        self.0.unfiled()
    }

    pub fn document(&self, id: String) -> Result<DocumentInfo, CoreError> {
        self.0.document(id)
    }

    /// Rename…: document `id`'s title, trimmed. A new document becomes an
    /// ordinary one: its title stops following its first line. A document
    /// open in a `DocumentSession` is renamed there instead
    /// (`rename_in_vault`): its next save would find this change made
    /// elsewhere.
    pub fn rename_document(&self, id: String, title: String) -> Result<DocumentInfo, CoreError> {
        self.0.rename_document(id, title)
    }

    /// Delete document `id`, with its original and its AI Replies.
    pub fn delete_document(&self, id: String) -> Result<(), CoreError> {
        self.0.delete_document(id)
    }

    /// Unfiled's multi-select delete: all of `ids`, or none.
    pub fn delete_documents(&self, ids: Vec<String>) -> Result<(), CoreError> {
        self.0.delete_documents(ids)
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
        self.0.move_document(id, project_id)
    }
}

#[uniffi::export]
impl Vault {
    /// Project `project_id`'s names, in the order they were made.
    pub fn project_names(&self, project_id: String) -> Result<Vec<TableName>, TableRefusal> {
        self.0.project_names(project_id)
    }

    /// The names that stand in Project `project_id`'s documents, as they were
    /// last saved: the list shows the others as Unused.
    pub fn names_in_use(&self, project_id: String) -> Result<Vec<String>, TableRefusal> {
        self.0.names_in_use(project_id)
    }
    /// `label`: what stands before the name's number. `seen`, here and below:
    /// the names it is about, as the list showed them; `Changed` once one is
    /// another.
    pub fn rename_name(
        &self,
        project_id: String,
        name: String,
        label: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        self.0.rename_name(project_id, name, label, seen)
    }

    /// The alias that `rename_name` would give the name, or why it would
    /// refuse. Nothing changes.
    pub fn renamed(
        &self,
        project_id: String,
        name: String,
        label: String,
    ) -> Result<String, TableRefusal> {
        self.0.renamed(project_id, name, label)
    }

    /// The name's, and that of all combined into it.
    pub fn set_name_category(
        &self,
        project_id: String,
        name: String,
        category: Category,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        self.0.set_name_category(project_id, name, category, seen)
    }

    pub fn merge_name(
        &self,
        project_id: String,
        name: String,
        into: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        self.0.merge_name(project_id, name, into, seen)
    }

    pub fn separate_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        self.0.separate_name(project_id, name, seen)
    }

    /// The words of the name, and of all it is one with, go for good. `seen`:
    /// all of them, as the list showed them when Forget was asked.
    pub fn forget_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<TableName>,
    ) -> Result<(), TableRefusal> {
        self.0.forget_name(project_id, name, seen)
    }
}

#[uniffi::export]
impl Vault {
    /// The documents already made from the file at `path`, most recently
    /// updated first: a repeated import offers to open one instead.
    /// They are found by the bytes an import keeps (a photo's
    /// without its metadata), whatever the file is called now.
    pub fn documents_from_source(&self, path: String) -> Result<Vec<DocumentInfo>, CoreError> {
        self.0.documents_from_source(path)
    }

    /// What document `id` keeps of its original; `None` for one pasted,
    /// begun in mdoc, or made from pages picked together.
    pub fn original(&self, id: String) -> Result<Option<OriginalFile>, CoreError> {
        self.0.original(id)
    }

    /// Write document `id`'s original, decrypted, into `folder` under the
    /// name it was imported with, and return its path: the viewing copy
    /// the platform viewers need. `folder` is the app's own, private and
    /// out of backups, outside the Vault; the app wipes it when the view
    /// closes and at launch. A damaged original writes nothing.
    pub fn copy_original(&self, id: String, folder: String) -> Result<String, CoreError> {
        self.0.copy_original(id, folder)
    }

    /// Document `id`'s original, decrypted, in memory: for one of at most
    /// 16 MiB, which the app views without a copy on disk.
    pub fn original_bytes(&self, id: String) -> Result<Vec<u8>, CoreError> {
        self.0.original_bytes(id)
    }
}

#[uniffi::export]
impl Vault {
    /// Save `markdown`, an AI reply as received, for the place its text was
    /// shared from: a Project's, or an Unfiled document's. Each alias in it
    /// is bound to the person it names there now. A blank reply or title
    /// is refused.
    pub fn save_reply(
        &self,
        shared_from: SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: String,
    ) -> Result<ReplyInfo, CoreError> {
        self.0.save_reply(shared_from, title, source_app, markdown)
    }

    /// `markdown` restored as `save_reply` would restore it if saved now,
    /// to show it before it is saved.
    pub fn restore_text(
        &self,
        shared_from: SharedFrom,
        markdown: String,
    ) -> Result<RestoredReply, CoreError> {
        self.0.restore_text(shared_from, markdown)
    }

    /// A Project's replies, newest first: its own and those of the
    /// documents in it now.
    pub fn project_replies(&self, project_id: String) -> Vec<ReplyInfo> {
        self.0.project_replies(project_id)
    }

    /// The replies an Unfiled document's text had, newest first; they stay
    /// its own after it moves into a Project.
    pub fn document_replies(&self, document_id: String) -> Vec<ReplyInfo> {
        self.0.document_replies(document_id)
    }

    pub fn reply(&self, id: String) -> Result<SavedReply, CoreError> {
        self.0.reply(id)
    }

    /// Saved reply `id` restored with the people it named when saved, as
    /// they are now: a forgotten one stays an alias.
    pub fn restore_reply(&self, id: String) -> Result<RestoredReply, CoreError> {
        self.0.restore_reply(id)
    }

    /// Whom an alias of saved reply `id` that reads nobody may mean.
    pub fn reply_choices(&self, id: String) -> Result<Vec<ReplyChoice>, CoreError> {
        self.0.reply_choices(id)
    }

    /// `alias` means `name` in saved reply `id` alone, wherever it reads
    /// nobody there; the reply read so. Refused for a name that is gone.
    pub fn assign_reply_alias(
        &self,
        id: String,
        alias: String,
        name: String,
    ) -> Result<RestoredReply, CoreError> {
        self.0.assign_reply_alias(id, alias, name)
    }

    pub fn delete_reply(&self, id: String) -> Result<(), CoreError> {
        self.0.delete_reply(id)
    }

    /// Saved reply `id` as lists show it, from the manifest; `None` once it
    /// is deleted: a promoted document's way back reads so.
    pub fn reply_info(&self, id: String) -> Option<ReplyInfo> {
        self.0.reply_info(id)
    }

    /// Promote to Document (#1091 Decision 3): a new document in saved
    /// reply `id`'s place (its Project, or Unfiled for an Unfiled
    /// document's reply) whose text is the reply restored as it restores
    /// now, real names back. It is not reviewed, has no original, and
    /// names the reply (`DocumentSession::from_reply`); the reply stays.
    /// Nothing is written when the reply or its place is gone.
    pub fn promote_reply(&self, id: String) -> Result<DocumentInfo, CoreError> {
        self.0.promote_reply(id)
    }
}

#[uniffi::export]
impl ReplyVault {
    /// The Vault in folder `root`, which the app made, sealed with `key`
    /// (32 bytes), for the Restore extension. A missing folder or another
    /// key is refused, and nothing is written.
    #[uniffi::constructor]
    pub fn open(root: String, key: Vec<u8>) -> Result<Arc<Self>, CoreError> {
        CoreReplyVault::open(root, key).map(|it| Arc::new(Self(it)))
    }

    /// Take in what the app wrote since; true when anything changed.
    pub fn refresh(&self) -> Result<bool, CoreError> {
        self.0.refresh()
    }

    /// Every Project, pinned first, then most recently updated.
    pub fn projects(&self) -> Vec<ProjectInfo> {
        self.0.projects()
    }

    /// A Project's documents, most recently updated first.
    pub fn documents_in(&self, project_id: String) -> Vec<DocumentInfo> {
        self.0.documents_in(project_id)
    }

    /// Unfiled documents, most recently updated first.
    pub fn unfiled(&self) -> Vec<DocumentInfo> {
        self.0.unfiled()
    }

    /// `Vault::save_reply`: only the reply's file is written.
    pub fn save_reply(
        &self,
        shared_from: SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: String,
    ) -> Result<ReplyInfo, CoreError> {
        self.0.save_reply(shared_from, title, source_app, markdown)
    }

    /// `Vault::restore_text`.
    pub fn restore_text(
        &self,
        shared_from: SharedFrom,
        markdown: String,
    ) -> Result<RestoredReply, CoreError> {
        self.0.restore_text(shared_from, markdown)
    }

    /// Where `markdown` was most likely shared from: the places that can say
    /// most of the names in it. More than one is a tie for the user to pick.
    pub fn reply_places(&self, markdown: String) -> Result<Vec<SharedFrom>, CoreError> {
        self.0.reply_places(markdown)
    }

    /// `Vault::project_replies`.
    pub fn project_replies(&self, project_id: String) -> Vec<ReplyInfo> {
        self.0.project_replies(project_id)
    }

    /// `Vault::document_replies`.
    pub fn document_replies(&self, document_id: String) -> Vec<ReplyInfo> {
        self.0.document_replies(document_id)
    }

    pub fn reply(&self, id: String) -> Result<SavedReply, CoreError> {
        self.0.reply(id)
    }

    /// `Vault::restore_reply`.
    pub fn restore_reply(&self, id: String) -> Result<RestoredReply, CoreError> {
        self.0.restore_reply(id)
    }
}
