//! The table, its rules and its door.
use super::*;
use crate::{
    DocumentOrigin, NewDocument, NewProject, ProjectDocuments, SourceKind, Vault,
    manifest::names_path,
};
use mdoc_pii::names::NameStepKind;

const KEY: [u8; 32] = [7; 32];

fn one(named: Named) -> NameRef {
    match named {
        Named::One(reference) => reference,
        Named::Several(ids) => panic!("several: {ids:?}"),
    }
}

/// A new name holding `wording`, through `name_wordings`.
fn named(door: &dyn Names, category: Category, wording: &str) -> NameId {
    let mut answers = door.name_wordings(&[(category, wording)]).unwrap();
    one(answers.remove(0)).name
}

fn alias(door: &dyn Names, id: &str) -> String {
    door.name(id).unwrap().alias
}

fn wordings(door: &dyn Names, id: &str) -> Vec<String> {
    let view = door.name(id).unwrap();
    view.wordings.iter().map(|(_, w)| w.to_string()).collect()
}

/// A Vault with a Project and one of its documents.
fn vault() -> (tempfile::TempDir, Vault, String, String) {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault::open(temp.path().join("vault"), &KEY).unwrap();
    let project = (vault.create_project(NewProject::default()).unwrap()).id;
    let document = document(&vault, Some(&project));
    (temp, vault, project, document)
}

fn document(vault: &Vault, project: Option<&str>) -> String {
    let document = vault.create_document(NewDocument {
        project: project.map(str::to_string),
        title: "Letter".into(),
        source_kind: SourceKind::Pdf,
        origin: DocumentOrigin::Ordinary,
        markdown: "Ann Lee wrote.".into(),
    });
    document.unwrap().id
}

#[test]
fn a_wording_is_named_once_and_found_again() {
    let door = MemoryNames::new();
    let first = one(door
        .name_wordings(&[(Category::Person, "Ann Lee")])
        .unwrap()
        .remove(0));
    assert_eq!(first.wording, 0);
    assert_eq!(alias(&*door, &first.name), "PERSON_1");
    let answers = (door.name_wordings(&[
        (Category::Person, "Ann Lee"),
        (Category::Organization, "Ann Lee"),
        (Category::Organization, "Ann Lee"),
    ]))
    .unwrap();
    assert_eq!(answers[0], Named::One(first.clone()));
    // A category of its own: a name of its own, found by the next ask.
    let org = one(answers[1].clone());
    assert_ne!(org.name, first.name);
    assert_eq!(alias(&*door, &org.name), "ORG_1");
    assert_eq!(answers[2], Named::One(org));
}

#[test]
fn a_wording_held_by_two_groups_is_several_and_by_one_its_root() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = door.new_name(Category::Person, &["Ann"], None).unwrap()[0]
        .name
        .clone();
    let asked = door.name_wordings(&[(Category::Person, "Ann")]).unwrap();
    assert_eq!(asked, vec![Named::Several(vec![a.clone(), b.clone()])]);
    // One group: its root holds the wording.
    door.merge(&a, &b).unwrap();
    let asked = one(door
        .name_wordings(&[(Category::Person, "Ann")])
        .unwrap()
        .remove(0));
    assert_eq!(asked.name, b);
    // A forgotten holder is no holder.
    door.unmerge(&a).unwrap();
    door.forget(&b).unwrap();
    let asked = one(door
        .name_wordings(&[(Category::Person, "Ann")])
        .unwrap()
        .remove(0));
    assert_eq!(asked.name, a);
}

#[test]
fn a_group_whose_root_lacks_the_wording_answers_its_earliest_holder() {
    let door = MemoryNames::new();
    let root = named(&*door, Category::Person, "Ann Lee");
    let first = door.new_name(Category::Person, &["Ann"], None).unwrap()[0]
        .name
        .clone();
    let second = door.new_name(Category::Person, &["Ann"], None).unwrap()[0]
        .name
        .clone();
    door.merge(&second, &root).unwrap();
    door.merge(&first, &root).unwrap();
    let asked = one(door
        .name_wordings(&[(Category::Person, "Ann")])
        .unwrap()
        .remove(0));
    assert_eq!(asked.name, first);
}

