//! The table, its rules and its door.
use super::*;
use crate::{
    DocumentOrigin, NewDocument, NewProject, ProjectDocuments, SourceKind, Vault,
    manifest::names_path,
};
use mdoc_pii::names::{NameCheck, NameStepKind};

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
    assert_eq!(
        door.next_alias(Category::Person).as_deref(),
        Some("PERSON_8")
    );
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

/// A name renamed back to a generated alias of another category keeps
/// it when its category turns to that one: no number is spent
/// (Decision 87).
#[test]
fn a_category_change_keeps_a_current_alias_of_that_category() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Boris");
    door.set_category(&a, Category::Organization).unwrap();
    assert_eq!(alias(&*door, &a), "ORG_1");
    door.rename(&a, "PERSON_1").unwrap();
    door.set_category(&a, Category::Person).unwrap();
    let view = door.name(&a).unwrap();
    assert_eq!(
        (view.category, view.alias.as_str()),
        (Category::Person, "PERSON_1")
    );
    let b = named(&*door, Category::Person, "Peter");
    assert_eq!(alias(&*door, &b), "PERSON_2");
}

/// A member forgotten before a category change keeps its category and
/// alias, and is no part of the step: Undo and Redo both act
/// (Decision 83).
#[test]
fn a_forgotten_member_stays_out_of_a_category_change() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    door.merge(&b, &a).unwrap();
    door.forget(&b).unwrap();
    let b_was = |door: &MemoryNames| {
        let view = door.name(&b).unwrap();
        assert_eq!(
            (view.category, view.alias.as_str()),
            (Category::Person, "PERSON_2")
        );
    };
    let mut step = door.set_category(&a, Category::Organization).unwrap();
    assert_eq!(
        step.kind,
        NameStepKind::Category {
            name: a.clone(),
            from: vec![(a.clone(), Category::Person)],
            to: Category::Organization
        }
    );
    assert_eq!(door.name(&a).unwrap().category, Category::Organization);
    b_was(&door);
    door.undo(&mut step).unwrap();
    assert_eq!(alias(&*door, &a), "PERSON_1");
    b_was(&door);
    door.redo(&mut step).unwrap();
    assert_eq!(alias(&*door, &a), "ORG_1");
    b_was(&door);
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

/// docs/specs/names-actions.md, Undo: A→B→C, two Undos give A, two Redos
/// give C, when the history has each other step follow an undo or redo of
/// the name (Decisions 52, 84).
#[test]
fn undo_and_redo_walk_a_chain_of_renames() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let made = door.revision();
    let mut first = door.rename(&a, "B").unwrap();
    let mut second = door.rename(&a, "C").unwrap();
    assert_eq!(
        (first.kind.clone(), first.checks.clone()),
        (
            NameStepKind::Rename {
                name: a.clone(),
                from: "PERSON_1".into(),
                to: "B".into(),
                from_custom: false,
                to_custom: true,
            },
            vec![NameCheck {
                name: a.clone(),
                before: made,
                at: made + 1,
            }]
        )
    );
    assert_eq!(second.at(&a), Some(door.revision()));
    // The earlier step is older than the name's last change.
    assert_eq!(door.undo(&mut first.clone()), Err(NameError::Changed));
    let crossed = second.checks.clone();
    door.undo(&mut second).unwrap();
    first.follow(&crossed, &second);
    door.undo(&mut first).unwrap();
    assert_eq!(alias(&*door, &a), "PERSON_1");
    let crossed = first.checks.clone();
    door.redo(&mut first).unwrap();
    second.follow(&crossed, &first);
    door.redo(&mut second).unwrap();
    assert_eq!(alias(&*door, &a), "C");
}

