//! Projects in the Vault through its public interface (#1091, Testing
//! Decisions, seam 1): their lists, moves between them and Unfiled, and
//! Project deletion, with Document ids in place of paths.
mod common;

use common::{Folder, add, copied, handed, new_project};
use mdoc_pii::Category;
use mdoc_vault::{
    ObjectKind, ProjectDocuments, ReviewCounts, SharedFrom, Unsaved, UserLists, Vault, VaultError,
};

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
    assert_eq!(vault.update_user_lists(|_| {}).unwrap().revision, 2);
}

// Deleting a Project.

/// Review of #1145 (P1-2): a delete confirmed for some Documents deletes
/// nothing once another is filed in, and goes ahead with the ones asked
/// about. The Project's own AI replies are held to the same (review of
/// #1927).
#[test]
fn a_project_delete_goes_only_with_what_it_asked_about() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Lease");
    let first = add(&vault, Some(&project), "Lease", "Ann wrote.");
    let discard = |documents, asked: &[String], replies: &[String]| {
        let asked = Some((asked, replies));
        vault.discard_project(&project, documents, asked).unwrap()
    };
    // Filed in while the question was up, as an import finishing would.
    let late = add(&vault, Some(&project), "Late", "Ann called.");
    assert!(!discard(
        ProjectDocuments::Delete,
        std::slice::from_ref(&first),
        &[]
    ));
    let mut both = vec![first, late];
    both.sort();
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked again about both, while an AI's answer is saved.
    let from = SharedFrom::Project(project.clone());
    let reply = vault.receive_reply(&from, "Answer".into(), None, "Agreed.");
    let reply = reply.unwrap().0.id;
    assert!(!discard(ProjectDocuments::MoveToUnfiled, &both, &[]));
    assert!(vault.reply(&reply).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked about all of it: it goes.
    assert!(discard(ProjectDocuments::Delete, &both, &[reply]));
    assert!(vault.projects().is_empty());
    assert!(ids_in(&vault, None).is_empty());
}

/// Review of #1145, round 2 (P1): an Unfiled delete goes only while every
/// Document it asked about is still Unfiled.
#[test]
fn an_unfiled_delete_stops_when_a_document_moved_into_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = add(&vault, None, "First", "Ann wrote.");
    let second = add(&vault, None, "Second", "Ben wrote.");
    let project = new_project(&vault, "Lease");
    // Moved in while the question was up, as a folder sheet finishing would.
    vault.file_document(&second, None, Some(&project)).unwrap();
    let discard = |ids: &[&str]| {
        let unfiled = |d: &mdoc_vault::Document| d.project.is_none();
        vault.discard_documents(ids, unfiled).unwrap()
    };
    assert!(!discard(&[&first, &second]));
    assert_eq!(ids_in(&vault, None), std::slice::from_ref(&first));
    assert_eq!(
        ids_in(&vault, Some(&project)),
        std::slice::from_ref(&second)
    );
    assert!(discard(&[&first]));
    assert!(vault.document(&first).is_err());
    assert_eq!(text(&vault, &second), "Ben wrote.");
}

#[test]
fn deleting_a_project_moves_its_documents_to_unfiled_or_deletes_them() {
    let folder = Folder::new();
    let vault = folder.open();
    let kept = new_project(&vault, "Kept");
    let brief = handed(&vault, Some(&kept), "Ann Lee wrote.", &["Ann Lee"]);
    let mut both = vec![brief.clone(), add(&vault, Some(&kept), "Notes", "Text.")];
    both.sort();
    let discard = |id: &str, documents| vault.discard_project(id, documents, None);
    discard(&kept, ProjectDocuments::MoveToUnfiled).unwrap();
    assert!(vault.projects().is_empty());
    let gone = |result| matches!(result, Err(VaultError::NotFound { .. }));
    assert!(gone(vault.project(&kept).map(drop)));
    assert!(gone(vault.update_project(&kept, |_| {}).map(drop)));
    assert_eq!(ids_in(&vault, None), both);
    // With its names.
    assert_eq!(copied(&vault, &brief), "PERSON_1 wrote.");

    let project = new_project(&vault, "Gone");
    let lost = add(&vault, Some(&project), "Lost", "Text.");
    discard(&project, ProjectDocuments::Delete).unwrap();
    assert!(gone(vault.document(&lost).map(drop)));
    assert!(gone(discard(&project, ProjectDocuments::Delete).map(drop)));
    drop(vault);
    let vault = folder.open();
    assert!(vault.projects().is_empty());
    assert_eq!(ids_in(&vault, None), both);
}

