use super::{NameError, Names, StandInNames, list};
use mdoc_pii::Category;
use mdoc_pii::names::{NameRef, Named};
use mdoc_vault::{Identity, Mapping};
use std::collections::HashSet;

fn identity(id: &str, alias: &str, category: Category, originals: &[&str]) -> Identity {
    Identity {
        id: id.into(),
        alias: alias.into(),
        previous: Vec::new(),
        category: category.token().into(),
        custom: false,
        originals: originals.iter().map(|o| o.to_string()).collect(),
        not_a_name_by: None,
        folded: Vec::new(),
        merged_into: None,
    }
}

fn mapping(identities: Vec<Identity>) -> Mapping {
    Mapping {
        identities,
        ..Mapping::default()
    }
}

/// Ann and Bob, people; Acme, an organization holding Ann's wording too.
fn table() -> StandInNames {
    StandInNames::from_mapping(&mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        identity("b", "PERSON_2", Category::Person, &["Bob Roe", "B. Roe"]),
        identity("c", "ORG_1", Category::Organization, &["Acme", "Ann Lee"]),
    ]))
}

fn alias(names: &StandInNames, id: &str) -> String {
    names.name(id).map(|n| n.alias).unwrap_or_default()
}

#[test]
fn a_rename_to_an_alias_another_name_holds_or_held_is_refused() {
    let names = table();
    let held = |alias: &str| NameError::AliasHeld {
        alias: alias.into(),
        by: "a".into(),
    };
    assert_eq!(
        names.rename("b", "PERSON_1").map(drop),
        Err(held("PERSON_1"))
    );
    assert_eq!(names.rename("a", "Client").map(drop), Ok(()));
    assert_eq!(
        names.rename("b", "PERSON_1").map(drop),
        Err(held("PERSON_1"))
    );
    assert_eq!(names.rename("b", "Client").map(drop), Err(held("Client")));
    assert_eq!(alias(&names, "b"), "PERSON_2");
    assert_eq!(names.alias_holder("PERSON_1").as_deref(), Some("a"));
}

#[test]
fn a_name_takes_back_its_own_earlier_alias() {
    let names = table();
    let revision = names.revision();
    assert_eq!(names.rename("a", "PERSON_1").map(drop), Ok(()));
    names.rename("a", "Client").unwrap();
    names.rename("a", "PERSON_1").unwrap();
    let a = names.name("a").unwrap();
    assert_eq!((a.alias.as_str(), a.custom), ("PERSON_1", false));
    assert_eq!(a.earlier, ["Client"]);
    assert_eq!(
        names.rename("a", "1bad").map(drop),
        Err(NameError::InvalidAlias)
    );
    assert!(names.revision() > revision);
}

#[test]
fn merge_keeps_the_spec_refusals_and_unmerge_clears_one_link() {
    let names = table();
    assert_eq!(
        names.merge("c", "a").map(drop),
        Err(NameError::OtherCategory)
    );
    assert_eq!(names.merge("b", "a").map(drop), Ok(()));
    assert_eq!(names.shown("b").unwrap().id, "a");
    assert_eq!(
        names.merge("b", "a").map(drop),
        Err(NameError::Merged("b".into()))
    );
    assert_eq!(names.merge("a", "b").map(drop), Err(NameError::SameGroup));
    assert_eq!(names.unmerge("a").map(drop), Err(NameError::NotMerged));
    assert_eq!(names.unmerge("b").map(drop), Ok(()));
    assert_eq!(names.shown("b").unwrap().id, "b");
}

#[test]
fn set_category_moves_the_whole_group_and_gives_aliases_of_it() {
    let names = table();
    names.merge("b", "a").unwrap();
    names.set_category("b", Category::Organization).unwrap();
    for id in ["a", "b"] {
        assert_eq!(names.name(id).unwrap().category, Category::Organization);
    }
    assert_eq!(alias(&names, "a"), "ORG_2");
    assert_eq!(alias(&names, "b"), "ORG_3");
    names.set_category("a", Category::Person).unwrap();
    assert_eq!(
        (alias(&names, "a"), alias(&names, "b")),
        ("PERSON_1".into(), "PERSON_2".into())
    );
    assert_eq!(
        names.merge("c", "a").map(drop),
        Err(NameError::OtherCategory)
    );
    names.set_category("c", Category::Person).unwrap();
    assert_eq!(names.merge("c", "a").map(drop), Ok(()));
}