/// Decision 84: a step follows an undo only where the undone write moved
/// past what the step had seen. Here another document renamed the name
/// between, and back: the earlier step keeps its `at` and stays blocked
/// (Decision 52).
#[test]
fn an_undo_moves_no_step_past_another_documents_change() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let mut first = door.rename(&a, "B").unwrap();
    // Another document: B to C, and back.
    door.rename(&a, "C").unwrap();
    door.rename(&a, "B").unwrap();
    let mut second = door.rename(&a, "D").unwrap();
    let crossed = second.checks.clone();
    door.undo(&mut second).unwrap();
    let kept = first.clone();
    first.follow(&crossed, &second);
    assert_eq!(first, kept);
    assert_eq!(alias(&*door, &a), "B");
    assert_eq!(door.undo(&mut first), Err(NameError::Changed));
    assert_eq!(alias(&*door, &a), "B");
}

/// Decision 86: Undo and Redo give a rename's `custom` back from the
/// step, not from the alias's shape: a custom `PERSON_7` stays custom, and
/// a category change keeps it.
#[test]
fn undo_and_redo_of_a_rename_give_back_its_custom() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let mut step = door.rename(&a, "PERSON_7").unwrap();
    assert!(door.name(&a).unwrap().custom);
    let crossed = step.checks.clone();
    door.undo(&mut step).unwrap();
    assert!(!door.name(&a).unwrap().custom);
    assert_eq!(step.checks[0].before, crossed[0].at);
    door.redo(&mut step).unwrap();
    assert_eq!(
        (alias(&*door, &a), door.name(&a).unwrap().custom),
        ("PERSON_7".into(), true)
    );
    door.set_category(&a, Category::Organization).unwrap();
    assert_eq!(alias(&*door, &a), "PERSON_7");
}

/// Decision 86 through the Vault's door, the survey's seed 2121: a custom
/// `ORG_8` renamed away and undone is custom again, so a category change
/// keeps it rather than giving a generated alias.
#[test]
fn an_undone_rename_to_a_custom_alias_keeps_it_through_a_category_change() {
    let (_temp, vault, project, _) = vault();
    let door = vault.names(&Owner::Project(project)).unwrap();
    let a = named(&*door, Category::Address, "Main Street");
    door.rename(&a, "ORG_8").unwrap();
    assert!(door.name(&a).unwrap().custom);
    let mut step = door.rename(&a, "WITNESS").unwrap();
    door.undo(&mut step).unwrap();
    assert_eq!(
        (alias(&*door, &a), door.name(&a).unwrap().custom),
        ("ORG_8".into(), true)
    );
    door.set_category(&a, Category::Person).unwrap();
    assert_eq!(alias(&*door, &a), "ORG_8");
}

/// Decision 85: a category's Undo that needs a new alias where the
/// category has none left is refused, and nothing is written.
#[test]
fn a_category_undo_with_no_alias_left_is_refused() {
    let door = MemoryNames::new();
    // Bo is a person who never held a person's generated alias.
    let bo = door
        .new_name(Category::Person, &["Bo"], Some("ORG_3"))
        .unwrap()[0]
        .name
        .clone();
    door.rename(&bo, "Y").unwrap();
    door.rename(&bo, "ORG_3").unwrap();
    assert!(!door.name(&bo).unwrap().custom);
    let mut step = door.set_category(&bo, Category::Organization).unwrap();
    assert_eq!(alias(&*door, &bo), "ORG_3");
    let ann = named(&*door, Category::Person, "Ann");
    let last = format!("PERSON_{}", mdoc_pii::restore::MAX_ALIAS_NUMBER);
    door.rename(&ann, &last).unwrap();
    let revision = door.revision();
    assert_eq!(
        door.undo(&mut step),
        Err(NameError::NoAlias(Category::Person))
    );
    assert_eq!(door.revision(), revision);
    let view = door.name(&bo).unwrap();
    assert_eq!(
        (view.alias, view.category),
        ("ORG_3".into(), Category::Organization)
    );
}

#[test]
fn undo_refuses_after_another_change_and_after_forget() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let b = named(&*door, Category::Person, "Bo");
    let mut merged = door.merge(&b, &a).unwrap();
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

