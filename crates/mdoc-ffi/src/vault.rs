//! The bindings of the core's Vault (`mdoc_session::vault`): its records,
//! and the objects the app and the Restore extension hold.
use crate::{
    CoreError,
    document_session::{Category, DocumentOrigin, DocumentPhase},
    text::RestoredReply,
};
pub use mdoc_session::{
    DocumentInfo, DocumentMove, DocumentSourceKind, ForgottenThere, ListedWording, MoveAnswer,
    OriginalFile, ProjectDocuments, ProjectInfo, ProjectName, ProjectPage, Readiness, ReplyChoice,
    ReplyInfo, ReplyOwner, SavedReply, SharedFrom, TableName, TableRefusal,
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
    /// The primary wording first, the one restore puts back.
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
    /// For `undo_move`, while this handle lives.
    pub undo: u64,
    /// It took apart names merged where it came from: the place it joined
    /// holds them apart, and they can be merged again there (#1527
    /// Decision 21).
    pub apart: bool,
}

/// What a move answers.
#[uniffi::remote(Enum)]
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

/// A name the document restores, forgotten where it goes.
#[uniffi::remote(Record)]
pub struct ForgottenThere {
    pub id: String,
    /// Its fullest wording, else its alias.
    pub text: String,
}

/// Whether a document may leave for an AI now (#1091 Decision 19).
#[uniffi::remote(Enum)]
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

/// One name of a Project's table.
#[uniffi::remote(Record)]
pub struct TableName {
    pub id: String,
    pub alias: String,
    pub category: Category,
    /// The alias was chosen, not given.
    pub custom: bool,
    /// The wordings it stands for, not erased, the first one restore puts
    /// back first; none once forgotten.
    pub wordings: Vec<String>,
    /// The name it is linked into, which it shows as (Decision 15).
    pub merged_into: Option<String>,
    pub forgotten: bool,
}

/// Why the names refused an action: it changed nothing. Named apart from
/// the app's own `NameRefusal`, which Swift's tests would find ambiguous.
#[uniffi::remote(Error)]
pub enum TableRefusal {
    /// Another name holds the alias, or held it (Decision 27).
    AliasHeld {
        alias: String,
        by: String,
    },
    InvalidAlias,
    /// A custom alias that reads as a generated one, or holds one.
    GeneratedAlias,
    /// Merge across categories: `category` is the other name's.
    OtherCategory {
        category: Category,
    },
    /// The name changed under the action: merged, forgotten, gone or in
    /// one group already.
    Changed,
    /// The Project is gone.
    Gone,
    /// Reading or writing the table failed.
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
    /// Kept locked, as imported (Decision 23): viewing it asks for the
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

/// A name an alias may be given in one saved reply (#1785): a live group of
/// the reply's table, under the wording it restores as.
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

    /// Delete Project `id`, first moving its documents to Unfiled, which
    /// deletes the Project's own AI Replies, or deleting them with theirs.
    /// A delete stopped part way is finished by deleting again.
    pub fn delete_project(&self, id: String, documents: ProjectDocuments) -> Result<(), CoreError> {
        self.0.delete_project(id, documents)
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

    /// Unfiled's multi-select delete: each of `ids`, in order; the first
    /// that fails stops it, and the ones before it stay deleted.
    pub fn delete_documents(&self, ids: Vec<String>) -> Result<(), CoreError> {
        self.0.delete_documents(ids)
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
        self.0.move_document(id, project_id, agreed)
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
        self.0.move_document_to_new_project(id, name)
    }

    /// Undo of a move (`DocumentMove::undo`): the document moves back and
    /// its names take their old aliases there. The names the move added
    /// where it went stay in that table. Asks as `move_document` does, and
    /// can then still be undone.
    pub fn undo_move(&self, undo: u64, agreed: Vec<String>) -> Result<MoveAnswer, CoreError> {
        self.0.undo_move(undo, agreed)
    }

    /// Whether document `id` may leave for an AI now, checked against its
    /// Project's names as they are now.
    pub fn readiness(&self, id: String) -> Result<Readiness, CoreError> {
        self.0.readiness(id)
    }

    /// Copy for AI's text of document `id` as saved, refused unless it is
    /// Ready now and not excluded from AI: what the apps' Copy for AI and
    /// Share send, as text and as a file. Called at the exit only: the
    /// aliases it carries are recorded (`Vault::exit`, #1955 decision 7),
    /// never the text.
    pub fn text_for_ai(&self, id: String) -> Result<String, CoreError> {
        self.0.text_for_ai(id)
    }

    /// The name of the `.md` file Share sends for document `id`, and so of
    /// the share sheet's subject and preview title: a neutral name,
    /// "Document 3 – 2026-11-25.md" (`mdoc_vault::Vault::share_name`), with
    /// nothing of its stored title, which may hold a name nobody reviewed
    /// (#1205). It goes with [`Self::text_for_ai`]'s text, which decides
    /// whether anything leaves.
    pub fn share_file_name(&self, id: String) -> Result<String, CoreError> {
        self.0.share_file_name(id)
    }
}

#[uniffi::export]
impl Vault {
    /// Project `project_id`'s names, forgotten ones too, in the order they
    /// were made.
    pub fn project_names(&self, project_id: String) -> Result<Vec<TableName>, TableRefusal> {
        self.0.project_names(project_id)
    }

