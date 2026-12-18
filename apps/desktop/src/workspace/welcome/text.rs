//! The welcome's words (#1437): each string a user reads on it is a
//! constant or a function here.

/// Where the page stands: "1 of 2"; nothing when there is one page.
pub(crate) fn page_of(page: u8, pages: u8) -> String {
    if pages < 2 {
        String::new()
    } else {
        format!("{page} of {pages}")
    }
}

// ---- Page 1 ----------------------------------------------------------------

pub(crate) const TITLE: &str = "Use AI without sharing real names";
pub(crate) const FIND: &str = "Find names and identifiers on this computer.";
pub(crate) const CHECK: &str = "Review what gets replaced before you copy.";
pub(crate) const RESTORE: &str = "Paste the AI's reply to restore the real names.";
/// The Keychain panel (macOS).
pub(crate) const PRIVATE: &str = "Keep your documents private";
pub(crate) const KEYCHAIN: &str = "mdoc encrypts your documents using a key stored in your Mac's \
                                   Keychain. When you continue, macOS may ask for your login \
                                   password. Choose Always Allow to avoid repeated prompts.";
pub(crate) const PREVIEW_CAPTION: &str = "Example macOS prompt";
/// After the macOS dialog was declined.
pub(crate) const DENIED: &str = "Keychain access was denied. Allow access to continue.";
pub(crate) const CONTINUE: &str = "Continue";
pub(crate) const TRY_AGAIN: &str = "Try again";

// ---- Page 2 ----------------------------------------------------------------

pub(crate) const MODEL_TITLE: &str = "Find names automatically";
/// The model's line, with its download's size in megabytes when known.
pub(crate) fn model_body(megabytes: Option<u64>) -> String {
    match megabytes {
        Some(megabytes) => format!(
            "Download the detection model ({megabytes} MB) to find names and identifiers on \
             this computer."
        ),
        None => "Download the detection model to find names and identifiers on this computer."
            .to_string(),
    }
}
pub(crate) const SAMPLE_NOTE: &str =
    "You can try the sample immediately and download the model later in Settings.";
pub(crate) const DOWNLOAD: &str = "Download now";
pub(crate) const NOT_NOW: &str = "Continue without downloading";
pub(crate) const BACK: &str = "‹ Back";
