//! The time a screen shows or the app stamps: the system's, unless the
//! headless renders pinned the Vault's render clock (#1478).
use std::time::{SystemTime, UNIX_EPOCH};

/// The time now, to show or to count from.
pub(crate) fn now() -> SystemTime {
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    if let Some(at) = mdoc_vault::time_for_renders() {
        return UNIX_EPOCH + std::time::Duration::from_secs(at);
    }
    SystemTime::now()
}

/// The time now, to stamp a change with. In renders each is a second after
/// the last, the Vault's included.
pub(crate) fn stamp() -> SystemTime {
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    if let Some(at) = mdoc_vault::stamp_for_renders() {
        return UNIX_EPOCH + std::time::Duration::from_secs(at);
    }
    SystemTime::now()
}

/// `at` in seconds since the Unix epoch, as the Vault stamps its records.
pub(crate) fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The headless renders' fixed clock, from its start. A test build never
/// pins it.
#[cfg(all(
    debug_assertions,
    feature = "headless-renders",
    any(target_os = "macos", target_os = "windows")
))]
pub(crate) fn pin_for_renders() {
    #[cfg(not(test))]
    mdoc_vault::pin_clock_for_renders();
}
