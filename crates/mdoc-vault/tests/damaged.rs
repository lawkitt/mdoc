//! A Vault with damaged or missing files: nothing of the rest is lost, and no
//! name leaves because of them (docs/specs/names.md, Damaged files).
mod common;

use common::{Folder, add, new_project, number_of, replace, spoil};
use mdoc_pii::rules::{Document as Open, Grant, Project as Rules, Refused, Way};
use mdoc_vault::{NewDelivery, ObjectKind, Owner, SharedFrom, Vault, VaultError};
use std::fs;

const SPOILED: Option<&[u8]> = Some(b"spoiled");

fn doc_file(id: &str) -> String {
    format!("docs/{id}/doc.enc")
}

/// A Document of `project` whose text was looked through, nothing decided.
fn scanned(vault: &Vault, project: &str, text: &str) -> String {
    let id = add(vault, Some(project), "New", text);
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(())
    };
    vault.act(&id, None, scan).unwrap();
    id
}

fn is_undecided(vault: &Vault, id: &str) -> bool {
    let out = vault.let_out(id, Way::CopyForAi, |_| None);
    matches!(out, Err(VaultError::Refused(Refused::Undecided)))
}

#[test]
fn numbers_that_only_damaged_files_hold_are_not_given_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let dora = number_of(&vault, &Owner::Project(lease.clone()), "Dora Hill");
    for file in [
        "device.enc".to_owned(),
        format!("names/{lease}.enc"),
        doc_file(&letter),
    ] {
        spoil(&folder.root, &file, SPOILED);
    }
    let vault = folder.open();
    let other = add(&vault, Some(&sale), "Other", "Carl Reed called.");
    replace(&vault, &other, &["Carl Reed"]);
    assert_ne!(number_of(&vault, &Owner::Project(sale), "Carl Reed"), dora);
}

#[test]
fn a_damaged_activity_file_stops_no_connected_app() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let clerk = Grant::new("1", "Clerk");
    let read = |vault: &Vault| {
        let whole = |text: &str| {
            let all = 0..text.len();
            Ok::<_, VaultError>(vec![all])
        };
        vault.hand_to_app(&lease, &clerk, &letter, None, whole)
    };
    read(&vault).unwrap();
    let file = format!("activity/{lease}.enc");
    spoil(&folder.root, &file, SPOILED);
    read(&vault).unwrap();
    let delivery = NewDelivery {
        grant: clerk.clone(),
        title: None,
        markdown: "PERSON_1 paid.".into(),
        read: vec![letter.clone()],
        as_document: false,
    };
    vault.deliver(&lease, delivery).unwrap();
    assert_eq!(vault.ai_activity(&lease).unwrap().len(), 2);
    // Kept, and gone with its Project.
    let aside = folder.root.join(file).with_extension("damaged");
    assert_eq!(fs::read(&aside).ok().as_deref(), SPOILED);
    let all = mdoc_vault::ProjectDocuments::Delete;
    vault.discard_project(&lease, all, None).unwrap();
    assert!(!aside.exists());
}

/// A delete takes the whole folder, so a folder that is still there is no
/// deleted Document's.
#[test]
fn a_document_whose_file_is_gone_is_damaged_and_keeps_its_names_known() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let new = scanned(&vault, &lease, "Dora Hill left.");
    vault.flush().unwrap();
    spoil(&folder.root, &doc_file(&letter), None);
    for vault in [&vault, &folder.open()] {
        assert!(is_undecided(vault, &new));
        assert_eq!(vault.damaged(), [(ObjectKind::Document, letter.clone())]);
    }
    assert!(vault.discard_documents(&[&letter], |_| true).unwrap());
    assert!(vault.damaged().is_empty() && folder.open().damaged().is_empty());
}

#[test]
fn a_document_whose_file_is_gone_with_the_manifest_is_damaged() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    vault.let_out(&letter, Way::ByHand, |_| None).unwrap();
    drop(vault);
    spoil(&folder.root, &doc_file(&letter), None);
    spoil(&folder.root, "manifest.enc", None);
    for _ in 0..2 {
        assert_eq!(
            folder.open().damaged(),
            [(ObjectKind::Document, letter.clone())]
        );
    }
}

#[test]
fn forget_reaches_the_replies_of_a_document_that_does_not_open() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    // Saved while it was Unfiled, the reply is the Document's own.
    let letter = add(&vault, None, "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let sent = vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
    let from = SharedFrom::Document(letter.clone());
    let (reply, _) = vault.receive_reply(&from, "A".into(), None, &sent).unwrap();
    vault.file_document(&letter, None, Some(&lease)).unwrap();
    let owner = Owner::Project(lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    assert_eq!(vault.reply(&reply.id).unwrap().names.len(), 1);
    spoil(&folder.root, &doc_file(&letter), SPOILED);
    vault.forget(&owner, dora, None).unwrap();
    assert!(vault.reply(&reply.id).unwrap().names.is_empty());
}
