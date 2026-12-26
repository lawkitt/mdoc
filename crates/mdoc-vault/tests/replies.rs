//! AI Replies through the Vault's public interface (#1091, Testing
//! Decisions, two handles on one folder): whose they are, the Restore
//! extension's handle, and what a delete or a crash leaves of them.
mod common;

use common::{Folder, KEY, add, copied, handed, new_project};
use mdoc_vault::{
    Fault, FaultHook, ManifestCheck, ObjectKind, ProjectDocuments, Reply, ReplyHandle, ReplyOwner,
    SharedFrom, Stage, Vault, VaultError,
};
use std::{path::PathBuf, sync::Arc};

fn save(vault: &Vault, from: &SharedFrom, markdown: &str) -> Reply {
    let app = Some("Claude".into());
    let saved = vault.receive_reply(from, "Reply".into(), app, markdown);
    saved.unwrap().0
}

/// The reply as the user reads it.
fn shown(vault: &Vault, reply: &str) -> String {
    let (reply, mut known) = vault.open_reply(reply).unwrap();
    known.project().shown(&reply.open())
}

fn ids(replies: &[mdoc_vault::ReplySummary]) -> Vec<String> {
    replies.iter().map(|r| r.id.clone()).collect()
}

fn files(dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// A reply keeps its text as received, sealed, and reads the same people
/// after a reopen; an alias nobody was given stays as it came.
#[test]
fn a_reply_is_kept_as_received_and_sealed() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Ivanov");
    let people = ["Anna Ivanova", "Boris Petrov"];
    let text = "Anna Ivanova wrote to Boris Petrov.";
    handed(&vault, Some(&project), text, &people);
    let text = "Person 1 wrote to PERSON_2; PERSON_9 and PERSON_2 agree.";
    let reply = save(&vault, &SharedFrom::Project(project.clone()), text);
    assert_eq!(reply.markdown, text, "as received");
    assert_eq!(reply.source_app.as_deref(), Some("Claude"));
    let replies = files(&folder.root.join("replies"));
    assert_eq!(replies.len(), 1);
    let bytes = std::fs::read(&replies[0]).unwrap();
    for plain in [b"PERSON_9".as_slice(), b"Claude"] {
        assert!(!bytes.windows(plain.len()).any(|w| w == plain));
    }
    drop(vault);
    let vault = folder.open();
    assert_eq!(vault.reply(&reply.id).unwrap(), reply);
    let read = "Anna Ivanova wrote to Boris Petrov; PERSON_9 and Boris Petrov agree.";
    assert_eq!(shown(&vault, &reply.id), read);
    assert_eq!(ids(&vault.replies()), std::slice::from_ref(&reply.id));
    assert_eq!(ids(&vault.project_replies(&project)), [reply.id]);
}

