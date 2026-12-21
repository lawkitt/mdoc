//! The Vault's state: the window's hold on it, opened at launch with the
//! OS-held key read quietly, Locked while that read would ask, Denied after
//! the macOS dialog, WrongKey for a Vault sealed with another key; which
//! store holds the key; and which tabs wait for it. No GPUI, and no key or
//! file reads.
use super::text::{key_unavailable, vault_unavailable};
use mdoc_store::os_key::KeyError;
use mdoc_vault::{Vault, VaultError};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// What reading the key and opening the Vault gave.
pub(in crate::workspace) enum Opening {
    Opened(Box<Vault>),
    /// Reading the key would show the macOS password dialog.
    MayAsk,
    Key(KeyError),
    /// The Vault in this folder was sealed with another key.
    WrongKey(PathBuf),
    Vault(VaultError),
}

/// What the workspace view carries out after a transition.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::workspace) enum VaultEffect {
    /// Load these tabs' documents from the Vault.
    Load(Vec<u64>),
    /// Show these tabs that their document can't open, and why.
    Fail(Vec<u64>, String),
    None,
}

enum Access {
    /// Not read yet: launch has not finished.
    Unopened,
    Locked,
    Denied,
    Open(Arc<Vault>),
    /// Sealed with another key: the recovery key for the Vault in this
    /// folder opens it.
    WrongKey(PathBuf),
    /// Keep the cause so Home and the bell can explain it in the current language.
    KeyUnavailable(KeyError),
    VaultUnavailable(VaultError),
}

pub(in crate::workspace) struct VaultState {
    access: Access,
    /// Tabs whose document waits for the key.
    waiting: Vec<u64>,
}

impl Default for VaultState {
    fn default() -> Self {
        Self {
            access: Access::Unopened,
            waiting: Vec::new(),
        }
    }
}

impl VaultState {
    pub(in crate::workspace) fn vault(&self) -> Option<&Arc<Vault>> {
        match &self.access {
            Access::Open(vault) => Some(vault),
            _ => None,
        }
    }

    /// Why documents can't be kept, when the Vault is unavailable.
    pub(in crate::workspace) fn unavailable(&self) -> Option<String> {
        match &self.access {
            Access::KeyUnavailable(error) => Some(key_unavailable(error)),
            Access::VaultUnavailable(error) => Some(vault_unavailable(error)),
            _ => None,
        }
    }

    pub(in crate::workspace) fn locked(&self) -> bool {
        matches!(self.access, Access::Locked)
    }

    pub(in crate::workspace) fn denied(&self) -> bool {
        matches!(self.access, Access::Denied)
    }

    /// The Vault's folder, while it waits for its recovery key.
    pub(in crate::workspace) fn wrong_key_root(&self) -> Option<&Path> {
        match &self.access {
            Access::WrongKey(root) => Some(root),
            _ => None,
        }
    }

    /// Unlocking would read the key: Locked or Denied.
    pub(in crate::workspace) fn needs_key(&self) -> bool {
        matches!(self.access, Access::Locked | Access::Denied)
    }

    /// The key or the Vault answered.
    pub(in crate::workspace) fn opened(&mut self, opening: Opening) -> VaultEffect {
        self.access = match opening {
            Opening::Opened(vault) => Access::Open(Arc::from(vault)),
            Opening::MayAsk => Access::Locked,
            Opening::Key(KeyError::KeyDenied) => Access::Denied,
            Opening::Key(error) => Access::KeyUnavailable(error),
            Opening::WrongKey(root) => Access::WrongKey(root),
            Opening::Vault(error) => Access::VaultUnavailable(error),
        };
        if self.vault().is_some() {
            VaultEffect::Load(std::mem::take(&mut self.waiting))
        } else if let Some(why) = self.unavailable() {
            VaultEffect::Fail(std::mem::take(&mut self.waiting), why)
        } else {
            VaultEffect::None
        }
    }

    /// Headless renders: the Vault is open again.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn reopen(&mut self, vault: Arc<Vault>) {
        self.access = Access::Open(vault);
    }

    /// Tab `id`'s document waits for the key.
    pub(in crate::workspace) fn wait(&mut self, id: u64) {
        if !self.waiting.contains(&id) {
            self.waiting.push(id);
        }
    }

    /// Tab `id` closed.
    pub(in crate::workspace) fn forget(&mut self, id: u64) {
        self.waiting.retain(|&tab| tab != id);
    }
}

/// Where the window reads and keeps the Vault key.
#[derive(Clone, Default)]
pub(crate) enum KeyStore {
    /// The OS key store, through mdoc-store's guarded key path.
    #[default]
    Os,
    /// Tests and headless renders: a key in memory.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    Injected(std::sync::Arc<std::sync::Mutex<InjectedKey>>),
}

/// An injected key store: what it holds, and what was stored in it.
#[cfg(any(
    test,
    all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    )
))]
#[derive(Default)]
pub(crate) struct InjectedKey {
    pub key: Option<[u8; 32]>,
    /// Every key stored, in order.
    pub stored: Vec<[u8; 32]>,
    /// Storing fails, as when the OS refuses.
    pub refuse: bool,
}

#[cfg(test)]
mod tests {
    use super::super::actions::key_unreadable;
    use super::*;

    #[test]
    fn a_key_that_cannot_be_opened_offers_the_recovery_key_for_a_vault_with_documents() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        // No Vault yet: nothing to recover.
        let opening = key_unreadable(KeyError::DataProtection, Some(root.clone()));
        assert!(matches!(opening, Opening::Key(KeyError::DataProtection)));
        let vault = Vault::open(&root, &[1; 32]).unwrap();
        vault
            .create_project(mdoc_vault::NewProject::default())
            .unwrap();
        vault.flush().unwrap();
        for error in [KeyError::DataProtection, KeyError::KeyDamaged] {
            assert!(matches!(
                key_unreadable(error, Some(root.clone())),
                Opening::WrongKey(found) if found == root
            ));
        }
        // No key store at all is not a key to recover.
        assert!(matches!(
            key_unreadable(KeyError::NoKeyStore, Some(root.clone())),
            Opening::Key(KeyError::NoKeyStore)
        ));
    }
}