    /// The names Project `project_id`'s documents refer to, as their last
    /// saves recorded them (#1527 Decision 34), sorted: the list shows a
    /// group of none of them as Unused.
    pub fn names_in_use(&self, project_id: String) -> Result<Vec<String>, TableRefusal> {
        self.0.names_in_use(project_id)
    }

    pub fn rename_name(
        &self,
        project_id: String,
        name: String,
        alias: String,
    ) -> Result<(), TableRefusal> {
        self.0.rename_name(project_id, name, alias)
    }

    /// The name and every name whose links pass through it (Decision 47).
    pub fn set_name_category(
        &self,
        project_id: String,
        name: String,
        category: Category,
    ) -> Result<(), TableRefusal> {
        self.0.set_name_category(project_id, name, category)
    }

    pub fn merge_name(
        &self,
        project_id: String,
        name: String,
        into: String,
    ) -> Result<(), TableRefusal> {
        self.0.merge_name(project_id, name, into)
    }

    pub fn unmerge_name(&self, project_id: String, name: String) -> Result<(), TableRefusal> {
        self.0.unmerge_name(project_id, name)
    }

    /// Erases the wordings of the name and of each name whose links pass
    /// through it (Decision 16). `seen`: the ids of that group as the list
    /// showed it when Forget was asked; `Changed` when it is not that now,
    /// checked under the write lock (ADR 0130).
    pub fn forget_name(
        &self,
        project_id: String,
        name: String,
        seen: Vec<String>,
    ) -> Result<(), TableRefusal> {
        self.0.forget_name(project_id, name, seen)
    }

    /// Reads the Project's table as stored: true when another handle (the
    /// Restore extension, another window) changed it since, so the list
    /// reads it again (Decision 35).
    pub fn reload_names(&self, project_id: String) -> Result<bool, TableRefusal> {
        self.0.reload_names(project_id)
    }
}

#[uniffi::export]
impl Vault {
    /// The documents already made from the file at `path`, most recently
    /// updated first: a repeated import offers to open one instead
    /// (Decision 7). They are found by the bytes an import keeps (a photo's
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

    /// `Vault::reply_choices`: the names `alias`, as written in saved reply
    /// `id`, may be given there; none forgotten, merged away or another
    /// Project's.
    pub fn reply_choices(&self, id: String, alias: String) -> Result<Vec<ReplyChoice>, CoreError> {
        self.0.reply_choices(id, alias)
    }

    /// `Vault::assign_reply_alias`: `alias` reads `name` in saved reply
    /// `id` alone wherever it restored no one there; the reply restored
    /// so. Refused for a name `reply_choices` does not offer, or an alias
    /// that restores someone already; nothing is written then.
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

    /// `Vault::reply_places`: where `markdown` was most likely shared
    /// from, by the exit records; more than one is a tie for the user to pick.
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
