//! The bindings of the core's errors.
use crate::document_session::InTextCause;
pub use mdoc_session::{CoreError, ReviewError};
/// Why a core call failed, in the words of the crate that failed.
#[uniffi::remote(Error)]
pub enum CoreError {
    Import {
        message: String,
    },
    /// A PDF has pages without a text layer: import it again with OCR, or
    /// with native text only. Pages are 1-based.
    NeedsOcr {
        pages: Vec<u32>,
        page_count: u32,
    },
    /// A locked DOCX or PDF and no password: the app asks for one.
    NeedsPassword,
    /// The password given doesn't unlock the document: the app asks again.
    WrongPassword,
    Ocr {
        message: String,
    },
    Detect {
        message: String,
    },
    /// The user cancelled the job, or a newer job replaced it.
    Cancelled,
    /// A review transition did not apply: the text or mention changed.
    Review {
        message: String,
    },
    /// Reading or writing the Vault, or one of its rules (one Project per
    /// document, a document saved elsewhere since it was read).
    Project {
        message: String,
    },
    /// Verifying or installing a model file.
    Setup {
        message: String,
    },
    /// An argument the platform passed is not one the core accepts.
    Invalid {
        message: String,
    },
    Io {
        message: String,
    },
}

/// Why a review call (`DocumentSession::review`, `hand_off`) did not
/// apply, typed so each shows its own message.
#[uniffi::remote(Error)]
pub enum ReviewError {
    /// Copy for AI and Share wait until every proposal is replaced or kept.
    PendingProposals { count: u64 },
    /// Rename to an alias another identity has: Same as is the way to it.
    AliasTaken { alias: String, identity: String },
    /// Rename to an alias a name of its door holds or held that no
    /// identity of the document has (Decision 27): `by`, that name's id.
    AliasHeld { alias: String, by: String },
    /// An answer about `wording`, a full name no alias can take the place of
    /// where it stands: change the text, as `cause` says.
    InText { wording: String, cause: InTextCause },
    /// The mention or identity named is not in the review now.
    NotFound,
    /// The core refused the change (a retired or malformed alias, a
    /// mention that moved, no document), in its own words.
    Refused { message: String },
    /// Reading or writing the document or its Project failed.
    Storage { message: String },
}
