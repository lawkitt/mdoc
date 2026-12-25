//! The application core: one open document from intake to the AI and back,
//! with no GUI (#1955, decision 16). [`DocumentSession`] holds an open
//! document's review, its saves into the Vault, its exits and the replies
//! to them; [`vault`] the encrypted Vault's Projects, Documents, originals
//! and AI Replies; [`setup`] the models that fit the device. The phones
//! reach it through `mdoc-ffi`, which adds only the bindings.
pub mod app;
pub mod document_session;
mod error;
#[cfg(test)]
mod exits;
pub mod file_names;
pub mod jobs;
pub mod kept_exits;
pub mod leaving;
pub mod open;
pub mod projects;
pub mod reply_box;
pub mod review;
#[cfg(any(test, feature = "test-support"))]
pub mod search;
pub mod setup;
pub mod text;
pub mod vault;
pub mod writer;

pub use app::App;
pub use document_session::{
    Candidate, Category, CategoryChoice, DocumentOrigin, DocumentPhase, DocumentSession, Doubt,
    FixWordsDraft, HandCopy, HandOff, HistoryStep, IdentityRow, ImportOptions, JobProgress,
    JobStage, LinkHint, Mention, MentionState, ProposedName, ReviewAction, ReviewSnapshot,
    SavedVaultChange, SavedVaultDocument, Scope, SelectionCheck, SelectionReplaced, SessionInfo,
    StepKind, Thermal, Typed, WordsTarget, WrittenOutRemedy, discard_kept_images,
    discard_kept_import, first_line_title, image_without_metadata, occurrences,
};
pub use error::{CoreError, ReviewError};
pub use file_names::file_name_stem;
pub use setup::{
    DetectorPaths, DetectorSpeed, FloorReason, ModelFile, ModelId, ModelInfo, OcrMeasurement,
    OcrPaths, Runtimes, Setup, linked_runtimes, measure_ocr,
};
pub use text::{EditorEdit, RestoredReply, TextRange};
pub use vault::{
    DocumentInfo, DocumentMove, DocumentSourceKind, ForgottenThere, ListedWording, MoveAnswer,
    OriginalFile, ProjectDocuments, ProjectInfo, ProjectName, ProjectPage, Readiness, ReplyChoice,
    ReplyInfo, ReplyOwner, ReplyVault, SavedReply, SharedFrom, TableName, TableRefusal, Vault,
};

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};

    /// A new, empty folder under the system temporary folder, removed when
    /// dropped. Tests never touch the app's real data.
    pub struct Scratch(PathBuf);

    impl Scratch {
        pub fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "mdoc-ffi-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
