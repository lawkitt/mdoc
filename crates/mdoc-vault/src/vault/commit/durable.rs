//! The commit's renames and removals, each durable before the next step
//! (#1595 b): on Unix a rename, then a sync of its folder; on Windows,
//! which offers no sync of a folder, `MoveFileExW` with write-through.
use crate::seal::{MAX_FILE, TEMP_PREFIX};
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

/// Rename `from` over `to`: on Windows durable when it returns, on Unix
/// once [`sync_dir`] of `to`'s folder does.
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return windows::move_through(from, to);
    #[cfg(not(windows))]
    std::fs::rename(from, to)
}

/// Make the renames and removals in `dir` durable; a folder that is not
/// there holds none. Nothing on Windows, where [`rename`] writes through.
pub(super) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(test)]
    SYNCED.with_borrow_mut(|synced| synced.push(dir.to_path_buf()));
    #[cfg(unix)]
    match File::open(dir) {
        Ok(dir) => dir.sync_all()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Each folder [`sync_dir`] was asked to sync on this thread, in order.
    pub(super) static SYNCED: std::cell::RefCell<Vec<std::path::PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Remove `path` durably: [`rename`]d to a temp name and its folder
/// synced, then zeroed and removed. A crash after the rename leaves a
/// temp file the next open sweeps.
pub(super) fn retire(path: &Path) -> io::Result<()> {
    retire_unless(path, || false).map(drop)
}

/// [`retire`], asking `stop` once the rename is done and before its
/// folder is synced: true leaves it there, as a crash would, and is
/// returned.
pub(super) fn retire_unless(path: &Path, stop: impl FnOnce() -> bool) -> io::Result<bool> {
    let (Some(dir), true) = (path.parent(), path.try_exists()?) else {
        return Ok(false);
    };
    let doomed = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .tempfile_in(dir)?
        .into_temp_path();
    rename(path, &doomed)?;
    if stop() {
        let _ = doomed.keep();
        return Ok(true);
    }
    sync_dir(dir)?;
    let len = std::fs::metadata(&doomed)?.len();
    {
        let mut file = File::options().write(true).open(&doomed)?;
        file.write_all(&vec![0; len.min(MAX_FILE) as usize])?;
        file.sync_all()?;
    }
    doomed.close().map(|()| false)
}

#[cfg(windows)]
#[allow(unsafe_code)] // MoveFileExW through Win32 (#897).
mod windows {
    use std::{io, os::windows::ffi::OsStrExt, path::Path};
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// Replace `to` with `from`, returning once the move is on the disk.
    pub(super) fn move_through(from: &Path, to: &Path) -> io::Result<()> {
        let (from, to) = (wide(from), wide(to));
        let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
        // SAFETY: both are NUL-terminated UTF-16 paths that outlive the call.
        let moved = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) };
        if moved == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{rename, retire, sync_dir};

    /// The write-through path on Windows, the rename and folder sync
    /// elsewhere: a rename replaces the target, a retire removes it.
    #[test]
    fn renames_replace_and_retire_removes() {
        let temp = tempfile::tempdir().unwrap();
        let (from, to) = (temp.path().join("from"), temp.path().join("to"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        rename(&from, &to).unwrap();
        sync_dir(temp.path()).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(!from.exists());
        retire(&to).unwrap();
        assert!(!to.exists());
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
        retire(&to).unwrap();
        sync_dir(&temp.path().join("absent")).unwrap();
    }
}