/// The Restore extension's path: a [`ReplyHandle`] opened on
/// a stale manifest reads the Projects and Documents as the files hold
/// them, saves replies for a Project and for an Unfiled document, and
/// never writes the manifest: not at open, not on save, not on drop. The
/// app picks the replies up through `refresh()`.
#[test]
fn the_extensions_handle_writes_only_replies() {
    let folder = Folder::new();
    let app = folder.open();
    let ivanov = new_project(&app, "Ivanov");
    handed(
        &app,
        Some(&ivanov),
        "Anna Ivanova wrote.",
        &["Anna Ivanova"],
    );
    let memo = handed(&app, None, "Carl Fox wrote.", &["Carl Fox"]);
    let manifest = folder.root.join("manifest.enc");
    drop(app);
    let stale = std::fs::read(&manifest).unwrap();
    // Another handle adds a Project and rewrites the manifest; putting the
    // old one back leaves it stale.
    let petrov = new_project(&folder.open(), "Petrov");
    std::fs::write(&manifest, &stale).unwrap();
    let before = folder.files();

    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    assert_eq!(extension.opened(), ManifestCheck::Stale);
    assert_eq!(folder.files(), before, "the open writes nothing");
    let mut names: Vec<_> = extension.projects().into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["Ivanov", "Petrov"], "read as the files hold them");
    assert_eq!(extension.documents_in(None).len(), 1);
    assert_eq!(extension.documents_in(Some(&ivanov)).len(), 1);
    assert_eq!(extension.project(&petrov).unwrap().id, petrov);
    assert_eq!(extension.document(&memo).unwrap().id, memo);

    let save = |from: SharedFrom, markdown: &str| {
        let app = Some("Claude".into());
        let saved = extension.receive_reply(&from, "Reply".into(), app, markdown);
        saved.unwrap().0
    };
    let for_project = save(SharedFrom::Project(ivanov.clone()), "PERSON_1 agrees.");
    let for_memo = save(SharedFrom::Document(memo.clone()), "PERSON_2 agrees.");
    assert_eq!(for_memo.owner, ReplyOwner::Document(memo.clone()));
    assert_eq!(extension.reply(&for_memo.id).unwrap(), for_memo);
    assert_eq!(
        ids(&extension.project_replies(&ivanov)),
        std::slice::from_ref(&for_project.id)
    );
    assert_eq!(
        ids(&extension.document_replies(&memo)),
        std::slice::from_ref(&for_memo.id)
    );
    assert!(!extension.refresh().unwrap());
    drop(extension);

    // Only the two reply files were added; every other byte is as it was.
    let after = folder.files();
    let added: Vec<_> = (after.iter())
        .filter(|(path, bytes)| before.get(*path) != Some(*bytes))
        .map(|(path, _)| path.parent().unwrap().to_path_buf())
        .collect();
    assert_eq!(
        added,
        [folder.root.join("replies"), folder.root.join("replies")]
    );
    assert_eq!(after.len(), before.len() + 2);
    assert_eq!(
        std::fs::read(&manifest).unwrap(),
        stale,
        "never the manifest"
    );

    let app = folder.open();
    assert_eq!(app.opened(), ManifestCheck::Stale);
    assert_eq!(
        ids(&app.project_replies(&ivanov)),
        std::slice::from_ref(&for_project.id)
    );
    assert_eq!(shown(&app, &for_project.id), "Anna Ivanova agrees.");
    assert_eq!(shown(&app, &for_memo.id), "Carl Fox agrees.");
}

/// A refresh that finds changes leaves the extension's handle nothing to
/// write, so its drop never waits for `.lock` while the app holds it.
#[test]
fn the_extensions_handle_drops_without_the_lock() {
    let folder = Folder::new();
    let app = folder.open();
    let extension = ReplyHandle::open(&folder.root, &KEY).unwrap();
    new_project(&app, "Ivanov");
    assert!(extension.refresh().unwrap());
    let held = std::fs::File::options()
        .write(true)
        .open(folder.root.join(".lock"))
        .unwrap();
    held.lock().unwrap();
    let (done, dropped) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(extension);
        let _ = done.send(());
    });
    let waited = dropped.recv_timeout(std::time::Duration::from_secs(5));
    held.unlock().unwrap();
    assert!(waited.is_ok(), "the drop waited for the lock");
}

