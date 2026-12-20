//! The table, its rules and its door.
use super::*;
use crate::{
    DocumentOrigin, NewDocument, NewProject, ProjectDocuments, SourceKind, Vault,
    manifest::names_path,
};
use mdoc_pii::{
    Category,
    names::{Decision, NameRef, NameStepKind, Named, Names},
};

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
    assert_eq!(
        door.next_alias(Category::Person).as_deref(),
        Some("PERSON_3")
    );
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
        door.add_wording(&a, "Ann", mdoc_pii::names::How::Found),
        Err(NameError::Forgotten(a.clone()))
    );
    // Its wording names a new name now.
    let again = named(&*door, Category::Person, "Ann");
    assert_ne!(again, a);
    assert_eq!(alias(&*door, &again), "PERSON_4");
    assert_eq!(door.names().len(), 4);
}

/// ADR 0130: a Forget erases the group the user saw, checked under the
/// lock; another handle's change to the group since refuses it, and
/// nothing is erased.
#[test]
fn forget_refuses_a_group_changed_since_it_was_seen() {
    let (temp, vault, project, _) = vault();
    let owner = Owner::Project(project);
    let names = vault.names(&owner).unwrap();
    let a = named(&*names, Category::Person, "Ann");
    let b = named(&*names, Category::Person, "Bo");
    let c = named(&*names, Category::Person, "Cy");
    names.merge(&b, &a).unwrap();
    let seen = [a.clone(), b.clone()];
    // Another window links Cy into the group after it showed.
    let other = Vault::open(temp.path().join("vault"), &KEY).unwrap();
    let theirs = other.names(&owner).unwrap();
    theirs.merge(&c, &a).unwrap();
    assert_eq!(names.forget_seen(&a, &seen), Err(NameError::Changed));
    for id in [&a, &b, &c] {
        assert!(!names.name(id).unwrap().forgotten, "{id}");
    }
    // An Unmerge since shrinks the group: refused too.
    let seen = [a.clone(), b.clone(), c.clone()];
    theirs.unmerge(&b).unwrap();
    assert_eq!(names.forget_seen(&a, &seen), Err(NameError::Changed));
    // Merged into another group since: the row seen is gone.
    let d = named(&*theirs, Category::Person, "Di");
    theirs.merge(&a, &d).unwrap();
    assert_eq!(
        names.forget_seen(&a, &[a.clone(), c.clone()]),
        Err(NameError::Changed)
    );
    theirs.unmerge(&a).unwrap();
    // Forgotten since: refused as well.
    theirs.forget(&b).unwrap();
    assert_eq!(
        names.forget_seen(&b, std::slice::from_ref(&b)),
        Err(NameError::Changed)
    );
    // The group as it stands, in any order, is erased.
    names.forget_seen(&a, &[c.clone(), a.clone()]).unwrap();
    for id in [&a, &c] {
        assert!(names.name(id).unwrap().forgotten, "{id}");
    }
    assert!(!names.name(&d).unwrap().forgotten);
}

