//! Assigning an alias that restores no one to a name, in one reply alone
//! (#1785, #1774 Q7), through the Vault's public interface: the choice
//! stands across an edit, a move and a restart, leaves every other reply
//! as it was, never offers or takes a name the reply's table does not show
//! live, and Forget undoes it at once.
mod common;

use common::{Folder, new_document, new_project, person, seed};
use mdoc_pii::names::Names;
use mdoc_vault::{Owner, SharedFrom, Vault};

/// A Project where Anna Petrova is `PERSON_1` and Bob Hart `PERSON_2`;
/// its id and the two names' ids.
fn petrova(vault: &Vault) -> (String, String, String) {
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Bob Hart"]),
    ];
    let project = new_project(vault, "Petrova", &people).id;
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    let anna = door.alias_holder("PERSON_1").unwrap();
    let bob = door.alias_holder("PERSON_2").unwrap();
    (project, anna, bob)
}

/// A reply saved to Project `project`'s text.
fn reply(vault: &Vault, project: &str, markdown: &str) -> String {
    let from = SharedFrom::Project(project.into());
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, markdown.into());
    saved.unwrap().id
}

fn restored(vault: &Vault, reply: &str) -> String {
    vault.restore_reply(reply).unwrap().text
}

fn offered(vault: &Vault, reply: &str, alias: &str) -> Vec<String> {
    let choices = vault.reply_choices(reply, alias).unwrap();
    choices.into_iter().map(|choice| choice.wording).collect()
}

#[test]
fn an_assigned_alias_restores_in_its_reply_across_a_restart() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let id = reply(&vault, &project, "PERSON_9 agreed, as PERSON_9 said.");
    assert_eq!(
        offered(&vault, &id, "PERSON_9"),
        ["Anna Petrova", "Bob Hart"]
    );

    vault.assign_reply_alias(&id, "PERSON_9", &anna).unwrap();

    let both = "Anna Petrova agreed, as Anna Petrova said.";
    assert_eq!(restored(&vault, &id), both);
    drop(vault);
    assert_eq!(restored(&folder.open(), &id), both);
}

#[test]
fn an_assignment_leaves_another_reply_unresolved() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let first = reply(&vault, &project, "PERSON_9 agreed.");
    let second = reply(&vault, &project, "PERSON_9 agreed.");

    vault.assign_reply_alias(&first, "PERSON_9", &anna).unwrap();

    assert_eq!(restored(&vault, &second), "PERSON_9 agreed.");
}

#[test]
fn forget_undoes_an_assignment_and_the_name_is_never_offered_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let id = reply(&vault, &project, "PERSON_9 agreed.");
    vault.assign_reply_alias(&id, "PERSON_9", &anna).unwrap();

    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.forget(&anna).unwrap();

    assert_eq!(restored(&vault, &id), "PERSON_9 agreed.");
    assert_eq!(offered(&vault, &id, "PERSON_9"), ["Bob Hart"]);
    assert!(vault.assign_reply_alias(&id, "PERSON_9", &anna).is_err());
    assert_eq!(restored(&vault, &id), "PERSON_9 agreed.");
}

#[test]
fn a_name_the_reply_is_not_offered_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, bob) = petrova(&vault);
    let other = new_project(&vault, "Hart", &[person("PERSON_1", &["Carl Moss"])]).id;
    let carl = (vault.names(&Owner::Project(other)).unwrap())
        .alias_holder("PERSON_1")
        .unwrap();
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.merge(&bob, &anna).unwrap();
    let id = reply(&vault, &project, "PERSON_9 agreed.");

    // Another Project's name, and a name merged into another.
    assert!(vault.assign_reply_alias(&id, "PERSON_9", &carl).is_err());
    assert!(vault.assign_reply_alias(&id, "PERSON_9", &bob).is_err());
    assert_eq!(offered(&vault, &id, "PERSON_9"), ["Anna Petrova"]);
    assert_eq!(restored(&vault, &id), "PERSON_9 agreed.");
}

#[test]
fn an_alias_that_already_restores_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _, bob) = petrova(&vault);
    let id = reply(&vault, &project, "PERSON_1 agreed.");

    assert!(vault.assign_reply_alias(&id, "PERSON_1", &bob).is_err());
    assert_eq!(restored(&vault, &id), "Anna Petrova agreed.");
}