/// The extension's handle is refused a folder sealed with another key, as
/// the app's is, and writes nothing to it.
#[test]
fn the_extensions_handle_needs_the_vaults_key() {
    let folder = Folder::new();
    new_project(&folder.open(), "Ivanov");
    let before = folder.files();
    assert!(matches!(
        ReplyHandle::open(&folder.root, &[8; 32]),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(folder.files(), before);
}

/// Deleting a reply's owner deletes it: a Project's replies go with the
/// Project, an Unfiled Document's with the Document. Replies another handle
/// saved go too.
#[test]
fn deleting_an_owner_deletes_its_replies() {
    let folder = Folder::new();
    let vault = folder.open();
    let other = folder.open();
    let note = handed(&vault, None, "Ann Lee.", &["Ann Lee"]);
    let of_note = save(&other, &SharedFrom::Document(note.clone()), "PERSON_1.");
    assert_eq!(of_note.owner, ReplyOwner::Document(note.clone()));
    vault.discard_documents(&[&note], |_| true).unwrap();
    assert!(matches!(
        vault.reply(&of_note.id),
        Err(VaultError::NotFound { .. })
    ));
    for documents in [ProjectDocuments::MoveToUnfiled, ProjectDocuments::Delete] {
        let project = new_project(&vault, "Memo");
        let letter = add(&vault, None, "Letter", "Bob Hart.");
        let own = save(&vault, &SharedFrom::Document(letter.clone()), "Fine.");
        vault.file_document(&letter, None, Some(&project)).unwrap();
        let from = SharedFrom::Document(letter.clone());
        let projects = save(&other, &from, "Agreed.");
        assert_eq!(projects.owner, ReplyOwner::Project(project.clone()));
        vault.discard_project(&project, documents, None).unwrap();
        assert!(vault.reply(&projects.id).is_err());
        match documents {
            ProjectDocuments::MoveToUnfiled => {
                assert_eq!(ids(&vault.document_replies(&letter)), [own.id]);
                vault.discard_documents(&[&letter], |_| true).unwrap();
            }
            ProjectDocuments::Delete => assert!(vault.reply(&own.id).is_err()),
        }
    }
    assert!(vault.replies().is_empty());
    assert!(files(&folder.root.join("replies")).is_empty());
    vault.flush().unwrap();
    drop((vault, other));
    assert!(folder.open().replies().is_empty());
}

/// What the delete question says (#2069): an Unfiled letter goes with its own
/// replies, and a Project it was in keeps its names and replies.
#[test]
fn a_project_keeps_its_replies_after_a_letter_that_left_it_is_deleted() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = handed(&vault, None, "Ann Lee.", &["Ann Lee"]);
    let from = SharedFrom::Document(letter.clone());
    let own = save(&vault, &from, "PERSON_1.");
    let project = new_project(&vault, "Memo");
    vault.file_document(&letter, None, Some(&project)).unwrap();
    copied(&vault, &letter);
    let there = save(&vault, &from, "PERSON_1.");
    assert_eq!(there.owner, ReplyOwner::Project(project));
    vault.file_document(&letter, None, None).unwrap();

    assert!(vault.discard_documents(&[&letter], |_| true).unwrap());
    assert!(vault.reply(&own.id).is_err());
    assert_eq!(shown(&vault, &there.id), "Ann Lee.");
}

/// A crash saving a reply leaves it whole or absent, and the next open
/// sweeps what the crash left.
#[test]
fn a_crash_saving_a_reply_leaves_it_whole_or_absent() {
    for stage in [Stage::BeforeRename, Stage::AfterRename] {
        let folder = Folder::new();
        let vault = folder.open();
        let letter = handed(&vault, None, "Bob Hart.", &["Bob Hart"]);
        drop(vault);
        let hook: FaultHook =
            Arc::new(
                move |step| match step.kind == ObjectKind::Reply && step.stage == stage {
                    true => Fault::Crash,
                    false => Fault::Continue,
                },
            );
        let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        let from = SharedFrom::Document(letter);
        let crashed = vault.receive_reply(&from, "Reply".into(), None, "PERSON_1.");
        assert!(matches!(crashed, Err(VaultError::Crashed)));
        drop(vault);
        let vault = folder.open();
        let replies = vault.replies();
        assert_eq!(replies.len(), usize::from(stage == Stage::AfterRename));
        for reply in &replies {
            assert_eq!(shown(&vault, &reply.id), "Bob Hart.");
        }
        assert_eq!(files(&folder.root.join("replies")).len(), replies.len());
    }
}
