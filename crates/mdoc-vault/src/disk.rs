//! The Vault's files made durable: each write that must be on the disk
//! before the next one asks here.
use std::{fs::File, io};

/// `file` is on the disk when it returns.
pub(crate) fn sync(file: &File) -> io::Result<()> {
    if skipped() {
        return Ok(());
    }
    file.sync_all()
}

/// Whether nothing waits for the disk. Never in an app: only a test that
/// asks for it, and not about what a power cut leaves.
pub(crate) fn skipped() -> bool {
    #[cfg(feature = "test-support")]
    return cfg!(debug_assertions) && SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "test-support"))]
    false
}

#[cfg(feature = "test-support")]
static SKIPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on no Vault of this process waits for the disk: a test of many
/// small steps spends nearly all its time there. Everything else of a write
/// stays as it is.
#[cfg(feature = "test-support")]
pub fn skip_disk_sync() {
    SKIPPED.store(true, std::sync::atomic::Ordering::Relaxed);
}
