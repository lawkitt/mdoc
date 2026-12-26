//! A Vault with damaged or missing files: nothing of the rest is lost, and no
//! name leaves because of them (docs/specs/names.md, Damaged files).
mod common;

use common::{Folder, add, new_project, number_of, replace, spoil};
use mdoc_pii::rules::{Document as Open, Project as Rules, Refused, Way};
use mdoc_vault::{ObjectKind, Owner, Vault, VaultError};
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
