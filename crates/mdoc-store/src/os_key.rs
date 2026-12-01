//! The OS-held key: the Vault key (#1091 Decisions 21 and 22), read from
//! the Vault key slot first, else the OS key, created on first use (macOS
//! Keychain, Windows data protection). There is no plaintext fallback. The
//! OS key keeps the names an earlier build gave it for saved cases
//! (`case-key`, `cases/key.dpapi`): it is read, never moved or rewritten,
//! and the old cases folder stays untouched (Decision 2). A dev profile
//! (`app_paths::dev_profile`) keeps its Vault key in a plain file there
//! instead, so it never asks the OS.
use aes_gcm::aead::Generate;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// The user declined the macOS Keychain dialog.
    #[error("The Vault needs Keychain access.")]
    KeyDenied,
    /// A Keychain call failed; the OS error, as macOS words it.
    #[error("Could not read the Vault key from the Keychain: {0}")]
    KeychainRead(String),
    #[error("Could not store the Vault key in the Keychain: {0}")]
    KeychainStore(String),
    #[error("The Vault key in the Keychain is damaged.")]
    KeychainDamaged,
    /// Windows: the DPAPI-sealed key file.
    #[error("Could not read the Vault key: {0}")]
    KeyRead(io::Error),
    #[error("Could not store the Vault key: {0}")]
    KeyWrite(io::Error),
    #[error("The Vault key is damaged.")]
    KeyDamaged,
    #[error("Windows data protection could not open the Vault key.")]
    DataProtection,
    /// Linux: no usable Secret Service; its error, as the service words it.
    #[error(
        "The Vault needs a Secret Service keyring (GNOME Keyring or KWallet), which is not available: {0}"
    )]
    KeyringUnavailable(String),
    #[error("Could not store the Vault key in the keyring: {0}")]
    KeyringStore(String),
    #[error("The Vault key in the keyring is damaged.")]
    KeyringDamaged,
    #[error(
        "The Vault needs the macOS Keychain, Windows data protection or a Secret Service keyring, so it is not available on this system."
    )]
    NoKeyStore,
    #[error("OS keys are disabled in headless renders")]
    KeysDisabled,
    #[error("No folder for app data on this system.")]
    NoAppData,
}

/// Test builds (feature `deny-os-services`): a call that would ask
/// the OS's security or identity services panics, so a test that reaches one
/// fails at once instead of waiting on macOS (#510). The headless render
/// sandbox is a dev build that asks nothing: there it returns `true`, and the
/// caller answers as a dev build without asking.
#[cfg(feature = "deny-os-services")]
fn deny_os_service(what: &str) -> bool {
    if crate::app_paths::isolated() {
        return true;
    }
    panic!(
        "a test asked the OS for {what}: inject the Vault key and build identity instead \
         (development.md, Tests and OS services)"
    )
}

/// The folder in app data where Windows keeps the OS key, named for the
/// saved cases an earlier build kept there: `cases`, or `cases-dev` for a
/// macOS dev build.
fn key_dir() -> Option<PathBuf> {
    crate::app_paths::data_local_dir().map(|p| p.join("mdoc").join(key::folder()))
}

/// The Vault's folder in app data: `vault` beside the key's folder, or
/// `vault-dev` beside a dev build's, so a dev build never opens the release
/// Vault.
pub fn vault_dir() -> Option<PathBuf> {
    crate::app_paths::data_local_dir().map(|p| p.join("mdoc").join(key::vault_folder()))
}

/// The Vault key: a recovery key kept in the Vault key slot, read first,
/// or else the OS key, created on first use (#1091 Decisions 21
/// and 22). `quiet` reads with dialogs off: `None` when reading would show
/// the macOS password dialog. Elsewhere a quiet read is the real one.
pub fn vault_key(quiet: bool) -> Result<Option<[u8; 32]>, KeyError> {
    if crate::app_paths::isolated() {
        return Err(KeyError::KeysDisabled);
    }
    if let Some(profile) = crate::app_paths::dev_profile() {
        return dev_key::load_or_create(&dev_key::file(profile)).map(Some);
    }
    #[cfg(feature = "deny-os-services")]
    deny_os_service("the Vault key");
    let dir = key_dir().ok_or(KeyError::NoAppData)?;
    let mdoc = dir.parent().ok_or(KeyError::NoAppData)?.to_path_buf();
    slot_first(
        || key::load_vault_slot(&mdoc, quiet),
        || {
            if quiet {
                key::load_quietly(&dir)
            } else {
                key::load_or_create(&dir).map(Some)
            }
        },
    )
}

/// Keep `key`, a recovery key that opened the Vault, as the Vault key: in
/// the Vault key slot of the OS key store, never in a plain file outside a
/// dev profile. The OS key and the old cases folder are left as they are
/// (#1091 Decision 2).
pub fn store_vault_key(key: &[u8; 32]) -> Result<(), KeyError> {
    if crate::app_paths::isolated() {
        return Err(KeyError::KeysDisabled);
    }
    if let Some(profile) = crate::app_paths::dev_profile() {
        return dev_key::store(&dev_key::file(profile), key);
    }
    #[cfg(feature = "deny-os-services")]
    deny_os_service("the Vault key, to store it");
    let mdoc = crate::app_paths::data_local_dir()
        .ok_or(KeyError::NoAppData)?
        .join("mdoc");
    key::store_vault_slot(&mdoc, key)
}

