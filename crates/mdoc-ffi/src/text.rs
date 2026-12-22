//! The bindings of the core's shared records.
pub use mdoc_session::{EditorEdit, RestoredReply, TextRange};

/// A byte range in UTF-8 text.
#[uniffi::remote(Record)]
pub struct TextRange {
    pub start: u64,
    pub end: u64,
}

/// A reply restored in place: the restored text, where restored
/// values and unresolved alias-shaped tokens sit in it, and the counts for
/// "N values restored · M unrecognised".
#[uniffi::remote(Record)]
pub struct RestoredReply {
    pub text: String,
    pub restored: Vec<TextRange>,
    pub unresolved: Vec<TextRange>,
    /// Distinct identities restored.
    pub values: u64,
    /// Distinct unresolved tokens.
    pub unrecognised: u64,
    /// Whether the mapping had identities to restore: Copy and Share are
    /// off without them.
    pub restorable: bool,
}

/// One replacement: the byte range it replaces and the new text. A change's
/// edits are sorted, don't overlap, and are in the offsets of the text
/// before any of them applies.
#[uniffi::remote(Record)]
pub struct EditorEdit {
    pub range: TextRange,
    pub text: String,
}
