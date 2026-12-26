//! The Vault's files: each write that must be on the disk before the next one
//! asks here, and so does each open and rename of a file that another program
//! may hold.
use std::{fs::File, io, path::Path};
#[cfg(windows)]
use std::{thread::sleep, time::Duration};

/// How long [`when_free`] waits before each further try, in milliseconds:
/// about a second in all.
#[cfg(windows)]
const WAITS: [u64; 9] = [1, 4, 10, 25, 60, 100, 200, 300, 300];

/// `attempt`, tried again for about a second where another program holds the
/// file. On Windows a virus scanner, the search indexer or a backup does so
/// for a moment. That looks the same as a missing permission, which is still
/// the error in the end.
pub(crate) fn when_free<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    #[cfg(windows)]
    for wait in WAITS {
        match attempt() {
            Err(error) if is_held(&error) => sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    attempt()
}

#[cfg(windows)]
fn is_held(error: &io::Error) -> bool {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_DELETE_PENDING, ERROR_SHARING_VIOLATION,
    };
    let held = [
        ERROR_ACCESS_DENIED,
        ERROR_DELETE_PENDING,
        ERROR_SHARING_VIOLATION,
    ];
    (error.raw_os_error()).is_some_and(|code| held.contains(&code.cast_unsigned()))
}

/// [`File::open`], [`when_free`].
pub(crate) fn open(path: &Path) -> io::Result<File> {
    when_free(|| File::open(path))
}

/// Puts `temp` at `to`, over what is there, [`when_free`].
pub(crate) fn persist(temp: tempfile::NamedTempFile, to: &Path) -> io::Result<()> {
    let mut left = Some(temp);
    when_free(|| match left.take().map(|temp| temp.persist(to)) {
        Some(Err(error)) => {
            left = Some(error.file);
            Err(error.error)
        }
        _ => Ok(()),
    })
}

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