/// What a key store holds under one account. In the Vault key slot,
/// `Missing` means no recovery key was ever kept: the OS key is the Vault key.
#[derive(Debug, PartialEq)]
enum Slot {
    Key([u8; 32]),
    Missing,
    /// Reading it would show the macOS password dialog.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MayAsk,
}

/// The slot's key when it holds one; the OS key only when it is empty.
fn slot_first(
    slot: impl FnOnce() -> Result<Slot, KeyError>,
    os_key: impl FnOnce() -> Result<Option<[u8; 32]>, KeyError>,
) -> Result<Option<[u8; 32]>, KeyError> {
    match slot()? {
        Slot::Key(key) => Ok(Some(key)),
        Slot::MayAsk => Ok(None),
        Slot::Missing => os_key(),
    }
}

/// Public build label, using the same runtime identity as the Vault key.
/// This inspects signing metadata only; it never reads the key.
pub fn build_identity() -> &'static str {
    if crate::app_paths::dev_profile().is_some() {
        return "Dev";
    }
    #[cfg(feature = "deny-os-services")]
    if deny_os_service("the build identity") {
        return "Dev";
    }
    #[cfg(target_os = "macos")]
    match key::keychain() {
        key::Keychain::Protected => "Protected",
        key::Keychain::Release => "Release",
        key::Keychain::Dev => "Dev",
    }
    #[cfg(not(target_os = "macos"))]
    if cfg!(debug_assertions) {
        "Dev"
    } else {
        "Release"
    }
}

/// A dev profile's Vault key: one plain file in its folder, created on first
/// use. A kept recovery key replaces it, as the Vault key slot would win.
mod dev_key {
    use super::{Generate, KeyError};
    use std::{
        io::{self, Write},
        path::{Path, PathBuf},
    };

    pub fn file(profile: &Path) -> PathBuf {
        profile.join("vault.key")
    }