#[test]
fn add_wording_numbers_each_wording_once() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann Lee");
    let added = door.add_wording(&a, "Ms Lee").unwrap();
    assert_eq!(added.wording, 1);
    assert_eq!(door.add_wording(&a, "Ann Lee").unwrap().wording, 0);
    assert_eq!(wordings(&*door, &a), ["Ann Lee", "Ms Lee"]);
    let unknown = door.add_wording("nobody", "Ann");
    assert_eq!(unknown, Err(NameError::Unknown("nobody".into())));
}

#[test]
fn new_name_numbers_repeated_wordings_once_and_takes_a_given_alias() {
    let door = MemoryNames::new();
    let refs = door
        .new_name(Category::Person, &["Ann", "Lee", "Ann"], Some("PERSON_7"))
        .unwrap();
    let numbers: Vec<_> = refs.iter().map(|reference| reference.wording).collect();
    assert_eq!(numbers, [0, 1, 0]);
    let view = door.name(&refs[0].name).unwrap();
    assert!(view.custom);
    assert_eq!(view.alias, "PERSON_7");
    // `given` rises past an alias of the generated shape.
    assert_eq!(door.next_alias(Category::Person), "PERSON_8");
    assert_eq!(
        door.new_name(Category::Person, &[], None),
        Err(NameError::NoWording)
    );
    let held = door.new_name(Category::Person, &["Bo"], Some("PERSON_7"));
    assert!(matches!(held, Err(NameError::AliasHeld { .. })));
}

#[test]
fn rename_keeps_earlier_aliases_and_takes_one_back() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    door.rename(&a, "Client").unwrap();
    let view = door.name(&a).unwrap();
    assert_eq!((view.alias.as_str(), view.custom), ("Client", true));
    assert_eq!(view.earlier, ["PERSON_1"]);
    // An alias held, now or before, is the holder's.
    let held = |alias: &str| NameError::AliasHeld {
        alias: alias.into(),
        by: a.clone(),
    };
    assert_eq!(door.rename(&b, "Client"), Err(held("Client")));
    assert_eq!(door.rename(&b, "PERSON_1"), Err(held("PERSON_1")));
    assert_eq!(door.rename(&b, ""), Err(NameError::InvalidAlias));
    // Taken back: generated again.
    door.rename(&a, "PERSON_1").unwrap();
    let view = door.name(&a).unwrap();
    assert_eq!((view.alias.as_str(), view.custom), ("PERSON_1", false));
    assert_eq!(view.earlier, ["Client"]);
    // To the alias it has: done, and nothing written.
    let revision = door.revision();
    door.rename(&a, "PERSON_1").unwrap();
    assert_eq!(door.revision(), revision);
    assert_eq!(door.next_alias(Category::Person), "PERSON_3");
}

#[test]
fn set_category_moves_the_whole_group_and_back() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    let c = named(&*door, Category::Person, "Cy");
    door.merge(&b, &a).unwrap();
    door.rename(&c, "Carrier").unwrap();
    door.merge(&c, &a).unwrap();
    // Asked of a member: the group it shows as.
    door.set_category(&b, Category::Organization).unwrap();
    for (id, expected) in [(&a, "ORG_1"), (&b, "ORG_2"), (&c, "Carrier")] {
        let view = door.name(id).unwrap();
        assert_eq!(
            (view.category, view.alias.as_str()),
            (Category::Organization, expected)
        );
    }
    // Back: each generated alias takes its earlier one back.
    door.set_category(&a, Category::Person).unwrap();
    assert_eq!(alias(&*door, &a), "PERSON_1");
    assert_eq!(alias(&*door, &b), "PERSON_2");
    assert_eq!(alias(&*door, &c), "Carrier");
}