/// #1717: Adjust Words' narrowing erases the old wording; its Undo puts
/// the text back in the same slot, and Redo erases it again.
#[test]
fn an_erased_wording_comes_back_by_undo_alone() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Mr Ann Lee");
    door.add_wording(&a, "Ann Lee").unwrap();
    let mut erased = door.erase_wording(&a, "Mr Ann Lee").unwrap();
    let text = "Mr Ann Lee".to_string();
    assert_eq!(
        erased.kind,
        NameStepKind::Erase {
            name: a.clone(),
            wording: 0,
            text: text.clone()
        }
    );
    assert_eq!(wordings(&*door, &a), ["Ann Lee"]);
    // A name keeps one wording; one it does not hold is no erasure.
    assert_eq!(door.erase_wording(&a, "Ann Lee"), Err(NameError::NoWording));
    assert_eq!(door.erase_wording(&a, "Ms Lee"), Err(NameError::Changed));
    door.undo(&mut erased).unwrap();
    assert_eq!(wordings(&*door, &a), ["Mr Ann Lee", "Ann Lee"]);
    assert_eq!(door.add_wording(&a, "Mr Ann Lee").unwrap().wording, 0);
    door.redo(&mut erased).unwrap();
    assert_eq!(wordings(&*door, &a), ["Ann Lee"]);
    // Another change of the name blocks it, as any step's.
    door.rename(&a, "Ann").unwrap();
    assert_eq!(door.undo(&mut erased.clone()), Err(NameError::Changed));
    door.forget(&a).unwrap();
    assert_eq!(door.undo(&mut erased), Err(NameError::Forgotten(a)));
}

/// #1717: a name that holds the erased text again since keeps one slot of
/// it through the Undo.
#[test]
fn an_undone_erasure_numbers_its_text_once() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Mr Ann Lee");
    door.add_wording(&a, "Ann Lee").unwrap();
    let mut erased = door.erase_wording(&a, "Mr Ann Lee").unwrap();
    assert_eq!(door.add_wording(&a, "Mr Ann Lee").unwrap().wording, 2);
    door.undo(&mut erased).unwrap();
    let view = door.name(&a).unwrap();
    let numbers: Vec<_> = view.wordings.iter().map(|(no, w)| (*no, &**w)).collect();
    assert_eq!(numbers, [(1, "Ann Lee"), (2, "Mr Ann Lee")]);
    // Redo erases only the slot the step erased, never the copy re-added.
    assert_eq!(door.redo(&mut erased), Err(NameError::Changed));
    assert_eq!(door.name(&a).unwrap().wordings.len(), 2);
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
            from: a.clone()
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
    assert_eq!(names.rename(&a, "Client").map(drop), Ok(()));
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