    pub fn load_or_create(path: &Path) -> Result<[u8; 32], KeyError> {
        match std::fs::read(path) {
            Ok(bytes) => bytes.try_into().map_err(|_| KeyError::KeyDamaged),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let key = <[u8; 32]>::generate();
                match write(path, &key, false) {
                    Ok(()) => Ok(key),
                    // Another mdoc on this profile made one first: use its.
                    Err(KeyError::KeyWrite(e)) if e.kind() == io::ErrorKind::AlreadyExists => {
                        std::fs::read(path)
                            .map_err(KeyError::KeyRead)?
                            .try_into()
                            .map_err(|_| KeyError::KeyDamaged)
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(KeyError::KeyRead(e)),
        }
    }

    pub fn store(path: &Path, key: &[u8; 32]) -> Result<(), KeyError> {
        write(path, key, true)
    }

    pub fn write(path: &Path, key: &[u8; 32], replace: bool) -> Result<(), KeyError> {
        let dir = path.parent().ok_or(KeyError::NoAppData)?;
        std::fs::create_dir_all(dir)
            .and_then(|_| {
                let mut file = tempfile::NamedTempFile::new_in(dir)?;
                file.write_all(key)?;
                file.as_file().sync_all()?;
                if replace {
                    file.persist(path).map_err(|e| e.error)?;
                } else {
                    file.persist_noclobber(path).map_err(|e| e.error)?;
                }
                Ok(())
            })
            .map_err(KeyError::KeyWrite)
    }
}

/// How a protected macOS build moves its keys from the login keychain to the
/// data protection keychain, the first time it finds each (ADR 0045).
#[cfg(any(target_os = "macos", test))]
mod moving {
    use super::{KeyError, Slot};

    pub trait Keys {
        fn protected(&self, account: &str) -> Result<Option<[u8; 32]>, KeyError>;
        fn protect(&self, account: &str, key: &[u8; 32]) -> Result<(), KeyError>;
        fn login(&self, account: &str) -> Result<Slot, KeyError>;
        /// Deletes the login keychain's item when it holds `key`, and can
        /// reach no other keychain.
        fn forget_login(&self, account: &str, key: &[u8; 32]);
    }

    /// The OS key: protected, else moved over (a loud read may ask once,
    /// behind the explainer), else created when there is certainly no old key
    /// to lose. `None` when reading it would ask.
    pub fn os_key(
        keys: &impl Keys,
        account: &str,
        fresh: impl FnOnce() -> [u8; 32],
    ) -> Result<Option<[u8; 32]>, KeyError> {
        match find(keys, account)? {
            Slot::Key(key) => Ok(Some(key)),
            Slot::MayAsk => Ok(None),
            Slot::Missing => {
                let key = fresh();
                keep(keys, account, &key)?;
                Ok(Some(key))
            }
        }
    }

    /// The Vault key slot, moved as the OS key is. It is read first, so once
    /// the OS key is protected there is no slot left to move: the login
    /// keychain is not read again, and can't ask.
    pub fn vault_slot(keys: &impl Keys, os_account: &str, account: &str) -> Result<Slot, KeyError> {
        if keys.protected(account)?.is_none() && keys.protected(os_account)?.is_some() {
            return Ok(Slot::Missing);
        }
        find(keys, account)
    }

    /// A stop between the write and the delete leaves the same key in both,
    /// and the next launch reads the protected one.
    fn find(keys: &impl Keys, account: &str) -> Result<Slot, KeyError> {
        if let Some(key) = keys.protected(account)? {
            return Ok(Slot::Key(key));
        }
        let found = keys.login(account)?;
        if let Slot::Key(key) = &found {
            keep(keys, account, key)?;
            keys.forget_login(account, key);
        }
        // Another mdoc may have moved it since the first look: its copy was
        // there before the old item went, so never create a key over it.
        if found == Slot::Missing
            && let Some(key) = keys.protected(account)?
        {
            return Ok(Slot::Key(key));
        }
        Ok(found)
    }

    /// Kept only when it reads back the same.
    fn keep(keys: &impl Keys, account: &str, key: &[u8; 32]) -> Result<(), KeyError> {
        keys.protect(account, key)?;
        if keys.protected(account)?.as_ref() == Some(key) {
            Ok(())
        } else {
            Err(KeyError::KeychainStore(
                "the key did not read back".to_string(),
            ))
        }
    }
}

/// The 256-bit OS key, created once and held by the operating system.
mod key {
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    use super::Generate;
    #[cfg(target_os = "macos")]
    use super::Slot;
    use super::{KeyError, Path};
    #[cfg(windows)]
    use std::io::{self, Write};

    /// Which Keychain holds the key, decided once from this build's
    /// signature.
    #[cfg(target_os = "macos")]
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Keychain {
        /// Developer ID with a provisioning profile: the data protection
        /// keychain, which never shows the password dialog.
        Protected,
        /// Developer ID without a profile (beta.8 and earlier): the login
        /// keychain under the release service.
        Release,
        /// Unsigned, ad-hoc or someone else's signature: the login keychain
        /// under its own service and key folder, so a dev build never
        /// creates a key that later prompts the release.
        Dev,
    }
    #[cfg(target_os = "macos")]
    const SERVICE: &str = "io.github.lawkitt.mdoc";
    #[cfg(target_os = "macos")]
    const DEV_SERVICE: &str = "io.github.lawkitt.mdoc.dev";
    #[cfg(target_os = "macos")]
    /// The account an earlier build named for saved cases; kept, so the
    /// key is the same.
    const ACCOUNT: &str = "case-key";
    #[cfg(target_os = "macos")]
    const TEAM: &str = "F33DLM8K53";

    #[cfg(target_os = "macos")]
    pub fn keychain() -> Keychain {
        if crate::app_paths::dev_profile().is_some() {
            return Keychain::Dev;
        }
        #[cfg(feature = "deny-os-services")]
        if super::deny_os_service("the build's code signature") {
            return Keychain::Dev;
        }
        static KEYCHAIN: std::sync::LazyLock<Keychain> = std::sync::LazyLock::new(|| {
            use security_framework::os::macos::code_signing::{Flags, SecCode, SecRequirement};
            let requirement: Result<SecRequirement, _> =
                format!("anchor apple generic and certificate leaf[subject.OU] = \"{TEAM}\"")
                    .parse();
            let ours = requirement.is_ok_and(|r| {
                SecCode::for_self(Flags::NONE)
                    .and_then(|code| code.check_validity(Flags::NONE, &r))
                    .is_ok()
            });
            // Contents/MacOS/mdoc → Contents/embedded.provisionprofile
            let profile = std::env::current_exe().ok().is_some_and(|exe| {
                exe.parent()
                    .and_then(Path::parent)
                    .is_some_and(|contents| contents.join("embedded.provisionprofile").is_file())
            });
            match (ours, profile) {
                (true, true) => Keychain::Protected,
                (true, false) => Keychain::Release,
                (false, _) => Keychain::Dev,
            }
        });
        *KEYCHAIN
    }

    /// The key's folder name in app data, as an earlier build named it for
    /// saved cases: dev builds keep their own.
    pub fn folder() -> &'static str {
        if crate::app_paths::dev_profile().is_some() {
            return "cases-dev";
        }
        #[cfg(target_os = "macos")]
        if keychain() == Keychain::Dev {
            return "cases-dev";
        }
        "cases"
    }

    /// The Vault's folder name in app data, picked as [`folder`] is.
    pub fn vault_folder() -> &'static str {
        if folder() == "cases-dev" {
            "vault-dev"
        } else {
            "vault"
        }
    }

    /// Read (or create) the key with Keychain dialogs turned off, so this
    /// never asks: `None` when reading it would show the macOS password
    /// dialog, e.g. for a new build or after "Allow Once".
    #[cfg(target_os = "macos")]
    pub fn load_quietly(_: &Path) -> Result<Option<[u8; 32]>, KeyError> {
        load(true)
    }
    #[cfg(not(target_os = "macos"))]
    pub fn load_quietly(dir: &Path) -> Result<Option<[u8; 32]>, KeyError> {
        load_or_create(dir).map(Some)
    }