#[test]
fn an_assignment_stands_across_an_edit_and_a_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let document = (vault.create_document(new_document(None, "Note", "Text.")))
        .unwrap()
        .id;
    seed(
        &vault,
        &Owner::Document(document.clone()),
        &[person("PERSON_1", &["Anna Petrova"])],
    );
    let anna = (vault.names(&Owner::Document(document.clone())).unwrap())
        .alias_holder("PERSON_1")
        .unwrap();
    let from = SharedFrom::Document(document.clone());
    let id = (vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_9 agreed.".into()))
        .unwrap()
        .id;
    vault.assign_reply_alias(&id, "PERSON_9", &anna).unwrap();

    let edited = "PERSON_9 agreed. Ask PERSON_9.".to_string();
    (vault.update_shared_reply(&id, &from, "Reply".into(), edited)).unwrap();
    assert_eq!(
        restored(&vault, &id),
        "Anna Petrova agreed. Ask Anna Petrova."
    );

    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&document, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(
        restored(&vault, &id),
        "Anna Petrova agreed. Ask Anna Petrova."
    );
}

/// Review of #1804, P1 1: a forgotten name's custom alias `PERSON-9`
/// and an invented `PERSON_9` both restore no one, but they are not one
/// alias: naming `PERSON_9` leaves `PERSON-9` as written.
#[test]
fn naming_a_generated_alias_leaves_a_custom_alias_like_it_alone() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let owner = Owner::Project(project.clone());
    let mut carl = person("PERSON-9", &["Carl Moss"]);
    carl.custom = true;
    seed(&vault, &owner, &[carl]);
    let door = vault.names(&owner).unwrap();
    door.forget(&door.alias_holder("PERSON-9").unwrap())
        .unwrap();
    let id = reply(&vault, &project, "PERSON-9 and PERSON_9 agreed.");

    vault.assign_reply_alias(&id, "PERSON_9", &anna).unwrap();

    assert_eq!(restored(&vault, &id), "PERSON-9 and Anna Petrova agreed.");
}

/// Review of #1804, P1 2: once `PERSON_9` is Anna in a reply, another
/// spelling of it added by an edit is Anna too, never the name the
/// Project gives `PERSON_9` since: one alias names one name in a reply.
#[test]
fn an_edit_spelling_a_named_alias_otherwise_names_the_same_person() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let id = reply(&vault, &project, "PERSON_9 agreed.");
    vault.assign_reply_alias(&id, "PERSON_9", &anna).unwrap();
    seed(
        &vault,
        &Owner::Project(project.clone()),
        &[person("PERSON_9", &["Carl Moss"])],
    );

    let from = SharedFrom::Project(project.clone());
    let edited = "PERSON_9 agreed. Ask PERSON-9.".to_string();
    (vault.update_shared_reply(&id, &from, "Reply".into(), edited)).unwrap();

    assert_eq!(
        restored(&vault, &id),
        "Anna Petrova agreed. Ask Anna Petrova."
    );
}

/// Independent read of d30e87e4, P1: a stored `PERSON-1` that names Carl
/// through his custom alias is not a spelling of `PERSON_1`, Anna's
/// generated alias: an edit's `PERSON_1` is Anna.
#[test]
fn a_kept_custom_alias_does_not_bind_a_generated_alias_like_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _, _) = petrova(&vault);
    let mut carl = person("PERSON-1", &["Carl Moss"]);
    carl.custom = true;
    seed(&vault, &Owner::Project(project.clone()), &[carl]);
    let id = reply(&vault, &project, "PERSON-1 agreed.");

    let from = SharedFrom::Project(project.clone());
    let edited = "PERSON-1 agreed. Ask PERSON_1.".to_string();
    (vault.update_shared_reply(&id, &from, "Reply".into(), edited)).unwrap();

    assert_eq!(restored(&vault, &id), "Carl Moss agreed. Ask Anna Petrova.");
}

/// Independent read of d30e87e4, P2: once Carl, whose custom alias the
/// reply keeps as `PERSON-1`, is forgotten, an edit's `PERSON_1` is still
/// Anna's.
#[test]
fn a_forgotten_kept_custom_alias_leaves_a_generated_alias_like_it_its_holders() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _, _) = petrova(&vault);
    let owner = Owner::Project(project.clone());
    let mut carl = person("PERSON-1", &["Carl Moss"]);
    carl.custom = true;
    seed(&vault, &owner, &[carl]);
    let id = reply(&vault, &project, "PERSON-1 agreed.");
    let door = vault.names(&owner).unwrap();
    door.forget(&door.alias_holder("PERSON-1").unwrap())
        .unwrap();

    let from = SharedFrom::Project(project.clone());
    let edited = "PERSON-1 agreed. Ask PERSON_1.".to_string();
    (vault.update_shared_reply(&id, &from, "Reply".into(), edited)).unwrap();

    assert_eq!(restored(&vault, &id), "PERSON-1 agreed. Ask Anna Petrova.");
}