/// The names in use are the union of the owner's documents' names, each
/// once, and no other owner's.
#[test]
fn names_in_use_is_the_union_of_the_owners_documents() {
    let (_temp, vault, project, first) = vault();
    let second = document(&vault, Some(&project));
    let other = (vault.create_project(NewProject::default()).unwrap()).id;
    let elsewhere = document(&vault, Some(&other));
    let unfiled = document(&vault, None);
    vault.set_names_in_use(&first, &["n1", "n2"]);
    vault.set_names_in_use(&second, &["n2", "n3"]);
    vault.set_names_in_use(&elsewhere, &["n4"]);
    vault.set_names_in_use(&unfiled, &["n5"]);
    let set = |names: &[&str]| -> std::collections::HashSet<NameId> {
        names.iter().map(|name| name.to_string()).collect()
    };
    let used = |owner: Owner| vault.names_in_use(&owner).unwrap();
    assert_eq!(used(Owner::Project(project)), set(&["n1", "n2", "n3"]));
    assert_eq!(used(Owner::Project(other)), set(&["n4"]));
    assert_eq!(used(Owner::Document(unfiled)), set(&["n5"]));
    // A Project's document is no Unfiled owner.
    assert!(used(Owner::Document(first)).is_empty());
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

/// Rollup #1617 review: a Project delete whose table could not be removed
/// has still deleted the Project, in memory too; deleting again, once the
/// folder is writable, removes the table without reopening the Vault.
#[cfg(unix)]
#[test]
fn a_project_delete_whose_table_failed_is_finished_by_deleting_again() {
    use std::os::unix::fs::PermissionsExt;
    let (temp, vault, project, _) = vault();
    let owner = Owner::Project(project.clone());
    named(&*vault.names(&owner).unwrap(), Category::Person, "Ann");
    let root = temp.path().join("vault");
    let table = names_path(&root, &project);
    let names = table.parent().unwrap().to_path_buf();
    let mode = |mode| std::fs::set_permissions(&names, std::fs::Permissions::from_mode(mode));
    mode(0o555).unwrap();
    let deleted = vault.delete_project(&project, ProjectDocuments::Delete);
    mode(0o755).unwrap();
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    assert!(table.exists(), "the failure kept the table");
    assert!(vault.projects().iter().all(|summary| summary.id != project));
    assert!(matches!(
        vault.names(&owner),
        Err(VaultError::NotFound { .. })
    ));
    let again = vault.delete_project(&project, ProjectDocuments::Delete);
    assert!(
        matches!(again, Err(VaultError::NotFound { .. })),
        "{again:?}"
    );
    assert!(!table.exists(), "deleting again removed the table");
}

/// #1625 review: a Project delete whose record's removal failed after the
/// record was renamed away has gone in memory too once deleting again
/// finds no record, its door and its table with it.
#[cfg(unix)]
#[test]
fn a_project_delete_whose_record_removal_failed_is_finished_by_deleting_again() {
    use std::os::unix::fs::PermissionsExt;
    let (temp, vault, project, _) = vault();
    let owner = Owner::Project(project.clone());
    named(&*vault.names(&owner).unwrap(), Category::Person, "Ann");
    let root = temp.path().join("vault");
    let record = crate::manifest::project_path(&root, &project);
    let table = names_path(&root, &project);
    // Renamed away, the record cannot be opened to be zeroed.
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o444)).unwrap();
    let deleted = vault.delete_project(&project, ProjectDocuments::Delete);
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    assert!(!record.exists(), "the record went");
    assert!(table.exists(), "the failure kept the table");
    let again = vault.delete_project(&project, ProjectDocuments::Delete);
    assert!(
        matches!(again, Err(VaultError::NotFound { .. })),
        "{again:?}"
    );
    assert!(vault.projects().iter().all(|summary| summary.id != project));
    assert!(matches!(
        vault.names(&owner),
        Err(VaultError::NotFound { .. })
    ));
    assert!(!table.exists(), "deleting again removed the table");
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

/// Two tabs on one Project: A read PERSON_1, B renamed it Client, A
/// renamed it Witness. A's step holds what A's write replaced, so its Undo
/// puts back Client.
#[test]
fn a_step_holds_the_alias_its_write_replaced() {
    let (temp, a_vault, project, _) = vault();
    let owner = Owner::Project(project);
    let tab_a = a_vault.names(&owner).unwrap();
    let ann = named(&*tab_a, Category::Person, "Ann");
    assert_eq!(alias(&*tab_a, &ann), "PERSON_1");
    let b_vault = Vault::open(temp.path().join("vault"), &KEY).unwrap();
    let tab_b = b_vault.names(&owner).unwrap();
    tab_b.rename(&ann, "Client").unwrap();
    let mut step = tab_a.rename(&ann, "Witness").unwrap();
    assert_eq!(
        step.kind,
        NameStepKind::Rename {
            name: ann.clone(),
            from: "Client".into(),
            to: "Witness".into(),
            from_custom: true,
            to_custom: true,
        }
    );
    tab_a.undo(&mut step).unwrap();
    assert_eq!(alias(&*tab_a, &ann), "Client");
    tab_b.reload().unwrap();
    assert_eq!(alias(&*tab_b, &ann), "Client");
}