#[test]
fn merge_refuses_what_would_break_a_group() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    let c = named(&*door, Category::Person, "Cy");
    let org = named(&*door, Category::Organization, "Acme");
    door.merge(&b, &a).unwrap();
    assert_eq!(door.merge(&b, &c), Err(NameError::Merged(b.clone())));
    assert_eq!(door.merge(&a, &b), Err(NameError::SameGroup));
    assert_eq!(door.merge(&c, &org), Err(NameError::OtherCategory));
    assert_eq!(
        door.merge(&c, "nobody"),
        Err(NameError::Unknown("nobody".into()))
    );
    door.forget(&c).unwrap();
    assert_eq!(door.merge(&c, &a), Err(NameError::Forgotten(c.clone())));
    // A link to a member, not its root: kept as asked.
    let d = named(&*door, Category::Person, "Di");
    door.merge(&d, &b).unwrap();
    assert_eq!(door.name(&d).unwrap().merged_into.as_ref(), Some(&b));
    assert_eq!(door.shown(&d).unwrap().id, a);
}

#[test]
fn unmerge_clears_one_link_and_keeps_those_into_it() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    let c = named(&*door, Category::Person, "Cy");
    door.merge(&b, &a).unwrap();
    door.merge(&c, &b).unwrap();
    assert_eq!(door.shown(&c).unwrap().id, a);
    door.unmerge(&b).unwrap();
    assert_eq!(door.shown(&c).unwrap().id, b);
    assert_eq!(door.shown(&b).unwrap().id, b);
    assert_eq!(door.unmerge(&b), Err(NameError::NotMerged));
}

#[test]
fn forget_erases_the_group_and_keeps_its_aliases() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    let other = named(&*door, Category::Person, "Cy");
    door.merge(&b, &a).unwrap();
    door.forget(&a).unwrap();
    for id in [&a, &b] {
        let view = door.name(id).unwrap();
        assert!(view.forgotten && view.wordings.is_empty(), "{id}");
    }
    assert!(!door.name(&other).unwrap().forgotten);
    // A forgotten name shows as itself, link or not.
    assert_eq!(door.shown(&b).unwrap().id, b);
    assert_eq!(door.alias_holder("PERSON_2").as_ref(), Some(&b));
    assert_eq!(
        door.add_wording(&a, "Ann"),
        Err(NameError::Forgotten(a.clone()))
    );
    // Its wording names a new name now.
    let again = named(&*door, Category::Person, "Ann");
    assert_ne!(again, a);
    assert_eq!(alias(&*door, &again), "PERSON_4");
    assert_eq!(door.names().len(), 4);
}

/// docs/specs/names-actions.md, Undo: A→B→C, two Undos give A, two Redos
/// give C, when each undo or redo sets its `at` on the document's other
/// steps that check the name (Decision 52).
#[test]
fn undo_and_redo_walk_a_chain_of_renames() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let rename = |from: &str, to: &str| {
        door.rename(&a, to).unwrap();
        NameStep {
            at: door.revision(),
            kind: NameStepKind::Rename {
                name: a.clone(),
                from: from.into(),
                to: to.into(),
            },
        }
    };
    let mut first = rename("PERSON_1", "B");
    let mut second = rename("B", "C");
    // The earlier step is older than the name's last change.
    assert_eq!(door.undo(&mut first.clone()), Err(NameError::Changed));
    door.undo(&mut second).unwrap();
    first.at = second.at;
    door.undo(&mut first).unwrap();
    assert_eq!(alias(&*door, &a), "PERSON_1");
    door.redo(&mut first).unwrap();
    second.at = first.at;
    door.redo(&mut second).unwrap();
    assert_eq!(alias(&*door, &a), "C");
}

#[test]
fn undo_refuses_after_another_change_and_after_forget() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    door.merge(&b, &a).unwrap();
    let mut merged = NameStep {
        at: door.revision(),
        kind: NameStepKind::Merge {
            name: b.clone(),
            into: a.clone(),
        },
    };
    // A wording added changes no alias, category or link.
    door.add_wording(&b, "Bob").unwrap();
    door.undo(&mut merged).unwrap();
    assert_eq!(door.name(&b).unwrap().merged_into, None);
    door.redo(&mut merged).unwrap();
    assert_eq!(door.name(&b).unwrap().merged_into.as_ref(), Some(&a));
    door.rename(&b, "Bob").unwrap();
    assert_eq!(door.undo(&mut merged.clone()), Err(NameError::Changed));
    door.forget(&a).unwrap();
    assert_eq!(door.undo(&mut merged), Err(NameError::Forgotten(b.clone())));
}