#[test]
fn forget_erases_the_group_and_every_other_action_is_refused() {
    let names = table();
    names.merge("b", "a").unwrap();
    names.forget("a").unwrap();
    for id in ["a", "b"] {
        let name = names.name(id).unwrap();
        assert!(name.forgotten && name.wordings.is_empty(), "{id}");
    }
    let forgotten = Err(NameError::Forgotten("a".into()));
    assert_eq!(names.rename("a", "Client").map(drop), forgotten);
    assert_eq!(names.merge("c", "a").map(drop), forgotten);
    assert_eq!(names.shown("b").unwrap().id, "b");
    assert_eq!(names.alias_holder("PERSON_1").as_deref(), Some("a"));
}

#[test]
fn rows_mark_unused_names_duplicates_across_categories_and_members() {
    let names = table();
    names.merge("b", "a").unwrap();
    names.set_category("c", Category::Person).unwrap();
    names.set_category("c", Category::Organization).unwrap();
    let in_use: HashSet<String> = ["b".to_string()].into();
    let rows = list::rows(&names.names(), &in_use);
    let ids: Vec<_> = rows.iter().map(|r| r.name.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert_eq!(
        rows[0]
            .members
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
    assert_eq!((rows[0].unused, rows[1].unused), (false, true));
    assert_eq!(rows[0].duplicates.len(), 1);
    assert_eq!(rows[0].duplicates[0].other.id, "c");
    assert_eq!(&*rows[0].duplicates[0].wording, "Ann Lee");
    assert_eq!(rows[1].duplicates[0].other.id, "a");

    names.forget("c").unwrap();
    let rows = list::rows(&names.names(), &in_use);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].duplicates.is_empty());
}

#[test]
fn absorb_takes_new_names_as_unused_and_keeps_the_tables_aliases() {
    let names = table();
    names.rename("a", "Client").unwrap();
    let mut grown = mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee", "Ms Lee"]),
        identity("d", "PERSON_3", Category::Person, &["Dee"]),
    ]);
    grown.identities[0].previous.clear();
    names.absorb(&grown);
    let a = names.name("a").unwrap();
    assert_eq!(a.alias, "Client");
    assert_eq!(a.wordings.len(), 2);
    let in_use = names.names_in_use();
    assert!(in_use.contains("a") && !in_use.contains("d"));
}

#[test]
fn a_step_undoes_and_redoes_until_its_names_change_again() {
    let names = table();
    let mut rename = names.rename("a", "Client").unwrap();
    assert_eq!(rename.at("a"), Some(names.revision()));
    names.undo(&mut rename).unwrap();
    assert_eq!(alias(&names, "a"), "PERSON_1");
    assert_eq!(rename.at("a"), Some(names.revision()));
    names.redo(&mut rename).unwrap();
    assert_eq!(alias(&names, "a"), "Client");

    let mut category = names.set_category("a", Category::Organization).unwrap();
    names.undo(&mut category).unwrap();
    assert_eq!(names.name("a").unwrap().category, Category::Person);

    let mut merge = names.merge("b", "a").unwrap();
    names.rename("b", "Bee").unwrap();
    assert_eq!(names.undo(&mut merge), Err(NameError::Changed));
    assert_eq!(names.shown("b").unwrap().id, "a");
}