    #[cfg(target_os = "macos")]
    pub fn load_or_create(_: &Path) -> Result<[u8; 32], KeyError> {
        Ok(load(false)?.expect("only a quiet read is refused"))
    }

    /// [`keychain`], but as a build without a profile when the profile
    /// grants no Keychain access (errSecMissingEntitlement).
    #[cfg(target_os = "macos")]
    fn usable_keychain() -> Keychain {
        match keychain() {
            Keychain::Protected if protected::read(ACCOUNT) == Err(-34018) => Keychain::Release,
            keychain => keychain,
        }
    }

    #[cfg(target_os = "macos")]
    fn load(quiet: bool) -> Result<Option<[u8; 32]>, KeyError> {
        match usable_keychain() {
            Keychain::Release => login_or_create(SERVICE, quiet),
            Keychain::Dev => login_or_create(DEV_SERVICE, quiet),
            Keychain::Protected => super::moving::os_key(&MacKeys { quiet }, ACCOUNT, fresh),
        }
    }

    /// The two Keychains a protected build moves its keys between.
    #[cfg(target_os = "macos")]
    struct MacKeys {
        quiet: bool,
    }

    #[cfg(target_os = "macos")]
    impl super::moving::Keys for MacKeys {
        fn protected(&self, account: &str) -> Result<Option<[u8; 32]>, KeyError> {
            protected::read(account).map_err(|e| {
                KeyError::KeychainRead(security_framework::base::Error::from_code(e).to_string())
            })
        }
        fn protect(&self, account: &str, key: &[u8; 32]) -> Result<(), KeyError> {
            protected::write(account, key).map_err(|e| KeyError::KeychainStore(e.to_string()))
        }
        fn login(&self, account: &str) -> Result<Slot, KeyError> {
            login(SERVICE, account, self.quiet)
        }
        /// Dialogs are off: if macOS would ask, the item stays (the same key,
        /// still protected) and is never read again.
        fn forget_login(&self, account: &str, key: &[u8; 32]) {
            use security_framework::os::macos::{
                keychain::SecKeychain, passwords::find_generic_password,
            };
            let Ok(_quiet) = SecKeychain::disable_user_interaction() else {
                return;
            };
            // The keychain mdoc's keys are written to, not the whole search list.
            if let Ok(keychain) = SecKeychain::default()
                && let Ok((held, item)) = find_generic_password(Some(&[keychain]), SERVICE, account)
                && held.as_ref() == key
            {
                item.delete();
            }
        }
    }

    /// The key in the login keychain. A quiet read runs with Keychain dialogs
    /// off; macOS then refuses a read that would ask with
    /// errSecInteractionNotAllowed or, for an item whose access list does not
    /// trust this app, errSecAuthFailed. Both mean "may ask", never a denial:
    /// treating errSecAuthFailed as denied is how beta.7 fell through to a
    /// loud read at launch.
    ///
    /// The old SecKeychain calls, because they reach file-based keychains
    /// only (TN3137). A SecItem query that names no keychain searches, and
    /// deletes from, the data protection keychain too once the build has an
    /// access group (#1524).
    #[cfg(target_os = "macos")]
    fn login(service: &str, account: &str, quiet: bool) -> Result<Slot, KeyError> {
        use security_framework::os::macos::{
            keychain::SecKeychain, passwords::find_generic_password,
        };
        let _quiet = quiet
            .then(SecKeychain::disable_user_interaction)
            .transpose()
            .map_err(|e| KeyError::KeychainRead(e.to_string()))?;
        match find_generic_password(None, service, account) {
            Ok((held, _)) => held
                .as_ref()
                .try_into()
                .map(Slot::Key)
                .map_err(|_| KeyError::KeychainDamaged),
            // errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled
            // with dialogs off: reading would show the dialog.
            Err(e) if quiet && matches!(e.code(), -25308 | -25293 | -128) => Ok(Slot::MayAsk),
            // errSecUserCanceled, errSecAuthFailed: the dialog was declined.
            Err(e) if matches!(e.code(), -128 | -25293) => Err(KeyError::KeyDenied),
            // errSecItemNotFound
            Err(e) if e.code() == -25300 => Ok(Slot::Missing),
            Err(e) => Err(KeyError::KeychainRead(e.to_string())),
        }
    }

    /// The login-keychain key, created on first use; `None` when reading or
    /// creating it would show the dialog. Only a build without an access
    /// group comes here, so the unscoped write can't reach the data
    /// protection keychain.
    #[cfg(target_os = "macos")]
    fn login_or_create(service: &str, quiet: bool) -> Result<Option<[u8; 32]>, KeyError> {
        use security_framework::{
            os::macos::keychain::SecKeychain, passwords::set_generic_password,
        };
        match login(service, ACCOUNT, quiet)? {
            Slot::Key(key) => Ok(Some(key)),
            Slot::MayAsk => Ok(None),
            Slot::Missing => {
                let _quiet = quiet
                    .then(SecKeychain::disable_user_interaction)
                    .transpose()
                    .map_err(|e| KeyError::KeychainStore(e.to_string()))?;
                let key = fresh();
                match set_generic_password(service, ACCOUNT, &key) {
                    Ok(()) => Ok(Some(key)),
                    // A locked keychain: creating it needs the dialog too.
                    Err(e) if quiet && e.code() == -25308 => Ok(None),
                    Err(e) => Err(KeyError::KeychainStore(e.to_string())),
                }
            }
        }
    }