/// #1717: a corrected wording stands for the one it was corrected to; its
/// Undo puts the text back under the same id, and Redo corrects it again.
#[test]
fn a_corrected_wording_comes_back_by_undo_alone() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Mr Ann Lee");
    let [was, now] = ["Mr Ann Lee", "Ann Lee"].map(|text| {
        door.add_wording(&a, text, mdoc_pii::names::How::Found)
            .unwrap()
            .0
            .wording
    });
    let mut step = door.correct_wording(&a, "Mr Ann Lee", "Ann Lee").unwrap();
    assert_eq!(wordings(&*door, &a), ["Ann Lee"]);
    let reads = || door.name(&a).unwrap().text(&was).unwrap().to_string();
    assert_eq!(reads(), "Ann Lee");
    // Both are wordings the name holds, and two of them.
    for (from, to) in [
        ("Ann Lee", "Ms Lee"),
        ("Ms Lee", "Ann Lee"),
        ("Ann Lee", "Ann Lee"),
    ] {
        assert_eq!(door.correct_wording(&a, from, to), Err(NameError::Changed));
    }
    door.undo(&mut step).unwrap();
    assert_eq!(wordings(&*door, &a), ["Mr Ann Lee", "Ann Lee"]);
    assert_eq!(
        door.add_wording(&a, "Mr Ann Lee", mdoc_pii::names::How::Found)
            .unwrap()
            .0
            .wording,
        was
    );
    door.redo(&mut step).unwrap();
    assert_eq!(wordings(&*door, &a), ["Ann Lee"]);
    // Corrected again, it stands for the last.
    door.add_wording(&a, "Ann", mdoc_pii::names::How::Found)
        .unwrap();
    let mut last = door.correct_wording(&a, "Ann Lee", "Ann").unwrap();
    assert_eq!(reads(), "Ann");
    door.undo(&mut last).unwrap();
    assert_eq!(
        door.add_wording(&a, "Ann Lee", mdoc_pii::names::How::Found)
            .unwrap()
            .0
            .wording,
        now
    );
    // Another change of the name blocks it, as any step's.
    door.rename(&a, "Ann").unwrap();
    assert_eq!(door.undo(&mut step.clone()), Err(NameError::Changed));
    door.forget(&a).unwrap();
    assert_eq!(door.undo(&mut step), Err(NameError::Forgotten(a)));
}

#[test]
fn undo_of_unmerge_and_category_puts_them_back() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    door.merge(&b, &a).unwrap();
    let mut unmerged = door.unmerge(&b).unwrap();
    assert_eq!(
        unmerged.kind,
        NameStepKind::Unmerge {
            name: b.clone(),
            from: a.clone(),
            decided: Decision {
                wordings: [&b, &a]
                    .map(|id| door.name(id).unwrap().wordings[0].0.clone())
                    .to_vec(),
                here: true,
            },
        }
    );
    door.undo(&mut unmerged).unwrap();
    assert_eq!(door.shown(&b).unwrap().id, a);
    let before: Vec<_> = door
        .names()
        .into_iter()
        .map(|view| (view.id, view.category))
        .collect();
    let mut recategorized = door.set_category(&a, Category::Organization).unwrap();
    assert_eq!(
        recategorized.kind,
        NameStepKind::Category {
            name: a.clone(),
            from: before,
            to: Category::Organization,
        }
    );
    door.undo(&mut recategorized).unwrap();
    assert_eq!(
        (alias(&*door, &a), alias(&*door, &b)),
        ("PERSON_1".into(), "PERSON_2".into())
    );
    door.redo(&mut recategorized).unwrap();
    assert_eq!(door.name(&b).unwrap().category, Category::Organization);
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
    assert_eq!(names.rename(&a, "Client").map(drop), Ok(()));
    assert_eq!(names.revision(), 4);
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

/// A delete stopped after its owner's record and before its table: the
/// table is no live owner's, and the next open removes it.
#[test]
fn a_delete_stopped_before_its_table_leaves_no_owner() {
    use crate::Fault;
    use std::sync::atomic::{AtomicBool, Ordering};
    for project_owned in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let armed = Arc::new(AtomicBool::new(false));
        let stop = armed.clone();
        let hook = Arc::new(move |step: &crate::WriteStep<'_>| {
            let names = step.kind == crate::ObjectKind::Names;
            if names && stop.load(Ordering::SeqCst) {
                Fault::Crash
            } else {
                Fault::Continue
            }
        });
        let vault = Vault::open_with_hook(&root, &KEY, hook).unwrap();
        let owner = if project_owned {
            Owner::Project((vault.create_project(NewProject::default()).unwrap()).id)
        } else {
            Owner::Document(document(&vault, None))
        };
        named(&*vault.names(&owner).unwrap(), Category::Person, "Ann");
        // A door another handle kept from before the delete.
        let kept = Vault::open_inner(root.clone(), &KEY, None, false).unwrap();
        let kept_door = kept.names(&owner).unwrap();
        armed.store(true, Ordering::SeqCst);
        let deleted = match &owner {
            Owner::Project(id) => vault.delete_project(id, ProjectDocuments::Delete).map(drop),
            Owner::Document(id) => vault.delete_document(id),
        };
        assert!(matches!(deleted, Err(VaultError::Crashed)), "{deleted:?}");
        drop(vault);
        let table = names_path(&root, owner.id());
        assert!(table.exists(), "the stop kept the table");
        // Its reload shows no orphan.
        let reloaded = kept_door.reload();
        assert!(matches!(reloaded, Err(VaultError::NotFound { .. })));
        drop((kept_door, kept));
        // Another handle on the folder reads no owner, never an empty table.
        let reader = Vault::open_inner(root.clone(), &KEY, None, false).unwrap();
        assert!(matches!(
            reader.names(&owner),
            Err(VaultError::NotFound { .. })
        ));
        drop(reader);
        let vault = Vault::open(&root, &KEY).unwrap();
        assert!(!table.exists(), "open swept the orphan");
        assert!(matches!(
            vault.names(&owner),
            Err(VaultError::NotFound { .. })
        ));
    }
}