#[test]
fn new_names_take_an_alias_never_given_and_start_unused() {
    let names = table();
    names.rename("b", "Bob").unwrap();
    assert_eq!(
        names.next_alias(Category::Person).as_deref(),
        Some("PERSON_3")
    );
    let made = names
        .new_name(Category::Person, &["Dee", "D.", "Dee"], None)
        .unwrap();
    let numbers: Vec<_> = made.iter().map(|r| r.wording).collect();
    assert_eq!(numbers, [0, 1, 0]);
    let dee = names.name(&made[0].name).unwrap();
    assert_eq!((dee.alias.as_str(), dee.custom), ("PERSON_3", false));
    assert!(!names.names_in_use().contains(&dee.id));
    assert_eq!(
        names.new_name(Category::Person, &[], None),
        Err(NameError::NoWording)
    );
    let held = NameError::AliasHeld {
        alias: "PERSON_2".into(),
        by: "b".into(),
    };
    let taken = names.new_name(Category::Person, &["Eve"], Some("PERSON_2"));
    assert_eq!(taken, Err(held));

    let asked = [
        (Category::Person, "Ann Lee"),
        (Category::Person, "Zed"),
        (Category::Person, "Zed"),
    ];
    let answers = names.name_wordings(&asked).unwrap();
    let ann = NameRef {
        name: "a".into(),
        wording: 0,
    };
    assert_eq!(answers[0], Named::One(ann));
    assert_eq!(answers[1], answers[2]);
    let Named::One(zed) = &answers[1] else {
        panic!("{answers:?}");
    };
    assert_eq!(alias(&names, &zed.name), "PERSON_4");

    let mut held_before = identity("e", "Client", Category::Person, &["Eve"]);
    held_before.previous = vec!["PERSON_7".into()];
    let names = StandInNames::from_mapping(&mapping(vec![held_before]));
    assert_eq!(
        names.next_alias(Category::Person).as_deref(),
        Some("PERSON_8")
    );
}

/// A merge the Project's mapping holds has no Unmerge here; one made in
/// the table has.
#[test]
fn a_saved_merge_is_not_unmerged_here() {
    let mut bob = identity("b", "PERSON_2", Category::Person, &["Bob Roe"]);
    bob.merged_into = Some("a".into());
    let names = StandInNames::from_mapping(&mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        bob,
        identity("c", "PERSON_3", Category::Person, &["Cy"]),
    ]));
    assert!(names.saved_link("b"));
    assert_eq!(names.unmerge("b").map(drop), Err(NameError::Changed));
    assert_eq!(names.shown("b").map(|n| n.id).as_deref(), Some("a"));

    names.merge("c", "a").unwrap();
    assert!(!names.saved_link("c"));
    assert_eq!(names.unmerge("c").map(drop), Ok(()));
}

/// What the mapping changes after the table is built is taken in: a
/// rename, a wording dropped, a merge; a merge made here that would loop
/// with the mapping's goes.
#[test]
fn the_table_takes_in_what_the_mapping_changes() {
    let mut saved = mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        identity("b", "PERSON_2", Category::Person, &["Bob Roe", "B. Roe"]),
        identity("c", "ORG_1", Category::Organization, &["Acme"]),
    ]);
    let names = StandInNames::from_mapping(&saved);

    // A member renamed Ann CLIENT: the page refuses CLIENT to Bob.
    saved.identities[0].alias = "CLIENT".into();
    saved.identities[0].previous = vec!["PERSON_1".into()];
    saved.identities[0].custom = true;
    names.absorb(&saved);
    let ann = names.name("a").unwrap();
    assert_eq!((ann.alias.as_str(), ann.custom), ("CLIENT", true));
    assert_eq!(ann.earlier, ["PERSON_1"]);
    assert_eq!(
        names.rename("b", "CLIENT").map(drop),
        Err(NameError::AliasHeld {
            alias: "CLIENT".into(),
            by: "a".into(),
        })
    );

    // Not a name on "B. Roe": it goes; on the last wording too, and the
    // name is not forgotten.
    saved.identities[1].originals = vec!["Bob Roe".into()];
    names.absorb(&saved);
    let wordings = |names: &StandInNames, id: &str| -> Vec<String> {
        (names.name(id).unwrap().wordings.into_iter())
            .map(|(_, w)| w.to_string())
            .collect()
    };
    assert_eq!(wordings(&names, "b"), ["Bob Roe"]);
    saved.identities[1].originals.clear();
    saved.identities[1].not_a_name_by = Some("lease".into());
    names.absorb(&saved);
    assert!(wordings(&names, "b").is_empty());
    assert!(!names.name("b").unwrap().forgotten);
    // Its Undo brings the wording back.
    saved.identities[1].originals = vec!["Bob Roe".into()];
    saved.identities[1].not_a_name_by = None;
    names.absorb(&saved);
    assert_eq!(wordings(&names, "b"), ["Bob Roe"]);

    // The page merged Ann into Bob; a member merged Bob into Ann: the
    // mapping's merge stays, with no Unmerge.
    names.merge("a", "b").unwrap();
    saved.identities[1].merged_into = Some("a".into());
    names.absorb(&saved);
    assert_eq!(names.shown("b").map(|n| n.id).as_deref(), Some("a"));
    assert_eq!(names.shown("a").map(|n| n.id).as_deref(), Some("a"));
    assert!(names.saved_link("b"));
    let rows = list::rows(&names.names(), &HashSet::new());
    assert_eq!(rows.len(), 2, "{rows:?}");
}

