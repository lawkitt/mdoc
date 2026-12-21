//! Assigning an alias that restores no one to a name, in one reply alone
//! (#1785, #1774 Q7), through the Vault's public interface: the choice
//! stands across an edit, a move and a restart, leaves every other reply
//! as it was, never offers or takes a name the reply's table does not show
//! live, and Forget undoes it at once.
mod common;

use common::{Folder, handed, new_document, new_project, person, seed};
use mdoc_pii::names::Names;
use mdoc_vault::{Owner, SharedFrom, Vault};

/// A Project where Anna Petrova is `PERSON_1` and Bob Hart `PERSON_2`,
/// copied by hand once; its id and the two names' ids.
fn petrova(vault: &Vault) -> (String, String, String) {
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Bob Hart"]),
    ];
    let project = new_project(vault, "Petrova", &people).id;
    handed(vault, &project, "PERSON_1 met PERSON_2.");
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
    (vault.update_shared_reply(
        &id,
        &from,
        "Reply".into(),
        edited,
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();
    // The new token votes afresh, and no exit carried it (#1955
    // correction 3): only the assigned one stands.
    let assigned = "Anna Petrova agreed. Ask PERSON_9.";
    assert_eq!(restored(&vault, &id), assigned);

    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&document, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    assert_eq!(restored(&vault, &id), assigned);
}

/// Review of #1804, P1 2: once `PERSON_9` is Anna in a reply, another
/// spelling of it added by an edit is never the name the Project gives
/// `PERSON_9` since: a new token votes afresh, and no exit carried it
/// (#1955 correction 3).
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
    (vault.update_shared_reply(
        &id,
        &from,
        "Reply".into(),
        edited,
        mdoc_vault::ReplyChange::Edit,
    ))
    .unwrap();

    assert_eq!(restored(&vault, &id), "Anna Petrova agreed. Ask PERSON-9.");
}

/// Correction 8 of #1955: no custom alias reads as another generated one,
/// so a reply's `PERSON-2` is Bob's `PERSON_2`, never a custom alias of
/// Anna's: the rename and a new name under that alias are refused.
#[test]
fn no_custom_alias_reads_as_a_generated_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = petrova(&vault);
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    for alias in ["PERSON-2", "person_2", "PERSON_2-staff", "PERSON-9"] {
        assert_eq!(
            door.rename(&anna, alias).err(),
            Some(mdoc_pii::names::NameError::GeneratedAlias),
            "{alias}"
        );
    }
    let made = door.new_name(mdoc_pii::Category::Person, &["Carl Berg"], Some("PERSON-3"));
    assert_eq!(made.err(), Some(mdoc_pii::names::NameError::GeneratedAlias));
    // Decision 6: a generated shape is refused but for an alias the name
    // held.
    assert_eq!(
        door.rename(&anna, "PERSON_7").err(),
        Some(mdoc_pii::names::NameError::GeneratedAlias)
    );
    door.rename(&anna, "WITNESS").unwrap();
    door.rename(&anna, "PERSON_1").unwrap();

    let reply = reply(&vault, &project, "PERSON-2 wrote.");
    assert_eq!(restored(&vault, &reply), "Bob Hart wrote.");
}