/// A write that fails leaves the door showing the table as stored: another
/// handle's rename since, not the table the door last read.
#[test]
fn a_failed_write_shows_the_table_as_stored() {
    use crate::Fault;
    use std::sync::atomic::{AtomicBool, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let armed = Arc::new(AtomicBool::new(false));
    let stop = armed.clone();
    let hook = Arc::new(move |step: &crate::WriteStep<'_>| {
        if step.kind == crate::ObjectKind::Names && stop.load(Ordering::SeqCst) {
            Fault::Crash
        } else {
            Fault::Continue
        }
    });
    let a_vault = Vault::open_with_hook(&root, &KEY, hook).unwrap();
    let owner = Owner::Project((a_vault.create_project(NewProject::default()).unwrap()).id);
    let tab_a = a_vault.names(&owner).unwrap();
    let ann = named(&*tab_a, Category::Person, "Ann");
    let b_vault = Vault::open(&root, &KEY).unwrap();
    (b_vault.names(&owner).unwrap())
        .rename(&ann, "Client")
        .unwrap();
    armed.store(true, Ordering::SeqCst);
    let failed = tab_a.rename(&ann, "Witness");
    assert!(matches!(failed, Err(NameError::Store(_))), "{failed:?}");
    assert_eq!(alias(&*tab_a, &ann), "Client");
}

/// A door kept across its owner's delete reloads to `NotFound`, never to an
/// empty table.
#[test]
fn a_kept_door_reloads_no_deleted_owner() {
    let (_temp, vault, project, _) = vault();
    let unfiled = document(&vault, None);
    for owner in [
        Owner::Project(project.clone()),
        Owner::Document(unfiled.clone()),
    ] {
        let door = vault.names(&owner).unwrap();
        named(&*door, Category::Person, "Ann");
        match &owner {
            Owner::Project(id) => vault.delete_project(id, ProjectDocuments::Delete).unwrap(),
            Owner::Document(id) => vault.delete_document(id).unwrap(),
        }
        assert!(matches!(door.reload(), Err(VaultError::NotFound { .. })));
        assert_eq!(door.rename("nobody", "Client"), Err(NameError::Gone));
    }
}

/// An Unfiled document filed and unfiled again finds the door it had: one
/// table in memory per owner, never two.
#[test]
fn an_owner_keeps_one_door_while_it_cannot_act() {
    let (_temp, vault, project, _) = vault();
    let unfiled = document(&vault, None);
    let owner = Owner::Document(unfiled.clone());
    let first = vault.names(&owner).unwrap();
    let ann = named(&*first, Category::Person, "Ann");
    vault.move_document(&unfiled, Some(&project)).unwrap();
    assert!(matches!(
        vault.names(&owner),
        Err(VaultError::NotFound { .. })
    ));
    assert_eq!(first.rename(&ann, "Client"), Err(NameError::Gone));
    vault.move_document(&unfiled, None).unwrap();
    let again = vault.names(&owner).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    first.rename(&ann, "Client").unwrap();
    assert_eq!(alias(&*again, &ann), "Client");
    let review = vault.names_of(&unfiled, &owner).unwrap();
    assert_eq!(alias(&*review, &ann), "Client");
}

/// Allocation stops where parsing does: past the last number a category
/// has no generated alias left, and a new name needs one of its own.
#[test]
fn the_last_alias_number_is_the_last_given() {
    let door = MemoryNames::new();
    let a = named(&*door, Category::Person, "Ann");
    let last = format!("PERSON_{}", mdoc_pii::restore::MAX_ALIAS_NUMBER);
    door.rename(&a, &last).unwrap();
    assert_eq!(door.next_alias(Category::Person), None);
    assert_eq!(
        door.new_name(Category::Person, &["Bo"], None),
        Err(NameError::NoAlias(Category::Person))
    );
    assert_eq!(
        door.name_wordings(&[(Category::Person, "Bo")]),
        Err(NameError::NoAlias(Category::Person))
    );
    door.new_name(Category::Person, &["Bo"], Some("Client"))
        .unwrap();
    assert_eq!(
        door.next_alias(Category::Organization).as_deref(),
        Some("ORG_1")
    );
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
        vault.move_document(doc, to.map(String::as_str)).unwrap();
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