/// As mdoc-vault's rules since #1625: a name renamed back to a generated
/// alias of another category keeps it when its category turns to that one
/// (Decision 87), and a rename's undo and redo give back its `custom`
/// (Decision 86).
#[test]
fn the_copied_rules_keep_decisions_86_and_87() {
    let names = table();
    names.set_category("a", Category::Organization).unwrap();
    assert_eq!(alias(&names, "a"), "ORG_2");
    names.rename("a", "PERSON_1").unwrap();
    names.set_category("a", Category::Person).unwrap();
    assert_eq!(alias(&names, "a"), "PERSON_1");
    assert_eq!(
        names.next_alias(Category::Person).as_deref(),
        Some("PERSON_3")
    );

    let mut rename = names.rename("b", "Client").unwrap();
    assert!(names.name("b").unwrap().custom);
    names.undo(&mut rename).unwrap();
    let b = names.name("b").unwrap();
    assert_eq!((b.alias.as_str(), b.custom), ("PERSON_2", false));
    names.redo(&mut rename).unwrap();
    assert!(names.name("b").unwrap().custom);
}

/// A loop the mapping's merges close with one made here: the one made
/// here goes, and every merge the mapping holds stays.
#[test]
fn a_loop_with_the_mapping_drops_only_the_merge_made_here() {
    let mut saved = mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        identity("b", "PERSON_2", Category::Person, &["Bob Roe"]),
        identity("c", "PERSON_3", Category::Person, &["Cy"]),
    ]);
    let names = StandInNames::from_mapping(&saved);
    names.merge("a", "c").unwrap();
    saved.identities[2].merged_into = Some("b".into());
    names.absorb(&saved);
    saved.identities[1].merged_into = Some("a".into());
    names.absorb(&saved);
    let link = |id: &str| names.name(id).unwrap().merged_into;
    assert_eq!(link("a"), None);
    assert_eq!(link("b").as_deref(), Some("a"));
    assert_eq!(link("c").as_deref(), Some("b"));
    assert!(names.saved_link("b") && names.saved_link("c"));
    assert_eq!(names.shown("c").map(|n| n.id).as_deref(), Some("a"));
}

/// A name the mapping brings with an alias a rename made here took: the
/// rename goes back, and the alias is the new name's.
#[test]
fn a_new_name_takes_its_alias_from_a_rename_made_here() {
    let mut saved = mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        identity("b", "PERSON_2", Category::Person, &["Bob Roe"]),
    ]);
    let names = StandInNames::from_mapping(&saved);
    names.rename("b", "Client").unwrap();
    let mut dee = identity("d", "Client", Category::Person, &["Dee"]);
    dee.custom = true;
    saved.identities.push(dee);
    names.absorb(&saved);
    let b = names.name("b").unwrap();
    assert_eq!((b.alias.as_str(), b.custom), ("PERSON_2", false));
    assert!(!b.earlier.iter().any(|alias| alias == "Client"));
    assert_eq!(names.alias_holder("Client").as_deref(), Some("d"));
}

