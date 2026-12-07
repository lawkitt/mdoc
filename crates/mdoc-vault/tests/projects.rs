//! Projects in the Vault through its public interface (#1091, Testing
//! Decisions, seam 1): their lists, moves between them and Unfiled, and
//! Project deletion, with Document ids in place of paths.
mod common;

use common::{Folder, KEY};
use mdoc_pii::{
    Category,
    names::{NameRef, Names},
    saved::v3::{SavedApplied, SavedReview},
};
use mdoc_vault::{
    Fault, FaultHook, NewProject, ObjectKind, Owner, Project, ProjectDocuments, Saved, Stage,
    UserLists, Vault, VaultError,
};
use std::sync::{Arc, atomic::Ordering};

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

#[test]
fn a_project_keeps_its_own_lists() {
    let folder = Folder::new();
    let vault = folder.open();
    let a = new_project(&vault, "A");
    let b = new_project(&vault, "B");
    vault
        .update_project(&a.id, |p| {
            p.lists.add_never("Maya Bennett");
        })
        .unwrap();
    drop(vault);
    let vault = folder.open();
    assert!(
        vault
            .project(&a.id)
            .unwrap()
            .lists
            .never_has("maya bennett")
    );
    assert!(vault.project(&b.id).unwrap().lists.is_empty());
}

// The mobile core's move.

#[test]
fn a_move_into_where_it_is_or_a_missing_project_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, letter) = saved(&vault, "PERSON_1 wrote.", "Letter");
    assert!(matches!(
        vault.move_document(&letter, Some(&project)),
        Err(VaultError::AlreadyThere)
    ));
    assert!(matches!(
        vault.move_document(&letter, Some(&"0".repeat(32))),
        Err(VaultError::NotFound {
            kind: ObjectKind::Project,
            ..
        })
    ));
    assert!(matches!(
        vault.move_document(&letter, Some("not an id")),
        Err(VaultError::InvalidId)
    ));
    assert!(matches!(
        vault.move_document("not an id", None),
        Err(VaultError::InvalidId)
    ));
    let unfiled = new_document(&vault, None, "Note", "Ann Lee");
    assert!(matches!(
        vault.move_document(&unfiled, None),
        Err(VaultError::AlreadyThere)
    ));
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(ids_in(&vault, Some(&project)), [letter]);
    assert_eq!(vault.projects().len(), 1);
}

/// Review of #1145, round 2 (P2): a new Project's settings are written
/// with the move that makes it, and kept by the move's own write of it.
#[test]
fn a_new_projects_settings_come_with_the_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = new_document(&vault, None, "Letter", "Ann wrote.");
    let moved = vault
        .move_document_to_new_project_with(
            &letter,
            NewProject {
                name: "Lee".into(),
                ..NewProject::default()
            },
            |project| project.skip = vec!["money".into()],
        )
        .unwrap();
    let joined = moved.project.unwrap();
    drop(vault);
    let stored = folder.open().project(&joined.id).unwrap();
    assert_eq!(stored.skip, ["money"]);
    assert_eq!(stored, joined);
}