/// #1706, #1732: a window saves its text only over the one it read, in the
/// place it read it. A phone's notes or counts since don't stop it.
#[test]
fn only_a_newer_text_or_a_move_refuses_a_stale_save() {
    let folder = Folder::new();
    let (mine, theirs) = (folder.open(), folder.open());
    let lease = new_project(&mine, "Lease");
    let id = add(&mine, None, "Letter", "One.");
    let save = |vault: &Vault, place: Option<&str>, revision, text: &str| {
        let mut document = vault.document(&id).unwrap().open();
        document.state.text = text.into();
        let unsaved = Unsaved {
            project: place,
            revision,
            document: &document,
            known: None,
        };
        let saved = vault.act(&id, Some(unsaved), |_, _| Ok(()))?;
        Ok::<_, VaultError>(saved.record.content_revision)
    };
    let opened = mine.document(&id).unwrap().content_revision;
    let counts = ReviewCounts {
        proposed: 1,
        replaced: 0,
        kept: 0,
    };
    theirs
        .update_document(&id, |d| d.counts = Some(counts))
        .unwrap();
    theirs.set_notes(&id, "Call the landlord.".into()).unwrap();
    let mine_now = save(&mine, None, opened, "Two.").unwrap();
    assert_eq!(mine.document(&id).unwrap().notes, "Call the landlord.");

    let newer = save(&theirs, None, mine_now, "Three.").unwrap();
    let stale = save(&mine, None, mine_now, "Four.");
    assert!(matches!(stale, Err(VaultError::Changed)), "{stale:?}");
    assert_eq!(text(&mine, &id), "Three.");

    theirs.file_document(&id, None, Some(&lease)).unwrap();
    let stale = save(&mine, None, newer, "Four.");
    assert!(matches!(stale, Err(VaultError::Moved)), "{stale:?}");
    assert_eq!(text(&mine, &id), "Three.");
    let now = mine.document(&id).unwrap().content_revision;
    save(&mine, Some(&lease), now, "Four.").unwrap();
    assert_eq!(text(&theirs, &id), "Four.");
}

/// Reader AE on #2027, AE4: damaged copies, of the Project that goes or of
/// one that a letter of it is in now, don't stop its delete.
#[test]
fn a_damaged_records_file_does_not_stop_a_projects_delete() {
    for damaged in ["own", "receiving"] {
        let folder = Folder::new();
        let vault = folder.open();
        let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
        let letter = handed(&vault, Some(&lease), "Ann Lee wrote.", &["Ann Lee"]);
        handed(&vault, Some(&sale), "Bob Hart paid.", &["Bob Hart"]);
        vault.file_document(&letter, None, Some(&sale)).unwrap();
        drop(vault);
        let id = if damaged == "own" { &lease } else { &sale };
        let path = folder.root.join("records").join(format!("{id}.enc"));
        assert!(path.is_file());
        std::fs::write(&path, b"damaged").unwrap();
        let vault = folder.open();
        vault
            .discard_project(&lease, ProjectDocuments::Delete, None)
            .unwrap();
        let left: Vec<String> = vault.projects().into_iter().map(|p| p.id).collect();
        assert_eq!(left, [sale.as_str()], "{damaged}");
    }
}

/// A new Project writes its names, so one without them is damaged: it lets
/// nothing out and says so, rather than give a name another alias.
#[test]
fn a_project_whose_names_are_gone_is_damaged_from_its_start() {
    let folder = Folder::new();
    let vault = folder.open();
    let made = new_project(&vault, "Lease");
    let letter = add(&vault, None, "Letter", "Text.");
    let new = mdoc_vault::NewProject::default();
    let filed = vault.file_in_new_project(&letter, None, new, |_| {});
    let filed = filed.unwrap().project.unwrap().id;
    for project in [made, filed] {
        let owner = mdoc_vault::Owner::Project(project.clone());
        vault.known(&owner).unwrap();
        let names = folder.root.join("names").join(format!("{project}.enc"));
        std::fs::remove_file(names).unwrap();
        for vault in [&vault, &folder.open()] {
            assert!(matches!(
                vault.known(&owner),
                Err(VaultError::Damaged {
                    kind: ObjectKind::Names,
                    ..
                })
            ));
        }
    }
}
