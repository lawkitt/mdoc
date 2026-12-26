//! The bindings of the core's errors.
use crate::document_session::NotReady;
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
    /// An edit made in a text that is another by now.
    AnotherText,
    Io {
        message: String,
    },
}

/// Why a review call (`DocumentSession::review`, `hand_off`) did not
/// apply, typed so each shows its own message.
#[uniffi::remote(Error)]
pub enum ReviewError {
    /// Copy for AI and Share wait, for `why`.
    NotReady { why: NotReady },
    /// A label is made of Latin letters.
    NoLabel,
    /// A label may not be a word of a known name.
    KnownWord,
    /// The mention or identity named is not in the review now.
    NotFound,
    /// Another window or app changed what it was made for: the snapshot shows
    /// that now, and the user may do it again.
    ChangedElsewhere,
    /// The core refused the change (two names of different
    /// categories, no document), in its own words.
    Refused { message: String },
    /// Reading or writing the document or its Project failed.
    Storage { message: String },
}
