//! The words several screens share, and `ui/`'s own: each string a user
//! reads here is a constant or a function, and one test keeps sentences out of
//! the view files of the folders it checks and synonyms CONTEXT.md forbids out
//! of every string the app shows.

/// The button that leaves a dialog or a card without acting.
pub(crate) const CANCEL: &str = "Cancel";
/// The button that closes a panel or a sheet.
pub(crate) const CLOSE: &str = "Close";
/// What a copy button says for a moment after it copied.
pub(crate) const COPIED: &str = "Copied";
/// The control that puts a notice or a hint away.
pub(crate) const DISMISS: &str = "Dismiss";
/// A toast's undo button.
pub(crate) const UNDO: &str = "Undo";
/// The answer that puts a question off.
pub(crate) const NOT_NOW: &str = "Not now";
/// A download card while its cancel is under way.
pub(crate) const CANCELLING: &str = "Cancelling…";
/// A download card before its first byte.
pub(crate) const PREPARING: &str = "Preparing…";
/// The confirm dialog's button that drops unsaved work.
pub(crate) const DONT_SAVE: &str = "Don't Save";
/// The confirm dialog's button that drops every unsaved change.
pub(crate) const DISCARD_ALL: &str = "Discard All";
/// How a quit that drops work starts its button's label.
pub(crate) const QUIT_WITHOUT: &str = "Quit without";

/// The palette row that cycles the theme, by the choice it switches to.
pub(crate) const SWITCH_TO_SYSTEM_THEME: &str = "Switch to system theme";
pub(crate) const SWITCH_TO_LIGHT_THEME: &str = "Switch to light theme";
pub(crate) const SWITCH_TO_DARK_THEME: &str = "Switch to dark theme";

/// The link to a model's download, on each card that needs a model.
pub(crate) const CHOOSE_MODEL: &str = "Choose model…";

/// The theme control's label, by the current choice.
pub(crate) const THEME_SYSTEM: &str = "Theme: System";
pub(crate) const THEME_LIGHT: &str = "Theme: Light";
pub(crate) const THEME_DARK: &str = "Theme: Dark";

/// The Vault's nudge and Settings › Vault.
pub(crate) const SHOW_RECOVERY_KEY: &str = "Show Recovery Key";

/// A download card's progress.
pub(crate) fn downloading(percent: impl std::fmt::Display) -> String {
    crate::i18n::phrase("Downloading {percent}%", &[("percent", &percent)])
}

/// A download card's size: what has arrived of the whole, in megabytes.
pub(crate) fn megabytes_of(
    received: impl std::fmt::Display,
    total: impl std::fmt::Display,
) -> String {
    format!("{received} / {total} MB")
}

/// The header bell's label: how many notices wait.
pub(crate) fn notices(count: usize) -> String {
    if crate::i18n::translation("{n} notices").is_some() {
        return crate::i18n::phrase("{n} notices", &[("n", &count)]);
    }
    if count == 1 {
        "1 notice".to_string()
    } else {
        format!("{count} notices")
    }
}

/// What a screen reader says for a "4/6" position: "Mention 4 of 6".
pub(crate) fn position_of(noun: &str, position: usize, total: usize) -> String {
    format!("{noun} {position} of {total}")
}

/// What a screen reader adds to a disabled menu row: why it is off.
pub(crate) fn unavailable(reason: impl std::fmt::Display) -> String {
    format!("Unavailable. {reason}")
}
