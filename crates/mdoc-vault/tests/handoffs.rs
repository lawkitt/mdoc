//! What a Document handed out to AI (#1776), through the Vault's public
//! interface: across a move and a restart, the name an alias meant when it
//! left stays apart from the name the destination gives that alias; Forget
//! and deletion leave nothing to restore.
mod common;

use common::{Folder, new_document, new_project, person};
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::saved::v3::{SavedApplied, SavedReview};
use mdoc_vault::{Owner, Vault, VaultError};

/// A Ready "PERSON_1 signed." in a Project where Anna Petrova is
/// `PERSON_1`; the Document's id, the Project's and Anna's.
fn letter(vault: &Vault) -> (String, String, String) {
    let project = new_project(vault, "Petrova", &[person("PERSON_1", &["Anna Petrova"])]).id;
    let anna = vault
        .names(&Owner::Project(project.clone()))
        .unwrap()
        .names()
        .remove(0);
    let new = new_document(Some(&project), "Letter", "PERSON_1 signed.");
    let letter = vault.create_document(new).unwrap().id;
    let review = SavedReview {
        applied: vec![SavedApplied {
            id: 1,
            range: 0.."PERSON_1".len(),
            name: NameRef {
                name: anna.id.clone(),
                wording: anna.wordings[0].0,
            },
        }],
        next_id: 2,
        ..Default::default()
    };
    vault
        .update_document(&letter, |d| {
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
    (letter, project, anna.id)
}

/// The id `alias` read when Document `id` handed it out, as it reads now.
fn handed(vault: &Vault, id: &str, alias: &str) -> Option<String> {
    let handoffs = vault.handoffs(id).unwrap();
    let mut read = (handoffs.iter().flat_map(|handoff| &handoff.aliases))
        .filter(|handed| handed.alias == alias)
        .map(|handed| handed.name.clone());
    let first = read.next().expect("handed out");
    assert!(read.all(|other| other == first), "one name per alias");
    first
}

/// The wording `id` restores to in `owner`'s table; `None`: nothing.
fn restores(vault: &Vault, owner: &Owner, id: &str) -> Option<String> {
    let table = vault.names(owner).unwrap().table();
    let primary = table.primary(id)?;
    let name = table.name(&primary.name)?;
    name.wordings[primary.wording as usize].clone()
}

/// #1774 Q1: after a move into a Project where Bob Hart is `PERSON_1`, and
/// a restart, the `PERSON_1` the letter handed out is still Anna, never
/// the destination's Bob.
#[test]
fn a_handed_out_alias_keeps_its_name_across_a_move_and_a_restart() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, from, _) = letter(&vault);
    let sent = vault.hand_out(&letter).unwrap();
    assert!(sent.ends_with("PERSON_1 signed."));
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault.move_document(&letter, Some(&to)).unwrap();
    drop(vault);

    let vault = folder.open();
    let there = Owner::Project(to);
    let bob = vault
        .names(&there)
        .unwrap()
        .alias_holder("PERSON_1")
        .unwrap();
    let anna = handed(&vault, &letter, "PERSON_1").expect("Anna came with the letter");
    assert_ne!(anna, bob);
    assert_eq!(
        restores(&vault, &there, &anna).as_deref(),
        Some("Anna Petrova")
    );
    assert_eq!(restores(&vault, &there, &bob).as_deref(), Some("Bob Hart"));
    let handoffs = vault.handoffs(&letter).unwrap();
    assert_eq!(handoffs[0].project.as_deref(), Some(from.as_str()));
}

/// A name only a handoff still uses (the letter no longer mentions Anna)
/// comes with the move, so a late reply to the text sent still restores.
#[test]
fn a_name_only_a_handoff_uses_comes_with_a_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    vault
        .update_document(&letter, |d| {
            d.markdown = "Signed.".into();
            d.review = None;
        })
        .unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault.move_document(&letter, Some(&to)).unwrap();

    let anna = handed(&vault, &letter, "PERSON_1").expect("Anna came with the handoff");
    assert_eq!(
        restores(&vault, &Owner::Project(to), &anna).as_deref(),
        Some("Anna Petrova")
    );
}

/// Forget where the letter is now: its handed-out alias restores nothing
/// from that moment, and it never falls to the alias's holder there.
#[test]
fn forget_stops_a_handed_out_alias_restoring_at_once() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault.move_document(&letter, Some(&to)).unwrap();
    let there = Owner::Project(to);
    let anna = handed(&vault, &letter, "PERSON_1").unwrap();

    vault.names(&there).unwrap().forget(&anna).unwrap();
    assert_eq!(handed(&vault, &letter, "PERSON_1"), Some(anna.clone()));
    assert_eq!(restores(&vault, &there, &anna), None);
}

/// Forgotten before a move, a name only a handoff uses does not come: no
/// id, no wording of it reaches the destination, and its alias names no
/// one there.
#[test]
fn a_name_forgotten_before_a_move_does_not_come_for_a_handoff() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, from, anna) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    vault
        .update_document(&letter, |d| {
            d.markdown = "Signed.".into();
            d.review = None;
        })
        .unwrap();
    let source = Owner::Project(from);
    vault.names(&source).unwrap().forget(&anna).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault.move_document(&letter, Some(&to)).unwrap();

    assert_eq!(handed(&vault, &letter, "PERSON_1"), None);
    let table = vault.names(&Owner::Project(to)).unwrap().table();
    let wordings = (table.names.iter()).flat_map(|name| name.wordings.iter().flatten());
    assert!(
        wordings
            .into_iter()
            .all(|wording| wording != "Anna Petrova")
    );
}

/// Deleting the Document deletes what it handed out: no file of it stays.
#[test]
fn deleting_a_document_deletes_its_handoffs() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    assert_eq!(vault.handoffs(&letter).unwrap().len(), 1);

    vault.delete_document(&letter).unwrap();
    assert!(matches!(
        vault.handoffs(&letter),
        Err(VaultError::NotFound { .. })
    ));
    assert!(
        folder
            .files()
            .keys()
            .all(|path| !path.starts_with(folder.root.join("docs"))
                || !path.to_string_lossy().contains(&letter))
    );
}