#[test]
fn undo_of_unmerge_and_category_puts_them_back() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    door.merge(&b, &a).unwrap();
    let from = door.unmerge(&b).map(|()| a.clone()).unwrap();
    let mut unmerged = NameStep {
        at: door.revision(),
        kind: NameStepKind::Unmerge {
            name: b.clone(),
            from,
        },
    };
    door.undo(&mut unmerged).unwrap();
    assert_eq!(door.shown(&b).unwrap().id, a);
    let before = door
        .names()
        .into_iter()
        .map(|view| (view.id, view.category))
        .collect();
    door.set_category(&a, Category::Organization).unwrap();
    let mut recategorized = NameStep {
        at: door.revision(),
        kind: NameStepKind::Category {
            name: a.clone(),
            from: before,
            to: Category::Organization,
        },
    };
    door.undo(&mut recategorized).unwrap();
    assert_eq!(
        (alias(&*door, &a), alias(&*door, &b)),
        ("PERSON_1".into(), "PERSON_2".into())
    );
    door.redo(&mut recategorized).unwrap();
    assert_eq!(door.name(&b).unwrap().category, Category::Organization);
}

#[test]
fn memory_names_counts_only_changes() {
    let door = MemoryNames::new();
    assert_eq!((door.revision(), door.table()), (0, NamesTable::default()));
    let a = named(&*door, Category::Person, "Ann");
    assert_eq!(door.revision(), 1);
    named(&*door, Category::Person, "Ann");
    door.add_wording(&a, "Ann").unwrap();
    assert!(door.merge(&a, &a).is_err());
    assert_eq!(door.revision(), 1);
    assert_eq!(door.table().names.len(), 1);
}

#[test]
fn a_projects_table_is_empty_until_written_and_reads_again() {
    let (temp, vault, project, document) = vault();
    let owner = Owner::Project(project.clone());
    let names = vault.names(&owner).unwrap();
    assert_eq!((names.revision(), names.names().len()), (0, 0));
    let path = names_path(&temp.path().join("vault"), &project);
    assert!(!path.exists());
    // One door per owner, which a review's door shares.
    assert!(Arc::ptr_eq(&names, &vault.names(&owner).unwrap()));
    let review = vault.names_of(&document, &owner).unwrap();
    let a = named(&*review, Category::Person, "Ann Lee");
    assert!(path.exists());
    assert_eq!(names.revision(), 1);
    assert_eq!(alias(&*names, &a), "PERSON_1");
    // Another handle reads it from the file.
    let other = Vault::open(temp.path().join("vault"), &KEY).unwrap();
    let theirs = other.names(&owner).unwrap();
    assert_eq!(theirs.table(), names.table());
    names.rename(&a, "Client").unwrap();
    assert!(theirs.reload().unwrap());
    assert_eq!(alias(&*theirs, &a), "Client");
    assert!(!theirs.reload().unwrap());
    // An action through a stale handle reads the stored table first.
    theirs.rename(&a, "Claimant").unwrap();
    assert_eq!(names.rename(&a, "Client"), Ok(()));
    assert_eq!(names.revision(), 4);
}

#[test]
fn a_refused_action_writes_nothing() {
    let (temp, vault, project, _) = vault();
    let names = vault.names(&Owner::Project(project.clone())).unwrap();
    let a = named(&*names, Category::Person, "Ann");
    let b = named(&*names, Category::Person, "Bo");
    let path = names_path(&temp.path().join("vault"), &project);
    let stored = std::fs::read(&path).unwrap();
    assert!(names.rename(&b, "PERSON_1").is_err());
    assert!(names.merge(&a, &a).is_err());
    names.rename(&a, "PERSON_1").unwrap();
    names.add_wording(&a, "Ann").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), stored);
    assert_eq!(names.revision(), 2);
}

