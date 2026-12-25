//! The Vault: mdoc's one encrypted store (ADR 0125, #1091 Decisions 10–21).
//! A folder of sealed object files under an injected 256-bit key, with a
//! manifest that only caches their summaries:
//!
//! ```text
//! <vault root>/
//!   .lock                    advisory lock, held only for a write
//!   manifest.enc             cache of summaries
//!   user-lists.enc           user-wide Always and Never lists
//!   device.enc               this device's id and the numbers it gave
//!   projects/<id>.enc        Project record
//!   docs/<id>/doc.enc        Document record
//!   docs/<id>/original.enc   the Document's Source Original, as imported
//!   docs/<id>/records.enc    the copies that left it: the aliases in each and whose they were
//!   replies/<id>.enc         AI Reply record
//!   activity/<id>.enc        a Project's AI activity, by the Project's id
//!   names/<id>.enc           the names of a Project or an Unfiled Document, by its id
//!   records/<id>.enc         the copies that left a Project, by its id
//!   commit.enc               a commit of several records, until it is finished
//!   commit/<kind>-<id>.enc   a record a commit stages, until it is published
//!   staging/.import-*        an import sealed, not yet published
//! ```
//!
//! The caller supplies the key; this crate never asks the OS for one.
//!
//! No AI text is stored: [`Vault::let_out`] makes it of a Document's Markdown
//! each time, checked by its Project's names as they are then.
// Windows writes the commit through `MoveFileExW` (vault::commit::durable).
#![cfg_attr(not(windows), forbid(unsafe_code))]

mod clock;
mod device;
mod disk;
mod manifest;
mod original;
mod records;
pub mod recovery;
mod seal;
#[cfg(feature = "test-support")]
pub mod test_support;
mod vault;
mod version;

#[cfg(all(debug_assertions, feature = "headless-renders"))]
pub use clock::{pin_clock_for_renders, stamp_for_renders, time_for_renders};
#[cfg(feature = "test-support")]
pub use disk::skip_disk_sync;
pub use original::{OriginalReader, source_sha256};
pub use records::{
    Colour, Document, DocumentOrigin, DocumentSummary, Given, NewDocument, NewProject, Original,
    OriginalInfo, Owner, Project, ProjectSummary, Reply, ReplyOwner, ReplySummary, ReviewCounts,
    SharedFrom, SourceKind, UserLists,
};
pub use vault::{
    ACTIVITY_KEPT, Acted, AiActivity, AiEvent, Delivered, Exported, Fault, FaultHook, Filed,
    Handed, Known, ManifestCheck, NewDelivery, ORIGINALS, Offered, ProjectDocuments, ReplyHandle,
    Stage, StagedImport, Unsaved, Vault, WriteStep,
};
pub use version::Version;

use std::io;

/// What a sealed file holds; its byte is authenticated with the id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Manifest,
    Project,
    Document,
    Reply,
    UserLists,
    /// A Source Original's file key, sealed at the head of `original.enc`.
    Original,
    /// A Project's AI activity (`activity/<project id>.enc`).
    Activity,
    /// A table of names (`names/<owner id>.enc`).
    Names,
    /// What a commit of several records publishes (`commit.enc`).
    Commit,
    /// A Document's exit records (`docs/<id>/records.enc`), its own
    /// table's too while Unfiled.
    Records,
    /// The exit records made under a Project (`records/<id>.enc`).
    ProjectRecords,
    /// This device's id and the numbers it gave (`device.enc`).
    Device,
}

impl ObjectKind {
    /// The header byte.
    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::Manifest => 1,
            Self::Project => 2,
            Self::Document => 3,
            Self::Reply => 4,
            Self::UserLists => 5,
            Self::Original => 6,
            Self::Activity => 7,
            Self::Names => 8,
            Self::Commit => 9,
            Self::Records => 10,
            Self::ProjectRecords => 11,
            Self::Device => 12,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Manifest => "manifest",
            Self::Project => "Project",
            Self::Document => "Document",
            Self::Reply => "AI Reply",
            Self::UserLists => "user-wide lists",
            Self::Original => "original",
            Self::Activity => "AI activity",
            Self::Names => "names",
            Self::Commit => "commit",
            Self::Records => "exit records",
            Self::ProjectRecords => "Project exit records",
            Self::Device => "device",
        }
    }
}