/// A new Project keeps the dismissed hints between the names the move
/// brings it, one merged away where it was among them, and no others: its
/// Project's other names stay behind (names-move-undo.md, The move). Maya
/// is merged into Alex; Bob is only in the Project, and the document never
/// names him.
#[test]
fn a_new_project_keeps_only_the_dismissals_of_the_names_it_brings() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Bennett");
    let owner = Owner::Project(project.id.clone());
    let door = vault.names(&owner).unwrap();
    let mut ids = Vec::new();
    for (wording, alias) in [
        ("Maya Bennett", "PERSON_1"),
        ("Ms Bennett", "PERSON_2"),
        ("Alex Fox", "PERSON_3"),
        ("Bob Hart", "PERSON_4"),
    ] {
        door.new_name(Category::Person, &[wording], None).unwrap();
        ids.push(door.alias_holder(alias).unwrap().to_owned());
    }
    let [maya, ms, alex, bob] = <[String; 4]>::try_from(ids).unwrap();
    let letter = new_document(
        &vault,
        Some(&project.id),
        "Letter",
        "PERSON_1 met PERSON_2 and PERSON_3.",
    );
    // Its review marks the three in its text; Maya is merged into Alex.
    let applied = |id: u64, at: usize, name: &str| SavedApplied {
        id,
        range: at..at + "PERSON_1".len(),
        name: NameRef {
            name: name.to_owned(),
            wording: 0,
        },
    };
    let review = SavedReview {
        applied: vec![
            applied(1, 0, &maya),
            applied(2, 13, &ms),
            applied(3, 26, &alex),
        ],
        next_id: 4,
        ..SavedReview::default()
    };
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    door.merge(&maya, &alex).unwrap();
    let kept = (maya.clone(), ms.clone());
    let moved = vault
        .move_document_to_new_project_with(
            &letter,
            NewProject {
                name: "Fresh".into(),
                ..NewProject::default()
            },
            |project| project.dismissed_hint_ids = vec![kept.clone(), (alex, bob)],
        )
        .unwrap();
    let joined = moved.project.unwrap();
    assert_eq!(joined.dismissed_hint_ids, std::slice::from_ref(&kept));
    drop((door, vault));
    let stored = folder.open().project(&joined.id).unwrap();
    assert_eq!(stored.dismissed_hint_ids, [kept]);
}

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
/// about.
#[test]
fn a_project_delete_goes_only_with_the_documents_it_asked_about() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, first) = saved(&vault, "PERSON_1 wrote.", "Lease");
    let asked = vec![first.clone()];
    // Filed in while the question was up, as an import finishing would.
    let late = new_document(&vault, Some(&project), "Late", "PERSON_1 called.");
    let deleted = vault
        .delete_project_with(&project, ProjectDocuments::Delete, &asked)
        .unwrap();
    assert!(!deleted);
    assert!(vault.project(&project).is_ok());
    let mut both = vec![first.clone(), late.clone()];
    both.sort();
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked again about both: they go with it.
    assert!(
        vault
            .delete_project_with(&project, ProjectDocuments::Delete, &[late, first])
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
    vault.move_document(&second, Some(&project.id)).unwrap();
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

#[test]
fn a_crash_deleting_a_project_is_finished_by_deleting_again() {
    let folder = Folder::new();
    let (project, documents) = {
        let vault = folder.open();
        let (project, first) = saved(&vault, "PERSON_1 wrote.", "Lease");
        let second = new_document(&vault, Some(&project), "Second", "PERSON_1 called.");
        let mut documents = vec![first, second];
        documents.sort();
        (project, documents)
    };
    let writes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook: FaultHook = {
        let writes = writes.clone();
        Arc::new(move |step| {
            // Before the second move's commit lands.
            let commit = step.kind == ObjectKind::Commit && step.stage == Stage::BeforeRename;
            if commit && writes.fetch_add(1, Ordering::SeqCst) == 1 {
                return Fault::Crash;
            }
            Fault::Continue
        })
    };
    let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
    assert!(matches!(
        vault.delete_project(&project, ProjectDocuments::MoveToUnfiled),
        Err(VaultError::Crashed)
    ));
    drop(vault);
    let vault = folder.open();
    assert!(vault.project(&project).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)).len(), 1);
    assert_eq!(ids_in(&vault, None).len(), 1);
    vault
        .delete_project(&project, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(vault.projects().is_empty());
    assert_eq!(ids_in(&vault, None), documents);
}

/// A Document that cannot be read for now may be in the Project: the
/// delete is refused and nothing goes.
#[test]
#[cfg(unix)]
fn a_document_unreadable_for_now_refuses_a_project_delete() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let (project, document) = saved(&vault, "PERSON_1 wrote.", "Lease");
    let file = folder.root.join("docs").join(&document).join("doc.enc");
    let mode =
        |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        mode(0o644);
        return; // Running as root: permissions do not apply.
    }
    let deleted = vault.delete_project(&project, ProjectDocuments::Delete);
    mode(0o644);
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    drop(vault);
    let vault = folder.open();
    assert!(vault.project(&project).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)), [document]);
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
/// (docs/specs/names-move-undo.md, Undo): moved on since, it moves back
/// as an ordinary move; moved back by hand since, it finds it home.
#[test]
fn undoing_a_move_is_never_refused_for_a_move_since() {
    let folder = Folder::new();
    let vault = folder.open();
    let (a, document) = saved(&vault, "Nothing.", "A");
    let (b, _) = saved(&vault, "Nothing.", "B");
    let (c, _) = saved(&vault, "Nothing.", "C");
    let first = vault.move_document(&document, Some(&b)).unwrap();
    vault.move_document(&document, Some(&c)).unwrap();
    let back = vault.undo_move(&first.undo).unwrap();
    assert_eq!(back.document.project.as_deref(), Some(a.as_str()));
    let second = vault.move_document(&document, Some(&b)).unwrap();
    vault.move_document(&document, Some(&a)).unwrap();
    let home = vault.undo_move(&second.undo).unwrap();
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
    theirs.move_document(&id, Some(&brief.id)).unwrap();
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
    theirs.move_document(&id, None).unwrap();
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

    let review = mdoc_pii::saved::v3::SavedReview {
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
