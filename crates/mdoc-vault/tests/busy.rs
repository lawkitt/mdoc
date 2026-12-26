//! A Vault file that another program holds, as a virus scanner or the search
//! indexer does on Windows.
#![cfg(windows)]
mod common;

use common::{Folder, add};
use mdoc_vault::VaultError;
use std::{
    fs::File,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// As Windows names it.
const FILE_SHARE_READ: u32 = 1;

/// `file` open so that nobody else may replace or remove it, nor read it
/// unless `readable`.
fn hold(file: &Path, readable: bool) -> File {
    let mut options = File::options();
    options
        .read(true)
        .share_mode(u32::from(readable) * FILE_SHARE_READ);
    options.open(file).unwrap()
}

#[test]
fn a_file_that_is_held_for_a_moment_is_saved_and_read() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "Letter", "It rained.");
    let file = folder.root.join(format!("docs/{letter}/doc.enc"));
    let held_for_a_moment = |readable, action: &dyn Fn()| {
        let held = hold(&file, readable);
        thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            action();
        });
    };
    held_for_a_moment(true, &|| {
        vault.set_notes(&letter, "Call them.".into()).unwrap();
    });
    held_for_a_moment(false, &|| {
        let stored = folder.open().document(&letter).unwrap();
        assert_eq!(stored.notes, "Call them.");
    });
    held_for_a_moment(true, &|| {
        assert!(vault.discard_documents(&[&letter], |_| true).unwrap());
    });
    assert!(!file.exists());
}

#[test]
fn a_file_that_stays_held_is_an_error_and_holds_up_no_other() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "Letter", "It rained.");
    let other = add(&vault, None, "Other", "It snowed.");
    let held = hold(&folder.root.join(format!("docs/{letter}/doc.enc")), false);
    let read = vault.document(&letter);
    assert!(matches!(read, Err(VaultError::Io(_))), "{read:?}");
    vault.refresh().unwrap();
    let start = Instant::now();
    for _ in 0..5 {
        vault.refresh().unwrap();
        assert!(vault.document(&other).is_ok());
    }
    assert!(start.elapsed() < Duration::from_secs(3));
    drop(held);
    assert!(vault.document(&letter).is_ok());
}