#[test]
fn a_table_that_does_not_open_is_damaged() {
    let (temp, vault, project, _) = vault();
    let path = names_path(&temp.path().join("vault"), &project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"not sealed").unwrap();
    let damaged = vault.names(&Owner::Project(project.clone())).err();
    assert!(
        matches!(damaged, Some(VaultError::Damaged { kind: ObjectKind::Names, ref id }) if *id == project),
        "{damaged:?}"
    );
}

#[test]
fn a_door_whose_owner_or_document_went_is_gone() {
    let (_temp, vault, project, document) = vault();
    let owner = Owner::Project(project.clone());
    let review = vault.names_of(&document, &owner).unwrap();
    let a = named(&*review, Category::Person, "Ann");
    // Its document left: the review's door is gone, the list's is not.
    vault.move_document(&document, None).unwrap();
    assert_eq!(review.rename(&a, "Client"), Err(NameError::Gone));
    assert!(vault.names_of(&document, &owner).is_err());
    let names = vault.names(&owner).unwrap();
    names.rename(&a, "Client").unwrap();
    // An Unfiled owner filed since is gone.
    let unfiled = Owner::Document(document.clone());
    let own = vault.names_of(&document, &unfiled).unwrap();
    named(&*own, Category::Person, "Bo");
    vault.move_document(&document, Some(&project)).unwrap();
    assert_eq!(own.rename(&a, "Bo"), Err(NameError::Gone));
    assert!(matches!(
        vault.names(&unfiled),
        Err(VaultError::NotFound { .. })
    ));
    // A document of another Project is not this owner's.
    let elsewhere = (vault.create_project(NewProject::default()).unwrap()).id;
    let stranger = self::document(&vault, Some(&elsewhere));
    assert!(matches!(
        vault.names_of(&stranger, &owner),
        Err(VaultError::NotFound { .. })
    ));
    assert!(matches!(
        vault.names_of("../x", &owner),
        Err(VaultError::InvalidId)
    ));
}

#[test]
fn a_table_goes_with_its_owner() {
    let (temp, vault, project, _) = vault();
    let root = temp.path().join("vault");
    let unfiled = document(&vault, None);
    let own = Owner::Document(unfiled.clone());
    named(
        &*vault.names_of(&unfiled, &own).unwrap(),
        Category::Person,
        "Ann",
    );
    named(
        &*vault.names(&Owner::Project(project.clone())).unwrap(),
        Category::Person,
        "Bo",
    );
    assert!(names_path(&root, &unfiled).exists() && names_path(&root, &project).exists());
    vault.delete_document(&unfiled).unwrap();
    assert!(!names_path(&root, &unfiled).exists());
    assert!(matches!(
        vault.names(&own),
        Err(VaultError::NotFound { .. })
    ));
    vault
        .delete_project(&project, ProjectDocuments::Delete)
        .unwrap();
    assert!(!names_path(&root, &project).exists());
    let gone = vault.names(&Owner::Project(project));
    assert!(matches!(gone, Err(VaultError::NotFound { .. })));
}

#[test]
fn names_in_use_reads_the_owners_summaries() {
    let (_temp, vault, project, document) = vault();
    // No saved review refers to names by id yet (#1596).
    assert!(
        vault
            .names_in_use(&Owner::Project(project))
            .unwrap()
            .is_empty()
    );
    assert!(
        vault
            .names_in_use(&Owner::Document(document))
            .unwrap()
            .is_empty()
    );
    let invalid = vault.names_in_use(&Owner::Project("../x".into()));
    assert!(matches!(invalid, Err(VaultError::InvalidId)));
}

#[test]
fn a_dismissed_hint_is_a_pair_of_ids_either_way_round() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault::open(temp.path().join("vault"), &KEY).unwrap();
    let mut project = vault.create_project(NewProject::default()).unwrap();
    assert!(project.dismiss_hint("a", "b"));
    assert!(project.hint_dismissed("b", "a"));
    assert!(!project.dismiss_hint("b", "a"));
    assert!(!project.hint_dismissed("a", "c"));
    // A record from before the field reads with none.
    let mut json = serde_json::to_value(&project).unwrap();
    json.as_object_mut().unwrap().remove("dismissed_hint_ids");
    let read: Project = serde_json::from_value(json).unwrap();
    assert!(read.dismissed_hint_ids.is_empty());
}