    /// The data protection keychain: access is by the app's Keychain access
    /// group, not a per-item access list, so it never asks.
    #[cfg(target_os = "macos")]
    mod protected {
        use super::SERVICE;
        use security_framework::passwords::{
            PasswordOptions, generic_password, set_generic_password_options,
        };
        fn options(account: &str) -> PasswordOptions {
            let mut options = PasswordOptions::new_generic_password(SERVICE, account);
            options.use_protected_keychain();
            options
        }
        /// `Ok(None)` when there is no key yet; `Err` is the OSStatus.
        pub fn read(account: &str) -> Result<Option<[u8; 32]>, i32> {
            match generic_password(options(account)) {
                Ok(bytes) => bytes.try_into().map(Some).map_err(|_| -26275), // errSecDecode
                Err(e) if e.code() == -25300 => Ok(None),
                Err(e) => Err(e.code()),
            }
        }
        pub fn write(account: &str, key: &[u8; 32]) -> Result<(), security_framework::base::Error> {
            set_generic_password_options(key, options(account))
        }
    }

    #[cfg(windows)]
    pub fn load_or_create(dir: &Path) -> Result<[u8; 32], KeyError> {
        let path = dir.join("key.dpapi");
        match std::fs::read(&path) {
            Ok(sealed) => dpapi::unprotect(&sealed)?
                .try_into()
                .map_err(|_| KeyError::KeyDamaged),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let key = fresh();
                let sealed = dpapi::protect(&key)?;
                std::fs::create_dir_all(dir)
                    .and_then(|_| {
                        let mut file = tempfile::NamedTempFile::new_in(dir)?;
                        file.write_all(&sealed)?;
                        file.as_file().sync_all()?;
                        file.persist(&path).map_err(|e| e.error)?;
                        Ok(())
                    })
                    .map_err(KeyError::KeyWrite)?;
                Ok(key)
            }
            Err(e) => Err(KeyError::KeyRead(e)),
        }
    }

    /// Linux: the freedesktop Secret Service (GNOME Keyring, KWallet) over a
    /// pure-Rust D-Bus connection. Without one, the Vault is unavailable; there is no
    /// plaintext fallback.
    #[cfg(target_os = "linux")]
    pub fn load_or_create(_: &Path) -> Result<[u8; 32], KeyError> {
        use secret_service::{EncryptionType, blocking::SecretService};
        use std::collections::HashMap;
        let unavailable = |e: secret_service::Error| KeyError::KeyringUnavailable(e.to_string());
        let service = SecretService::connect(EncryptionType::Dh).map_err(unavailable)?;
        let collection = service.get_default_collection().map_err(unavailable)?;
        collection.ensure_unlocked().map_err(unavailable)?;
        let attributes = || {
            HashMap::from([
                ("application", "io.github.lawkitt.mdoc"),
                ("kind", "case-key"),
            ])
        };
        let found = collection.search_items(attributes()).map_err(unavailable)?;
        if let Some(item) = found.first() {
            return item
                .get_secret()
                .map_err(unavailable)?
                .try_into()
                .map_err(|_| KeyError::KeyringDamaged);
        }
        let key = fresh();
        collection
            .create_item(
                "mdoc Vault key",
                attributes(),
                &key,
                false,
                "application/octet-stream",
            )
            .map_err(|e| KeyError::KeyringStore(e.to_string()))?;
        Ok(key)
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    pub fn load_or_create(_: &Path) -> Result<[u8; 32], KeyError> {
        Err(KeyError::NoKeyStore)
    }

    /// The Vault key slot's account (macOS) or kind (Linux): written only
    /// by a recovery key, read before the OS key.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    const VAULT_ACCOUNT: &str = "vault-key";

    /// Windows: the slot's DPAPI-sealed file in mdoc's app data folder,
    /// beside the Vault's folder and never inside it, so a copied Vault
    /// carries no key sealed to another computer.
    #[cfg(windows)]
    fn vault_slot_file(mdoc: &Path) -> std::path::PathBuf {
        mdoc.join(format!("{}-key.dpapi", vault_folder()))
    }

    #[cfg(windows)]
    pub fn load_vault_slot(mdoc: &Path, _quiet: bool) -> Result<super::Slot, KeyError> {
        match std::fs::read(vault_slot_file(mdoc)) {
            Ok(sealed) => dpapi::unprotect(&sealed)?
                .try_into()
                .map(super::Slot::Key)
                .map_err(|_| KeyError::KeyDamaged),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(super::Slot::Missing),
            Err(e) => Err(KeyError::KeyRead(e)),
        }
    }

    #[cfg(windows)]
    pub fn store_vault_slot(mdoc: &Path, key: &[u8; 32]) -> Result<(), KeyError> {
        let sealed = dpapi::protect(key)?;
        std::fs::create_dir_all(mdoc)
            .and_then(|_| {
                let mut file = tempfile::NamedTempFile::new_in(mdoc)?;
                file.write_all(&sealed)?;
                file.as_file().sync_all()?;
                file.persist(vault_slot_file(mdoc)).map_err(|e| e.error)?;
                Ok(())
            })
            .map_err(KeyError::KeyWrite)
    }

    /// macOS: the same Keychain as the OS key, under the slot's account.
    #[cfg(target_os = "macos")]
    pub fn load_vault_slot(_: &Path, quiet: bool) -> Result<Slot, KeyError> {
        match usable_keychain() {
            Keychain::Release => login(SERVICE, VAULT_ACCOUNT, quiet),
            Keychain::Dev => login(DEV_SERVICE, VAULT_ACCOUNT, quiet),
            Keychain::Protected => {
                super::moving::vault_slot(&MacKeys { quiet }, ACCOUNT, VAULT_ACCOUNT)
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub fn store_vault_slot(_: &Path, key: &[u8; 32]) -> Result<(), KeyError> {
        use security_framework::passwords::set_generic_password;
        match usable_keychain() {
            // As in login_or_create, no access group.
            Keychain::Release => set_generic_password(SERVICE, VAULT_ACCOUNT, key),
            Keychain::Dev => set_generic_password(DEV_SERVICE, VAULT_ACCOUNT, key),
            Keychain::Protected => protected::write(VAULT_ACCOUNT, key),
        }
        .map_err(|e| KeyError::KeychainStore(e.to_string()))
    }

    /// Linux: a second Secret Service item, `kind=vault-key`.
    #[cfg(target_os = "linux")]
    pub fn load_vault_slot(_: &Path, _quiet: bool) -> Result<super::Slot, KeyError> {
        use secret_service::{EncryptionType, blocking::SecretService};
        let unavailable = |e: secret_service::Error| KeyError::KeyringUnavailable(e.to_string());
        let service = SecretService::connect(EncryptionType::Dh).map_err(unavailable)?;
        let collection = service.get_default_collection().map_err(unavailable)?;
        collection.ensure_unlocked().map_err(unavailable)?;
        let found = collection
            .search_items(vault_attributes())
            .map_err(unavailable)?;
        match found.first() {
            Some(item) => item
                .get_secret()
                .map_err(unavailable)?
                .try_into()
                .map(super::Slot::Key)
                .map_err(|_| KeyError::KeyringDamaged),
            None => Ok(super::Slot::Missing),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn store_vault_slot(_: &Path, key: &[u8; 32]) -> Result<(), KeyError> {
        use secret_service::{EncryptionType, blocking::SecretService};
        let unavailable = |e: secret_service::Error| KeyError::KeyringUnavailable(e.to_string());
        let service = SecretService::connect(EncryptionType::Dh).map_err(unavailable)?;
        let collection = service.get_default_collection().map_err(unavailable)?;
        collection.ensure_unlocked().map_err(unavailable)?;
        collection
            .create_item(
                "mdoc Vault key",
                vault_attributes(),
                key,
                true,
                "application/octet-stream",
            )
            .map_err(|e| KeyError::KeyringStore(e.to_string()))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn vault_attributes() -> std::collections::HashMap<&'static str, &'static str> {
        std::collections::HashMap::from([
            ("application", "io.github.lawkitt.mdoc"),
            ("kind", VAULT_ACCOUNT),
        ])
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    pub fn load_vault_slot(_: &Path, _quiet: bool) -> Result<super::Slot, KeyError> {
        Ok(super::Slot::Missing)
    }

    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    pub fn store_vault_slot(_: &Path, _: &[u8; 32]) -> Result<(), KeyError> {
        Err(KeyError::NoKeyStore)
    }

    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    fn fresh() -> [u8; 32] {
        <[u8; 32]>::generate()
    }

    #[cfg(windows)]
    #[allow(unsafe_code)] // DPAPI through Win32 (#897).
    mod dpapi {
        use super::KeyError;
        use windows_sys::Win32::{
            Foundation::LocalFree,
            Security::Cryptography::{
                CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
            },
        };
        fn run(input: &[u8], protect: bool) -> Result<Vec<u8>, KeyError> {
            let blob_in = CRYPT_INTEGER_BLOB {
                cbData: input.len() as u32,
                pbData: input.as_ptr() as *mut u8,
            };
            let mut blob_out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            // SAFETY: valid input blob; DPAPI allocates the output with
            // LocalAlloc, which is copied and then freed below.
            let ok = unsafe {
                if protect {
                    CryptProtectData(
                        &blob_in,
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        CRYPTPROTECT_UI_FORBIDDEN,
                        &mut blob_out,
                    )
                } else {
                    CryptUnprotectData(
                        &blob_in,
                        std::ptr::null_mut(),
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        CRYPTPROTECT_UI_FORBIDDEN,
                        &mut blob_out,
                    )
                }
            };
            if ok == 0 || blob_out.pbData.is_null() {
                return Err(KeyError::DataProtection);
            }
            // SAFETY: DPAPI returned cbData bytes at pbData.
            let bytes = unsafe {
                std::slice::from_raw_parts(blob_out.pbData, blob_out.cbData as usize).to_vec()
            };
            // SAFETY: the buffer was allocated by DPAPI with LocalAlloc.
            unsafe { LocalFree(blob_out.pbData as _) };
            Ok(bytes)
        }
        pub fn protect(input: &[u8]) -> Result<Vec<u8>, KeyError> {
            run(input, true)
        }
        pub fn unprotect(input: &[u8]) -> Result<Vec<u8>, KeyError> {
            run(input, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };

    /// An OS key store in memory: the OS key, the Vault key slot, and
    /// every read and write of each.
    #[derive(Default)]
    struct FakeKeys {
        os: Option<[u8; 32]>,
        slot: Option<[u8; 32]>,
        os_reads: usize,
        os_writes: usize,
    }

    impl FakeKeys {
        fn vault_key(&mut self, may_ask: bool) -> Result<Option<[u8; 32]>, KeyError> {
            let slot = match (self.slot, may_ask) {
                (_, true) => Slot::MayAsk,
                (Some(key), false) => Slot::Key(key),
                (None, false) => Slot::Missing,
            };
            let os = &mut self.os;
            let (reads, writes) = (&mut self.os_reads, &mut self.os_writes);
            slot_first(
                || Ok(slot),
                || {
                    *reads += 1;
                    // Created on first use, as the OS store does.
                    if os.is_none() {
                        *os = Some([9; 32]);
                        *writes += 1;
                    }
                    Ok(*os)
                },
            )
        }
    }

    #[test]
    fn the_vault_key_slot_is_read_before_the_os_key() {
        let mut keys = FakeKeys {
            os: Some([1; 32]),
            ..FakeKeys::default()
        };
        // No recovery key kept: the OS key is the Vault key.
        assert_eq!(keys.vault_key(false).unwrap(), Some([1; 32]));
        assert_eq!(keys.os_reads, 1);
        // A recovery key kept in the slot wins, and the OS key is not
        // even read.
        keys.slot = Some([2; 32]);
        assert_eq!(keys.vault_key(false).unwrap(), Some([2; 32]));
        assert_eq!(keys.os_reads, 1);
        // A slot that would ask asks first: nothing is read behind it.
        assert_eq!(keys.vault_key(true).unwrap(), None);
        assert_eq!(keys.os_reads, 1);
        // The OS key was never written, and is still the old one.
        assert_eq!((keys.os, keys.os_writes), (Some([1; 32]), 0));
    }

    #[test]
    fn a_slot_error_is_reported_and_never_falls_back_to_the_os_key() {
        let mut read = false;
        let result = slot_first(
            || Err(KeyError::KeyDamaged),
            || {
                read = true;
                Ok(Some([1; 32]))
            },
        );
        assert!(matches!(result, Err(KeyError::KeyDamaged)));
        assert!(!read);
    }

    /// A Mac's two keychains in memory, as a protected build uses them.
    #[derive(Default)]
    struct FakeMac {
        protected: RefCell<HashMap<String, [u8; 32]>>,
        login: RefCell<HashMap<String, [u8; 32]>>,
        login_asks: bool,
        login_reads: Cell<usize>,
        write_fails: bool,
        /// What a write leaves instead of the key.
        damages: Option<[u8; 32]>,
        /// A stop before the delete, or macOS refusing it.
        keeps_login: bool,
        /// Another mdoc finishes its move between this one's first look at
        /// the data protection keychain and its look at the login keychain.
        other_moves: bool,
    }

    impl moving::Keys for FakeMac {
        fn protected(&self, account: &str) -> Result<Option<[u8; 32]>, KeyError> {
            Ok(self.protected.borrow().get(account).copied())
        }
        fn protect(&self, account: &str, key: &[u8; 32]) -> Result<(), KeyError> {
            if self.write_fails {
                return Err(KeyError::KeychainStore("full".into()));
            }
            let kept = self.damages.unwrap_or(*key);
            self.protected.borrow_mut().insert(account.into(), kept);
            Ok(())
        }
        fn login(&self, account: &str) -> Result<Slot, KeyError> {
            self.login_reads.set(self.login_reads.get() + 1);
            if self.other_moves
                && let Some(key) = self.login.borrow_mut().remove(account)
            {
                self.protected.borrow_mut().insert(account.into(), key);
            }
            Ok(match self.login.borrow().get(account) {
                Some(_) if self.login_asks => Slot::MayAsk,
                Some(key) => Slot::Key(*key),
                None => Slot::Missing,
            })
        }
        fn forget_login(&self, account: &str, key: &[u8; 32]) {
            let mut login = self.login.borrow_mut();
            if !self.keeps_login && login.get(account) == Some(key) {
                login.remove(account);
            }
        }
    }

    impl FakeMac {
        fn with_login(keys: &[(&str, u8)]) -> Self {
            let login = keys.iter().map(|(a, k)| (a.to_string(), [*k; 32]));
            FakeMac {
                login: RefCell::new(login.collect()),
                ..FakeMac::default()
            }
        }
        fn vault_key(&self) -> Result<Option<[u8; 32]>, KeyError> {
            slot_first(
                || moving::vault_slot(self, "case-key", "vault-key"),
                || moving::os_key(self, "case-key", || [9; 32]),
            )
        }
        fn holds(&self, protected: &[(&str, u8)], login: &[(&str, u8)]) {
            let map = |keys: &[(&str, u8)]| -> HashMap<String, [u8; 32]> {
                let keys = keys.iter().map(|(a, k)| (a.to_string(), [*k; 32]));
                keys.collect()
            };
            assert_eq!(*self.protected.borrow(), map(protected));
            assert_eq!(*self.login.borrow(), map(login));
        }
    }

    #[test]
    fn a_protected_build_moves_the_os_key_once_and_keeps_it() {
        let mac = FakeMac::with_login(&[("case-key", 1)]);
        assert_eq!(mac.vault_key().unwrap(), Some([1; 32]));
        mac.holds(&[("case-key", 1)], &[]);
        // The next launch reads only the moved key, never the login keychain.
        let reads = mac.login_reads.get();
        assert_eq!(mac.vault_key().unwrap(), Some([1; 32]));
        assert_eq!(mac.login_reads.get(), reads);
        mac.holds(&[("case-key", 1)], &[]);
    }

    #[test]
    fn a_kept_recovery_key_moves_too_and_still_wins() {
        let mac = FakeMac::with_login(&[("case-key", 1), ("vault-key", 2)]);
        for _ in 0..2 {
            assert_eq!(mac.vault_key().unwrap(), Some([2; 32]));
            mac.holds(&[("vault-key", 2)], &[("case-key", 1)]);
        }
    }

    #[test]
    fn a_move_stopped_before_its_delete_opens_the_same_vault() {
        for account in ["case-key", "vault-key"] {
            let mut mac = FakeMac::with_login(&[(account, 1)]);
            mac.keeps_login = true;
            for _ in 0..2 {
                assert_eq!(mac.vault_key().unwrap(), Some([1; 32]));
                mac.holds(&[(account, 1)], &[(account, 1)]);
            }
        }
    }

    #[test]
    fn a_move_by_another_mdoc_is_used_and_never_written_over() {
        for account in ["case-key", "vault-key"] {
            let mut mac = FakeMac::with_login(&[(account, 1)]);
            mac.other_moves = true;
            assert_eq!(mac.vault_key().unwrap(), Some([1; 32]));
            mac.holds(&[(account, 1)], &[]);
        }
    }

    #[test]
    fn a_key_that_is_not_kept_is_never_deleted_from_the_login_keychain() {
        for account in ["case-key", "vault-key"] {
            let mut mac = FakeMac::with_login(&[(account, 1)]);
            mac.write_fails = true;
            assert!(matches!(mac.vault_key(), Err(KeyError::KeychainStore(_))));
            mac.holds(&[], &[(account, 1)]);

            let mut mac = FakeMac::with_login(&[(account, 1)]);
            mac.damages = Some([7; 32]);
            assert!(matches!(mac.vault_key(), Err(KeyError::KeychainStore(_))));
            mac.holds(&[(account, 7)], &[(account, 1)]);
        }
    }

    #[test]
    fn a_login_key_that_would_ask_moves_and_creates_nothing() {
        for account in ["case-key", "vault-key"] {
            let mut mac = FakeMac::with_login(&[(account, 1)]);
            mac.login_asks = true;
            assert_eq!(mac.vault_key().unwrap(), None);
            mac.holds(&[], &[(account, 1)]);
        }
    }

    #[test]
    fn a_first_key_is_created_in_the_data_protection_keychain() {
        let mac = FakeMac::default();
        assert_eq!(mac.vault_key().unwrap(), Some([9; 32]));
        assert_eq!(mac.vault_key().unwrap(), Some([9; 32]));
        mac.holds(&[("case-key", 9)], &[]);
    }

    #[test]
    fn a_dev_profile_key_file_is_created_once_and_replaced_by_a_kept_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dev_key::file(&dir.path().join("profile"));
        let first = dev_key::load_or_create(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), first);
        assert_eq!(dev_key::load_or_create(&path).unwrap(), first);
        // A second mdoc that found no key keeps the first one's.
        let other = dir.path().join("other.key");
        std::fs::write(&other, [3; 32]).unwrap();
        assert!(matches!(
            dev_key::write(&other, &[4; 32], false),
            Err(KeyError::KeyWrite(e)) if e.kind() == std::io::ErrorKind::AlreadyExists
        ));
        assert_eq!(dev_key::load_or_create(&other).unwrap(), [3; 32]);
        dev_key::store(&path, &[7; 32]).unwrap();
        assert_eq!(dev_key::load_or_create(&path).unwrap(), [7; 32]);
        std::fs::write(&path, b"short").unwrap();
        assert!(matches!(
            dev_key::load_or_create(&path),
            Err(KeyError::KeyDamaged)
        ));
    }

    /// The guard covers the slot: a test that reaches for the OS Vault key,
    /// to read or to keep one, fails at once.
    #[cfg(feature = "deny-os-services")]
    #[test]
    #[should_panic(expected = "a test asked the OS for the Vault key, to store it")]
    fn storing_a_vault_key_in_a_test_panics() {
        let _ = store_vault_key(&[1; 32]);
    }

    #[cfg(feature = "deny-os-services")]
    #[test]
    #[should_panic(expected = "a test asked the OS for the Vault key")]
    fn reading_the_vault_key_in_a_test_panics() {
        let _ = vault_key(true);
    }
}
