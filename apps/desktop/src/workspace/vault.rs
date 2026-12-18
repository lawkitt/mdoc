//! The Vault in the window: the window's hold on it, opening and unlocking
//! it, the Keychain explainer, the recovery key and the user-wide lists.
//! The wrong-key screen's struct is here; the state, view, actions and
//! words each have their file.
mod actions;
mod keychain_preview;
pub(in crate::workspace) use actions::holds_objects;
pub(in crate::workspace) use keychain_preview::preview as keychain_preview;
mod state;
pub(in crate::workspace) mod text;
mod view;

use crate::ui::text_field::SearchInput;
use gpui::{Entity, actions};
#[cfg(any(
    test,
    all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    )
))]
pub(crate) use state::InjectedKey;
use state::KeyStore;
pub(in crate::workspace) use state::{Opening, VaultState};
pub(in crate::workspace) use text::WAITS_FOR_RECOVERY_KEY;

actions!(workspace, [OpenWithRecoveryKey]);

/// The key context of the wrong-key screen's field.
pub(crate) const RECOVERY_FIELD: &str = "RecoveryKey";

/// What runs once the explainer's Continue opened the key.
type AfterUnlock = Box<
    dyn FnOnce(
        &mut crate::workspace::Workspace,
        &mut gpui::Window,
        &mut gpui::Context<crate::workspace::Workspace>,
    ),
>;

/// The Keychain explainer: the vault's view state, so it holds focus
/// handles and the closure that runs after it, which `VaultState` (no GPUI)
/// can't.
pub(in crate::workspace) struct KeychainExplainer {
    /// The Keychain explainer is shown.
    pub(in crate::workspace) explainer: bool,
    /// What runs once the explainer's Continue opened the key.
    pub(in crate::workspace) then: Option<AfterUnlock>,
    /// The Keychain explainer's Continue, focused when it opens.
    pub(in crate::workspace) explainer_focus: gpui::FocusHandle,
    pub(in crate::workspace) explainer_focus_pending: bool,
    /// The explainer's focus group, and where focus returns when it closes.
    pub(in crate::workspace) explainer_group: gpui::FocusHandle,
    pub(in crate::workspace) explainer_return: Option<gpui::FocusHandle>,
}

impl KeychainExplainer {
    /// Not shown, nothing waiting.
    pub(in crate::workspace) fn new(cx: &mut gpui::App) -> Self {
        Self {
            explainer: false,
            then: None,
            // Continue's own handle, so it must say it is a Tab stop.
            explainer_focus: cx.focus_handle().tab_stop(true),
            explainer_focus_pending: false,
            explainer_group: cx.focus_handle(),
            explainer_return: None,
        }
    }
}

/// The wrong-key screen's state.
#[derive(Default)]
pub(in crate::workspace) struct Recovery {
    pub(in crate::workspace) store: KeyStore,
    pub(in crate::workspace) field: Option<Entity<SearchInput>>,
    /// Why the last key typed didn't open the Vault.
    pub(in crate::workspace) error: Option<String>,
    /// A typed key is being tried.
    opening: bool,
}
