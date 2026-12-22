//! Projects in the Vault through its public interface (#1091, Testing
//! Decisions, seam 1): their lists, moves between them and Unfiled, and
//! Project deletion, with Document ids in place of paths.
mod common;

use common::{Folder, KEY};
use mdoc_pii::Category;
use mdoc_vault::{
    Fault, FaultHook, NewDelivery, NewProject, NewReply, ObjectKind, Project, ProjectDocuments,
    ReplyOwner, Saved, UserLists, Vault, VaultError,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

fn new_project(vault: &Vault, name: &str) -> Project {
    common::new_project(vault, name, &[])
}

fn new_document(vault: &Vault, project: Option<&str>, title: &str, markdown: &str) -> String {
    let new = common::new_document(project, title, markdown);
    vault.create_document(new).unwrap().id
}

/// A reviewed document as a save leaves it: its text in aliases, in a
/// Project of its own.
fn saved(vault: &Vault, markdown: &str, title: &str) -> (String, String) {
    let project = new_project(vault, title);
    let document = new_document(vault, Some(&project.id), title, markdown);
    (project.id, document)
}

fn text(vault: &Vault, document: &str) -> String {
    vault.document(document).unwrap().markdown
}

fn ids_in(vault: &Vault, project: Option<&str>) -> Vec<String> {
    let mut ids: Vec<_> = vault
        .documents_in(project)
        .into_iter()
        .map(|d| d.id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn user_lists_are_sealed_and_survive_a_reopen() {
    let folder = Folder::new();
    assert_eq!(folder.open().user_lists().unwrap(), UserLists::default());
    let saved = folder
        .open()
        .update_user_lists(|lists| {
            lists.add_never("Supreme Court");
            lists.add_always("Acme Holdings", Category::Organization);
        })
        .unwrap();
    assert_eq!(saved.revision, 1);
    // A second handle, or the next launch, reads them.
    assert_eq!(folder.open().user_lists().unwrap(), saved);
    let bytes = std::fs::read(folder.root.join("user-lists.enc")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Acme"));
    // They are no Project or Document.
    let vault = folder.open();
    assert!(vault.projects().is_empty() && vault.documents().is_empty());
    // With only the lists in it, another key opens nothing and writes
    // nothing.
    let manifest = std::fs::read(folder.root.join("manifest.enc")).unwrap();
    assert!(matches!(
        Vault::open(&folder.root, &[8; 32]),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(
        std::fs::read(folder.root.join("manifest.enc")).unwrap(),
        manifest
    );
    // Lists sealed under another key in a Vault that opens are damaged,
    // and never overwritten.
    let foreign = Folder::new();
    Vault::open(&foreign.root, &[8; 32])
        .unwrap()
        .update_user_lists(|lists| {
            lists.add_never("Elsewhere");
        })
        .unwrap();
    let other = Folder::new();
    new_project(&other.open(), "Matter");
    let copied = std::fs::read(foreign.root.join("user-lists.enc")).unwrap();
    std::fs::write(other.root.join("user-lists.enc"), &copied).unwrap();
    let other_vault = other.open();
    assert!(matches!(
        other_vault.user_lists(),
        Err(VaultError::Damaged {
            kind: ObjectKind::UserLists,
            ..
        })
    ));
    assert!(other_vault.update_user_lists(|_| {}).is_err());
    assert_eq!(
        std::fs::read(other.root.join("user-lists.enc")).unwrap(),
        copied,
        "never overwritten"
    );
    // An older revision never overwrites a newer one.
    let mut newer = saved.clone();
    newer.revision = 3;
    newer.lists.add_never("Riverside");
    assert_eq!(vault.save_user_lists(&newer).unwrap(), Saved::Written);
    assert_eq!(vault.save_user_lists(&saved).unwrap(), Saved::Skipped);
    assert_eq!(folder.open().user_lists().unwrap(), newer);
    assert_eq!(vault.update_user_lists(|_| {}).unwrap().revision, 4);
}

// The mobile core's move.

/// A crash at any write of a move into a new Project leaves it whole or
/// not at all: the document in the new Project, or where it was with no
/// new Project behind (#1527 Decision 38).
#[test]
fn a_crash_moving_into_a_new_project_loses_nothing() {
    for at in 0.. {
        let folder = Folder::new();
        let (project, letter) = {
            let vault = folder.open();
            saved(&vault, "PERSON_1 wrote.", "Letter")
        };
        let steps = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook: FaultHook = {
            let steps = steps.clone();
            Arc::new(move |_| match steps.fetch_add(1, Ordering::SeqCst) == at {
                true => Fault::Crash,
                false => Fault::Continue,
            })
        };
        let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        let new = NewProject {
            name: "New".into(),
            ..NewProject::default()
        };
        let moved = vault.move_document_to_new_project(&letter, new);
        let crashed = matches!(moved, Err(VaultError::Crashed));
        assert!(crashed || moved.is_ok(), "{moved:?}");
        drop(vault);
        let vault = folder.open();
        let others: Vec<_> = (vault.projects().into_iter())
            .filter(|p| p.id != project)
            .collect();
        match others.as_slice() {
            [] => assert_eq!(
                ids_in(&vault, Some(&project)),
                std::slice::from_ref(&letter),
                "crash at write {at}"
            ),
            [new] => {
                assert_eq!(new.name, "New");
                assert_eq!(ids_in(&vault, Some(&new.id)), std::slice::from_ref(&letter));
                assert!(ids_in(&vault, Some(&project)).is_empty());
            }
            more => panic!("crash at write {at}: {more:?}"),
        }
        if !crashed {
            break;
        }
    }
}

// Deleting a Project.

/// A crash part way through deleting a Project keeps it with the
/// Documents not yet moved; deleting again finishes.
/// Review of #1145 (P1-2): a delete confirmed for some Documents deletes
/// nothing once another is filed in, and goes ahead with the ones asked
/// about. The Project's own AI replies are held to the same (review of
/// #1927).
#[test]
fn a_project_delete_goes_only_with_what_it_asked_about() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, first) = saved(&vault, "PERSON_1 wrote.", "Lease");
    let asked = vec![first.clone()];
    // Filed in while the question was up, as an import finishing would.
    let late = new_document(&vault, Some(&project), "Late", "PERSON_1 called.");
    let deleted = vault
        .delete_project_with(&project, ProjectDocuments::Delete, &asked, &[])
        .unwrap();
    assert!(!deleted);
    assert!(vault.project(&project).is_ok());
    let mut both = vec![first.clone(), late.clone()];
    both.sort();
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked again about both, while an AI's answer is saved.
    let reply = vault
        .save_reply(NewReply {
            owner: ReplyOwner::Project(project.clone()),
            title: "Answer".into(),
            source_app: None,
            markdown: "Agreed.".into(),
        })
        .unwrap()
        .id;
    let deleted = vault
        .delete_project_with(&project, ProjectDocuments::MoveToUnfiled, &both, &[])
        .unwrap();
    assert!(!deleted);
    assert!(vault.reply(&reply).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked about all of it: it goes.
    assert!(
        vault
            .delete_project_with(&project, ProjectDocuments::Delete, &both, &[reply])
            .unwrap()
    );
    assert!(vault.projects().is_empty());
    assert!(ids_in(&vault, None).is_empty());
}

/// Review of #1145, round 2 (P1): an Unfiled delete goes only while every
/// document it asked about is still Unfiled; one moved into a Project
/// meanwhile stops it, and nothing is deleted.
#[test]
fn an_unfiled_delete_stops_when_a_document_moved_into_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = new_document(&vault, None, "First", "Ann wrote.");
    let second = new_document(&vault, None, "Second", "Ben wrote.");
    let project = new_project(&vault, "Lease");
    let asked = vec![first.clone(), second.clone()];
    // Moved in while the question was up, as a folder sheet finishing would.
    vault
        .move_document(&second, Some(&project.id), &[])
        .unwrap()
        .done()
        .unwrap();
    assert!(!vault.delete_unfiled_documents(&asked).unwrap());
    assert_eq!(ids_in(&vault, None), vec![first.clone()]);
    assert_eq!(ids_in(&vault, Some(&project.id)), vec![second.clone()]);
    // Asked again about the one still Unfiled: it goes.
    assert!(
        vault
            .delete_unfiled_documents(std::slice::from_ref(&first))
            .unwrap()
    );
    assert!(ids_in(&vault, None).is_empty());
    assert!(vault.document(&first).is_err());
    assert_eq!(text(&vault, &second), "Ben wrote.");
}

/// The files of a Vault by path, but for the manifest, a cache, the
/// device's numbers, of which a crash may spend some, and a temp file one
/// left, which a later open sweeps.
fn records(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = common::files(root);
    files.retain(|path, _| {
        !["manifest.enc", "device.enc", ".lock"].contains(&path.as_str()) && !path.contains(".tmp-")
    });
    files
}

/// A crash at any write of a Project's delete, or of a Document's, leaves it
/// done whole or not at all: never a Project without its exit records, by
/// which replies to its text read, or half its Documents (#1962).
#[test]
fn a_crash_in_a_delete_leaves_all_of_it_done_or_none() {
    let folder = Folder::new();
    let (project, letter) = {
        let vault = folder.open();
        let ann = common::person("PERSON_1", &["Ann Lee"]);
        let project = common::new_project(&vault, "Lease", &[ann]).id;
        let letter = common::handed(&vault, &project, "PERSON_1 wrote.");
        common::handed(&vault, &project, "PERSON_1 called.");
        for owner in [
            ReplyOwner::Project(project.clone()),
            ReplyOwner::Document(letter.clone()),
        ] {
            let reply = NewReply {
                owner,
                title: "Reply".into(),
                source_app: None,
                markdown: "PERSON_1 agreed.".into(),
            };
            vault.save_reply(reply).unwrap();
        }
        let delivery = NewDelivery {
            app: "Claude".into(),
            title: None,
            markdown: "PERSON_1 paid.".into(),
            read: vec![letter.clone()],
            as_document: false,
        };
        vault.deliver_in(&project, delivery).unwrap();
        (project, letter)
    };
    let before = records(&folder.root);
    assert!(before.contains_key(&format!("records/{project}.enc")));
    assert!(before.contains_key(&format!("activity/{project}.enc")));
    type Delete<'a> = &'a dyn Fn(&Vault) -> Result<(), VaultError>;
    let deletes: [Delete<'_>; 3] = [
        &|vault| vault.delete_project(&project, ProjectDocuments::MoveToUnfiled),
        &|vault| vault.delete_project(&project, ProjectDocuments::Delete),
        &|vault| vault.delete_document(&letter),
    ];
    for (which, delete) in deletes.iter().enumerate() {
        // The files a delete with no crash leaves, the last run's.
        let mut left: Vec<Vec<String>> = Vec::new();
        for at in 0.. {
            let copy = Folder::new();
            for (path, bytes) in common::files(&folder.root) {
                let path = copy.root.join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
            let armed = Arc::new(AtomicBool::new(false));
            let steps = Arc::new(AtomicUsize::new(0));
            let hook: FaultHook = {
                let (armed, steps) = (armed.clone(), steps.clone());
                Arc::new(move |_| {
                    let crash =
                        armed.load(Ordering::SeqCst) && steps.fetch_add(1, Ordering::SeqCst) == at;
                    if crash { Fault::Crash } else { Fault::Continue }
                })
            };
            let vault = Vault::open_with_hook(&copy.root, &KEY, hook).unwrap();
            armed.store(true, Ordering::SeqCst);
            let deleted = delete(&vault);
            let crashed = matches!(deleted, Err(VaultError::Crashed));
            assert!(crashed || deleted.is_ok(), "{deleted:?}");
            drop((vault, copy.open()));
            let after = records(&copy.root);
            if after != before {
                left.push(after.into_keys().collect());
            }
            if !crashed {
                break;
            }
        }
        let done = left.last().unwrap();
        assert!(left.iter().all(|files| files == done), "{which}: {left:#?}");
        let gone = if which == 2 { &letter } else { &project };
        assert!(!done.iter().any(|path| path.contains(gone.as_str())));
    }
}

#[test]
fn deleting_a_project_moves_its_documents_to_unfiled_or_deletes_them() {
    let folder = Folder::new();
    let vault = folder.open();
    let (kept_project, brief) = saved(&vault, "PERSON_1 wrote.", "Kept");
    let notes = new_document(&vault, Some(&kept_project), "Notes", "No names.");
    let stale = vault.project(&kept_project).unwrap();
    vault
        .delete_project(&kept_project, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(vault.projects().is_empty());
    assert!(matches!(
        vault.project(&kept_project),
        Err(VaultError::NotFound { .. })
    ));
    assert_eq!(vault.save_project(&stale).unwrap(), Saved::Skipped);
    let mut both = vec![brief.clone(), notes.clone()];
    both.sort();
    assert_eq!(ids_in(&vault, None), both);
    let brief_doc = vault.document(&brief).unwrap();
    assert_eq!(brief_doc.markdown, "PERSON_1 wrote.");

    let (gone_project, gone) = saved(&vault, "PERSON_1 wrote.", "Gone");
    vault
        .delete_project(&gone_project, ProjectDocuments::Delete)
        .unwrap();
    assert!(matches!(
        vault.document(&gone),
        Err(VaultError::NotFound { .. })
    ));
    assert_eq!(ids_in(&vault, None), both);
    assert!(matches!(
        vault.delete_project(&gone_project, ProjectDocuments::Delete),
        Err(VaultError::NotFound { .. })
    ));
    drop(vault);
    let vault = folder.open();
    assert!(vault.projects().is_empty());
    assert_eq!(ids_in(&vault, None), both);
}

/// Undo of a move is never refused for what changed since
/// (docs/specs/names-moves.md, Undo): moved on since, it moves back
/// as an ordinary move; moved back by hand since, it finds it home.
#[test]
fn undoing_a_move_is_never_refused_for_a_move_since() {
    let folder = Folder::new();
    let vault = folder.open();
    let (a, document) = saved(&vault, "Nothing.", "A");
    let (b, _) = saved(&vault, "Nothing.", "B");
    let (c, _) = saved(&vault, "Nothing.", "C");
    let first = vault
        .move_document(&document, Some(&b), &[])
        .unwrap()
        .done()
        .unwrap();
    vault
        .move_document(&document, Some(&c), &[])
        .unwrap()
        .done()
        .unwrap();
    let back = vault.undo_move(&first.undo, &[]).unwrap().done().unwrap();
    assert_eq!(back.document.project.as_deref(), Some(a.as_str()));
    let second = vault
        .move_document(&document, Some(&b), &[])
        .unwrap()
        .done()
        .unwrap();
    vault
        .move_document(&document, Some(&a), &[])
        .unwrap()
        .done()
        .unwrap();
    let home = vault.undo_move(&second.undo, &[]).unwrap().done().unwrap();
    assert_eq!(home.document.project.as_deref(), Some(a.as_str()));
    assert_eq!(ids_in(&vault, Some(&a)), [document]);
}

/// #1706: a tab's write names the place its review read the names in,
/// checked under the write lock. After another handle moved the document,
/// the stale handle's write is refused as `Moved` and writes nothing; at
/// the place it is in now it is written.
#[test]
fn a_write_after_another_handle_moved_the_document_is_refused() {
    let folder = Folder::new();
    let (mine, theirs) = (folder.open(), folder.open());
    let lease = new_project(&mine, "Lease");
    let brief = new_project(&mine, "Brief");
    let id = new_document(&mine, Some(&lease.id), "Letter", "PERSON_1 wrote.");
    theirs
        .move_document(&id, Some(&brief.id), &[])
        .unwrap()
        .done()
        .unwrap();
    let before = mine.document(&id).unwrap();
    let write = |place: Option<&str>| {
        let revision = mine.document(&id).unwrap().revision;
        mine.update_document_at(&id, place, revision, |d| {
            d.markdown = "PERSON_1 wrote again.".into()
        })
    };
    assert!(matches!(write(Some(&lease.id)), Err(VaultError::Moved)));
    assert!(matches!(write(None), Err(VaultError::Moved)));
    let after = mine.document(&id).unwrap();
    assert_eq!(
        (after.revision, &after.markdown),
        (before.revision, &before.markdown)
    );
    assert_eq!(after.project.as_deref(), Some(brief.id.as_str()));

    let written = write(Some(&brief.id)).unwrap();
    assert_eq!(written.markdown, "PERSON_1 wrote again.");
    theirs
        .move_document(&id, None, &[])
        .unwrap()
        .done()
        .unwrap();
    assert!(matches!(write(Some(&brief.id)), Err(VaultError::Moved)));
    write(None).unwrap();
}

/// #1706, #1732: a tab's write also names the revision it opened or last
/// wrote. Another handle's write since, with the document where it was,
/// refuses the stale write as `Changed`: the newer text and review stay
/// as that handle wrote them. At the newer revision it is written.
#[test]
fn a_stale_write_in_the_same_place_is_refused() {
    let folder = Folder::new();
    let (mine, theirs) = (folder.open(), folder.open());
    let lease = new_project(&mine, "Lease");
    let id = new_document(&mine, Some(&lease.id), "Letter", "PERSON_1 wrote.");
    let opened = mine.document(&id).unwrap().revision;
    let newer = theirs
        .update_document_at(&id, Some(&lease.id), opened, |d| {
            d.markdown = "PERSON_1 wrote, and signed.".into();
            d.counts = Some(mdoc_vault::ReviewCounts {
                proposed: 0,
                replaced: 1,
                kept: 0,
            });
        })
        .unwrap();
    let stale = mine.update_document_at(&id, Some(&lease.id), opened, |d| {
        d.markdown = "PERSON_1 wrote again.".into();
        d.counts = None;
    });
    assert!(matches!(stale, Err(VaultError::Changed)));
    let after = mine.document(&id).unwrap();
    assert_eq!(
        (after.revision, &after.markdown, after.counts),
        (newer.revision, &newer.markdown, newer.counts)
    );

    let written = mine
        .update_document_at(&id, Some(&lease.id), newer.revision, |d| {
            d.markdown = "PERSON_1 wrote again.".into()
        })
        .unwrap();
    assert_eq!(written.markdown, "PERSON_1 wrote again.");
    assert!(written.revision > newer.revision);
}

/// #1732: only what a save writes over conflicts. A phone's check, counts
/// or notes since the tab opened leave its save free; a newer review alone
/// refuses it, as newer text does.
#[test]
fn only_newer_text_or_review_refuses_a_stale_write() {
    let folder = Folder::new();
    let (mine, theirs) = (folder.open(), folder.open());
    let id = new_document(&mine, None, "Letter", "PERSON_1 wrote.");
    let opened = mine.document(&id).unwrap().revision;
    theirs
        .update_document(&id, |d| {
            d.names_checked_by_hand = true;
            d.counts = Some(mdoc_vault::ReviewCounts {
                proposed: 1,
                replaced: 0,
                kept: 0,
            });
        })
        .unwrap();
    theirs.set_notes(&id, "Call the landlord.".into()).unwrap();
    let written = mine
        .update_document_at(&id, None, opened, |d| {
            d.markdown = "PERSON_1 wrote again.".into()
        })
        .unwrap();
    assert_eq!(written.markdown, "PERSON_1 wrote again.");
    assert_eq!(written.notes, "Call the landlord.");

    let review = mdoc_pii::saved::SavedReview {
        awaiting_discovery: true,
        ..Default::default()
    };
    let newer = theirs
        .update_document(&id, |d| d.review = Some(review.clone()))
        .unwrap();
    let stale = mine.update_document_at(&id, None, written.revision, |d| {
        d.markdown = "PERSON_1 wrote a third time.".into();
        d.review = None;
    });
    assert!(matches!(stale, Err(VaultError::Changed)));
    let after = mine.document(&id).unwrap();
    assert_eq!(
        (after.revision, after.review),
        (newer.revision, Some(review))
    );
}

/// Reader AE on #2027, AE4: a Project's delete hands its records on to the
/// Project each letter is in now. A damaged records file, its own or the
/// receiving one's, is passed over: the delete still goes ahead, as it did
/// before records were handed on.
#[test]
fn a_damaged_records_file_does_not_stop_a_projects_delete() {
    for damaged in ["own", "receiving"] {
        let folder = Folder::new();
        let vault = folder.open();
        let lease = common::new_project(&vault, "Lease", &[]).id;
        let b = common::new_project(&vault, "B", &[]).id;
        let letter = common::handed(&vault, &lease, "PERSON_1 wrote.");
        common::handed(&vault, &b, "PERSON_2 paid.");
        let moved = vault.move_document(&letter, Some(&b), &[]).unwrap();
        assert!(moved.done().is_some());
        drop(vault);
        let id = if damaged == "own" { &lease } else { &b };
        let path = folder.root.join("records").join(format!("{id}.enc"));
        std::fs::write(&path, b"damaged").unwrap();
        let vault = folder.open();
        (vault.delete_project(&lease, ProjectDocuments::Delete)).unwrap();
        let left: Vec<String> = vault.projects().into_iter().map(|p| p.id).collect();
        assert_eq!(left, [b.as_str()], "{damaged}");
    }
}

/// Reader AE on #2027, AE3: a letter passed over at its Project's delete,
/// unreadable then, still names that Project. Deleting the Project it was
/// first copied in hands no records to the one that is gone, and leaves no
/// file of either behind.
#[test]
fn records_are_not_handed_to_a_project_that_is_gone() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = common::new_project(&vault, "Lease", &[]).id;
    let gone = common::new_project(&vault, "M", &[]).id;
    let letter = common::handed(&vault, &lease, "PERSON_1 wrote.");
    let moved = vault.move_document(&letter, Some(&gone), &[]).unwrap();
    assert!(moved.done().is_some());
    drop(vault);
    let path = (common::tree(&folder.root).into_keys())
        .find(|p| p.to_string_lossy().contains(&letter) && p.ends_with("doc.enc"))
        .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"damaged").unwrap();
    let vault = folder.open();
    (vault.delete_project(&gone, ProjectDocuments::MoveToUnfiled)).unwrap();
    drop(vault);
    std::fs::write(&path, &bytes).unwrap();
    let vault = folder.open();
    assert_eq!(vault.document(&letter).unwrap().project, Some(gone.clone()));
    (vault.delete_project(&lease, ProjectDocuments::Delete)).unwrap();
    let left: Vec<String> = (common::files(&folder.root).into_keys())
        .filter(|path| path.contains(gone.as_str()) || path.contains(lease.as_str()))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

/// #2034 (reader AF on #2027, AF2): a letter copied in Lease, where Bob is
/// `Client`, moved on to B, where Carl is. While B can't be read, Lease's
/// delete is refused, as it would hand the letter's records nowhere. Once B
/// can be read, Lease goes and B keeps the records: with the letter
/// deleted, B reads no one for `Client`.
#[cfg(unix)]
#[test]
fn a_project_unreadable_for_now_refuses_a_delete_that_hands_it_records() {
    use std::os::unix::fs::PermissionsExt;
    let client = |name| common::Person {
        custom: true,
        ..common::person("Client", &[name])
    };
    let folder = Folder::new();
    let vault = folder.open();
    let lease = common::new_project(&vault, "Lease", &[client("Bob Hart")]).id;
    let b = common::new_project(&vault, "B", &[client("Carl Dunn")]).id;
    let letter = common::handed(&vault, &lease, "Client wrote.");
    common::handed(&vault, &b, "Client paid.");
    let moved = vault.move_document(&letter, Some(&b), &[]).unwrap();
    assert!(moved.done().is_some());
    drop(vault);
    let path = folder.root.join("projects").join(format!("{b}.enc"));
    let mode = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
    mode(0o000).unwrap();
    if std::fs::read(&path).is_ok() {
        mode(0o644).unwrap();
        return; // Running as root: permissions do not apply.
    }
    let vault = folder.open();
    let deleted = vault.delete_project(&lease, ProjectDocuments::MoveToUnfiled);
    drop(vault);
    mode(0o644).unwrap();
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    let vault = folder.open();
    assert!(vault.project(&lease).is_ok());
    (vault.delete_project(&lease, ProjectDocuments::MoveToUnfiled)).unwrap();
    vault.delete_document(&letter).unwrap();
    let from = mdoc_vault::SharedFrom::Project(b);
    let (read, _) = vault.restore_text(&from, "Client wrote.").unwrap();
    assert_eq!(read.text, "Client wrote.");
}