/// #1673 review, P3: a mapping that repeats an id is read by its first
/// record, as the Vault reads it: a refresh renames that record's name.
#[test]
fn a_refresh_reads_a_repeated_id_by_its_first_record() {
    let mut m = mapping(vec![
        identity("a", "PERSON_1", Category::Person, &["Ann Lee"]),
        identity("a", "PERSON_7", Category::Person, &["A. Lee"]),
    ]);
    let names = StandInNames::from_mapping(&m);
    assert_eq!(alias(&names, "a"), "PERSON_1");
    m.identities[0].alias = "PERSON_3".into();
    names.absorb(&m);
    assert_eq!(alias(&names, "a"), "PERSON_3");
    names.absorb(&m);
    assert_eq!(alias(&names, "a"), "PERSON_3", "a second refresh keeps it");
}

/// #1673 review, P2: a refresh asks which names are forgotten once, not
/// once per name (each answer gathers a whole group): with forgotten
/// merges it did cubic work. The count is the same for 10 forgotten pairs
/// as for 40.
#[test]
fn a_refresh_looks_up_forgotten_groups_once() {
    let forgotten_pairs = |pairs: usize| {
        let mut identities = vec![identity("live", "PERSON_1", Category::Person, &["Ann Lee"])];
        for n in 0..pairs {
            let root = identity(
                &format!("r{n}"),
                &format!("ORG_{}", 2 * n + 1),
                Category::Organization,
                &[],
            );
            let mut member = identity(
                &format!("m{n}"),
                &format!("ORG_{}", 2 * n + 2),
                Category::Organization,
                &[],
            );
            member.merged_into = Some(root.id.clone());
            identities.extend([member, root]);
        }
        mapping(identities)
    };
    let lookups = |m: &Mapping| {
        let names = StandInNames::from_mapping(m);
        let before = super::stand_in::FORGOTTEN_LOOKUPS.with(|n| n.get());
        names.absorb(m);
        super::stand_in::FORGOTTEN_LOOKUPS.with(|n| n.get()) - before
    };
    let (few, many) = (lookups(&forgotten_pairs(10)), lookups(&forgotten_pairs(40)));
    assert!(few >= 1, "a refresh asks");
    assert_eq!(many, few, "once per refresh, not per name");
}

/// The one-pass answer to which names are forgotten is the mapping's own,
/// for each identity: a forgotten pair, a Not a name, a root with no
/// wording whose member has one, a root whose own wordings went as Not a
/// name, a loop, a merge into a missing id and a repeated id.
#[test]
fn the_refresh_finds_the_forgotten_names_the_mapping_does() {
    let linked = |mut i: Identity, into: &str| {
        i.merged_into = Some(into.into());
        i
    };
    let mut not_a_name = identity("n", "PERSON_4", Category::Person, &[]);
    not_a_name.not_a_name_by = Some("doc".into());
    let mut root_not_a_name = identity("t", "PERSON_5", Category::Person, &[]);
    root_not_a_name.not_a_name_by = Some("doc".into());
    let m = mapping(vec![
        identity("live", "PERSON_1", Category::Person, &["Ann Lee"]),
        linked(identity("fm", "PERSON_2", Category::Person, &[]), "fr"),
        identity("fr", "PERSON_3", Category::Person, &[]),
        not_a_name,
        identity("er", "ORG_1", Category::Organization, &[]),
        linked(
            identity("em", "ORG_2", Category::Organization, &["Acme"]),
            "er",
        ),
        root_not_a_name,
        linked(identity("tm", "PERSON_6", Category::Person, &[]), "t"),
        linked(identity("l1", "ORG_3", Category::Organization, &[]), "l2"),
        linked(identity("l2", "ORG_4", Category::Organization, &[]), "l1"),
        linked(
            identity("x", "ORG_5", Category::Organization, &[]),
            "missing",
        ),
        identity("live", "PERSON_7", Category::Person, &[]),
    ]);
    let forgotten = super::stand_in::Forgotten::of(&m);
    for i in &m.identities {
        assert_eq!(forgotten.is(i), m.is_forgotten(i), "{}", i.id);
    }
}
