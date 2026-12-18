//! The welcome's words (#1437): each string a user reads on it is a
//! constant or a function here.

/// Where the page stands: "1 of 2".
pub(crate) fn page_of(page: u8) -> String {
    format!("{page} of 2")
}

// ---- Page 1 ----------------------------------------------------------------

pub(crate) const TITLE: &str = "Use AI without sharing real names";
pub(crate) const FIND: &str = "Find names and identifiers on this computer.";
pub(crate) const CHECK: &str = "Review what gets replaced before you copy.";
pub(crate) const RESTORE: &str = "Paste the AI's reply to restore the real names.";
/// The Keychain panel (macOS).
pub(crate) const PRIVATE: &str = "Keep your documents private";
pub(crate) const KEYCHAIN: &str = "mdoc encrypts your documents with a key kept in your Mac's \
                                   Keychain. macOS may ask for your login password: choose \
                                   Always Allow so it isn't asked again.";
pub(crate) const PREVIEW_CAPTION: &str = "What macOS may show";
/// After the macOS dialog was declined.
pub(crate) const DENIED: &str =
    "macOS didn't allow access. mdoc needs the key to keep your documents.";
pub(crate) const CONTINUE: &str = "Continue";
pub(crate) const TRY_AGAIN: &str = "Try again";

// ---- Page 2 ----------------------------------------------------------------

pub(crate) const MODEL_TITLE: &str = "Find names automatically";
pub(crate) const MODEL_BODY: &str =
    "Download the detection model to find names and identifiers on this computer.";
/// The download's size, in megabytes.
pub(crate) fn download_size(megabytes: u64) -> String {
    format!("{megabytes} MB download")
}
pub(crate) const SAMPLE_NOTE: &str =
    "You can try the sample right away, with or without the download.";
pub(crate) const DOWNLOAD: &str = "Download now";
pub(crate) const NOT_NOW: &str = "Not now";
pub(crate) const BACK: &str = "Back";