/// Rollup #1617 review: a Project sealed under another key is `Damaged`
/// to the door, which neither opens nor writes its table, though the
/// Project's file is there.
#[test]
fn the_door_writes_nothing_for_a_project_under_another_key() {
    const OTHER_KEY: [u8; 32] = [9; 32];
    let (temp, vault, project, _) = vault();
    let other = Vault::open(temp.path().join("other"), &OTHER_KEY).unwrap();
    let foreign = (other.create_project(NewProject::default()).unwrap()).id;
    let root = temp.path().join("vault");
    let copied = Project::path(&root, &foreign);
    std::fs::copy(Project::path(&temp.path().join("other"), &foreign), &copied).unwrap();
    let owner = Owner::Project(foreign.clone());
    assert!(matches!(
        vault.names(&owner),
        Err(VaultError::Damaged { kind: ObjectKind::Project, id }) if id == foreign
    ));
    assert!(!names_path(&root, &foreign).exists());
    // The Project of this key still opens its door.
    let door = vault.names(&Owner::Project(project)).unwrap();
    named(&*door, Category::Person, "Ann");
}

fn stored(root: &std::path::Path, ids: &[&str]) -> Vec<Option<Vec<u8>>> {
    ids.iter()
        .map(|id| std::fs::read(names_path(root, id)).ok())
        .collect()
}

/// A review door whose document moved to another Project, or whose Unfiled
/// document was filed: mark, rename, Forget and Undo are `Gone`, and no
/// table changes (docs/specs/names-commit.md, The owner check).
#[test]
fn a_stale_review_door_changes_no_table() {
    let (temp, vault, project, document) = vault();
    let root = temp.path().join("vault");
    let other = (vault.create_project(NewProject::default()).unwrap()).id;
    let unfiled = self::document(&vault, None);
    vault.names(&Owner::Project(other.clone())).unwrap();
    for (doc, owner, to) in [
        (&document, Owner::Project(project.clone()), Some(&other)),
        (&unfiled, Owner::Document(unfiled.clone()), Some(&project)),
    ] {
        let review = vault.names_of(doc, &owner).unwrap();
        let ann = named(&*review, Category::Person, "Ann");
        named(
            &*vault.names(&Owner::Project(other.clone())).unwrap(),
            Category::Person,
            "Cy",
        );
        let mut step = review.rename(&ann, "Client").unwrap();
        vault
            .move_document(doc, to.map(String::as_str), &[])
            .unwrap()
            .done()
            .unwrap();
        let ids = [project.as_str(), other.as_str(), unfiled.as_str()];
        let before = stored(&root, &ids);
        assert_eq!(
            review.name_wordings(&[(Category::Person, "Bo")]),
            Err(NameError::Gone)
        );
        assert_eq!(review.rename(&ann, "Witness"), Err(NameError::Gone));
        assert_eq!(review.forget(&ann), Err(NameError::Gone));
        assert_eq!(review.undo(&mut step), Err(NameError::Gone));
        assert_eq!(stored(&root, &ids), before);
    }
}