impl std::fmt::Display for ObjectKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("Could not read or write the Vault: {0}")]
    Io(#[from] io::Error),
    /// Nothing in the Vault opens with this key, and it holds objects.
    #[error("The Vault was sealed with a different key.")]
    WrongKey,
    #[error("Invalid id.")]
    InvalidId,
    #[error("No {kind} with id {id}.")]
    NotFound { kind: ObjectKind, id: String },
    #[error("The {kind} {id} is damaged or was saved with a different key.")]
    Damaged { kind: ObjectKind, id: String },
    /// A move into the Project, or into Unfiled, the document is in.
    #[error("The document is there already.")]
    AlreadyThere,
    /// Copy for AI, Share, the shelf or MCP asked for a Document marked
    /// "exclude from AI".
    #[error("The document is excluded from AI.")]
    ExcludedFromAi,
    /// A viewing copy's name is not a bare file name, or its folder is
    /// inside the Vault's.
    #[error("A copy of an original needs a bare file name in a folder outside the Vault.")]
    InvalidCopyTarget,
    /// Export Project… was pointed at a folder inside the Vault.
    #[error("Documents can't be exported into the Vault's own folder.")]
    ExportInsideVault,
    /// A record sealed larger than the Vault reads back; nothing was written.
    #[error("The {kind} {id} is too large to store.")]
    TooLarge { kind: ObjectKind, id: String },
    /// A write for the document as it was in one place found it moved:
    /// another handle moved it since; nothing was written (#1706).
    #[error("Another window or app moved the document since it opened.")]
    Moved,
    /// A write for the document at one revision found another write
    /// since, by another handle or app; nothing was written (#1706).
    #[error("Another window or app changed the document since it opened.")]
    Changed,
    /// The rules of names refuse it; nothing was written.
    #[error("The rules of names refuse it: {0:?}.")]
    Refused(mdoc_pii::rules::Refused),
    /// A fault hook stopped a write; the handle writes nothing more.
    #[error("The Vault handle stopped at an injected fault.")]
    Crashed,
}

/// A Vault id: 32 lowercase hex digits, so two ids never name one file on
/// a case-insensitive file system.
pub(crate) fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The dev renderer's id seed and how many ids each seed has made.
#[cfg(feature = "headless-renders")]
static RENDER_IDS: std::sync::Mutex<Option<(String, std::collections::HashMap<String, u64>)>> =
    std::sync::Mutex::new(None);

/// Dev renders only: from now on, each new id is the SHA-256 of `seed` and
/// how many ids `seed` has made, not random, so a Project's colour and a
/// tie's order are the same in every run. A seed's count never restarts,
/// so no id repeats.
#[cfg(feature = "headless-renders")]
pub fn seed_ids_for_renders(seed: &str) {
    let mut ids = RENDER_IDS.lock().unwrap_or_else(|e| e.into_inner());
    match ids.as_mut() {
        Some((current, _)) => *current = seed.into(),
        None => *ids = Some((seed.into(), std::collections::HashMap::new())),
    }
}

/// A new random id: 16 random bytes in lowercase hex.
pub(crate) fn new_id() -> io::Result<String> {
    #[cfg(feature = "headless-renders")]
    if let Some((seed, counts)) = RENDER_IDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        use sha2::Digest;
        let count = counts.entry(seed.clone()).or_default();
        *count += 1;
        let digest = sha2::Sha256::digest(format!("{seed}/{count}"));
        return Ok(digest[..16].iter().map(|b| format!("{b:02x}")).collect());
    }
    use aes_gcm::aead::Generate;
    let bytes =
        <[u8; 16]>::try_generate().map_err(|_| io::Error::other("Could not generate an id"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
