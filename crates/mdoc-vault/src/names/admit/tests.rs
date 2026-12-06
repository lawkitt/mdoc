//! Admitting a document's names (docs/specs/names-moves.md): the tables
//! alone, then the Vault's transaction.
use super::*;
use crate::{NewDocument, NewProject, Owner, Vault, VaultError};
use mdoc_pii::Category::{Organization, Person};
use mdoc_pii::names::Names;
use std::sync::Arc;

const KEY: [u8; 32] = [7; 32];

/// A name of `category` holding `wordings`; `""` is an erased slot.
fn name(id: &str, alias: &str, category: Category, wordings: &[&str]) -> Name {
    Name {
        id: id.into(),
        alias: alias.into(),
        custom: false,
        earlier: Vec::new(),
        category,
        wordings: (wordings.iter())
            .map(|w| (!w.is_empty()).then(|| w.to_string()))
            .collect(),
        merged_into: None,
        changed: 1,
    }
}

fn into(mut name: Name, id: &str) -> Name {
    name.merged_into = Some(id.into());
    name
}

/// A table of `names` at revision 1, `given` raised over their aliases.
fn table(names: Vec<Name>) -> NamesTable {
    let mut table = NamesTable {
        revision: 1,
        names,
        given: Vec::new(),
    };
    let aliases: Vec<String> = table.names.iter().map(|n| n.alias.clone()).collect();
    for alias in aliases {
        table.note_alias(&alias);
    }
    table
}

fn at(name: &str, wording: WordingNo) -> NameRef {
    NameRef {
        name: name.into(),
        wording,
    }
}

fn refs(uses: &[(&str, WordingNo)]) -> Vec<NameRef> {
    uses.iter()
        .map(|&(name, wording)| at(name, wording))
        .collect()
}

/// `fresh1`, `fresh2`, …
fn fresh() -> impl FnMut() -> Result<NameId, NameError> {
    let mut given = 0;
    move || {
        given += 1;
        Ok(format!("fresh{given}"))
    }
}

/// `to` after admitting what `uses` brings from `from`.
fn moved(
    from: &NamesTable,
    uses: &Uses<'_>,
    to: &NamesTable,
    back: Option<&Translation>,
) -> (NamesTable, Translation) {
    let mut table = to.clone();
    let incoming = Incoming::of(from, uses, back);
    let translation = admit(&incoming, &mut table, back, &mut fresh()).unwrap();
    (table, translation)
}

fn inverse(translation: &Translation) -> Translation {
    Translation {
        names: (translation.names.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
        wordings: (translation.wordings.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
    }
}

fn ids(incoming: &Incoming) -> Vec<&str> {
    incoming.names.iter().map(|name| name.id.as_str()).collect()
}

fn wordings_of(table: &NamesTable, id: &str) -> Vec<Option<String>> {
    table.name(id).unwrap().wordings.clone()
}

fn some(wordings: &[&str]) -> Vec<Option<String>> {
    (wordings.iter())
        .map(|w| (!w.is_empty()).then(|| w.to_string()))
        .collect()
}

// Standing (Decision 28), as #1587 put it.

#[test]
fn standing_is_live_forgotten_or_unknown() {
    let table = table(vec![
        name("ann", "PERSON_1", Person, &["Ann Lee"]),
        name("gone", "PERSON_2", Person, &["", ""]),
        // A root with no slot, which a member holds the wordings of.
        name("root", "PERSON_3", Person, &[]),
        into(name("member", "PERSON_4", Person, &["Bob"]), "root"),
        // A forgotten name keeps the link it had, and stays forgotten.
        into(name("old", "PERSON_5", Person, &[""]), "root"),
    ]);
    assert_eq!(table.standing("ann"), Standing::Live);
    assert_eq!(table.standing("gone"), Standing::Forgotten);
    assert_eq!(table.standing("root"), Standing::Live);
    assert_eq!(table.standing("member"), Standing::Live);
    assert_eq!(table.standing("old"), Standing::Forgotten);
    assert_eq!(table.standing("nobody"), Standing::Unknown);
}

#[test]
fn the_primary_is_the_fullest_wording_of_the_group() {
    let table = table(vec![
        name("ann", "PERSON_1", Person, &["Ann", "Ann Lee", "A. Lee"]),
        into(
            name("member", "PERSON_2", Person, &["Ann Lee Smith"]),
            "ann",
        ),
        name("root", "PERSON_3", Person, &[]),
        into(name("bob", "PERSON_4", Person, &["Bob"]), "root"),
        into(name("rob", "PERSON_5", Person, &["Robert"]), "root"),
        // Read as one word, a line-end hyphen ties: the wording without it.
        name("vera", "PERSON_6", Person, &["Vere-\nstova", "Verestova"]),
        name("gone", "PERSON_7", Person, &[""]),
    ]);
    // The name shown holds wordings: its fullest, not a member's.
    assert_eq!(table.primary("member"), Some(at("ann", 1)));
    assert_eq!(table.primary("ann"), Some(at("ann", 1)));
    // A root with no slot: the fullest over its members.
    assert_eq!(table.primary("bob"), Some(at("rob", 0)));
    assert_eq!(table.primary("vera"), Some(at("vera", 1)));
    assert_eq!(table.primary("gone"), None);
    assert_eq!(table.primary("nobody"), None);
}

// What comes.

/// Point 1 (#1589 note): a name brings the wordings the review refers to,
/// and no other (names-moves.md, What comes: "A name comes with the
/// wordings the review's references give, and no other").
#[test]
fn a_name_brings_only_the_wordings_referred_to() {
    let from = table(vec![name(
        "ann",
        "PERSON_1",
        Person,
        &["Ann Lee", "Ann", "A. Lee"],
    )]);
    let incoming = Incoming::of(
        &from,
        &Uses {
            refs: &refs(&[("ann", 1)]),
            ..Uses::default()
        },
        None,
    );
    assert_eq!(
        incoming.names,
        vec![IncomingName {
            id: "ann".into(),
            alias: "PERSON_1".into(),
            custom: false,
            category: Person,
            forgotten: false,
            wordings: vec![(1, "Ann".into())],
            slots: 3,
            merged_into: None,
        }]
    );
}

/// Point 2 (#1589 note): a name's links bring the names on them with no
/// wording; another member of its group stays (names-moves.md, What comes:
/// "each name on their merge links at the source", which comes "with no
/// wording").
#[test]
fn the_links_bring_their_names_and_no_other_member() {
    let from = table(vec![
        name("lee", "PERSON_1", Person, &["Lee Group"]),
        into(name("ann", "PERSON_2", Person, &["Ann Lee"]), "mid"),
        into(name("mid", "PERSON_3", Person, &["A. L."]), "lee"),
        into(name("bob", "PERSON_4", Person, &["Bob Lee"]), "lee"),
    ]);
    let incoming = Incoming::of(
        &from,
        &Uses {
            refs: &refs(&[("ann", 0)]),
            ..Uses::default()
        },
        None,
    );
    assert_eq!(ids(&incoming), ["lee", "ann", "mid"]);
    let get = |id: &str| incoming.names.iter().find(|n| n.id == id).unwrap();
    assert_eq!(get("ann").wordings, vec![(0, "Ann Lee".to_string())]);
    assert!(get("mid").wordings.is_empty());
    assert!(get("lee").wordings.is_empty());
    assert_eq!(get("ann").merged_into.as_deref(), Some("mid"));
    assert_eq!(get("mid").merged_into.as_deref(), Some("lee"));
}

#[test]
fn an_assigned_name_comes_with_no_wording_and_a_forgotten_one_with_its_slots() {
    let from = table(vec![
        name("ann", "PERSON_1", Person, &["Ann"]),
        into(name("gone", "PERSON_2", Person, &["", ""]), "ann"),
    ]);
    let incoming = Incoming::of(
        &from,
        &Uses {
            refs: &refs(&[("gone", 1)]),
            assigned: &["ann".to_string()],
            ..Uses::default()
        },
        None,
    );
    assert_eq!(ids(&incoming), ["ann", "gone"]);
    let gone = &incoming.names[1];
    assert!(gone.forgotten && gone.wordings.is_empty());
    assert_eq!((gone.slots, gone.merged_into.as_deref()), (2, None));
    assert!(incoming.names[0].wordings.is_empty());
}

/// A reply token's name brings its group's primary wording, with the name
/// that holds it; with `back` mapping the token's name, no such wording.
#[test]
fn a_reply_token_brings_its_groups_primary() {
    let from = table(vec![
        name("lee", "PERSON_1", Person, &["Ann Lee Smith"]),
        into(name("ann", "PERSON_2", Person, &["Ann"]), "lee"),
    ]);
    let replies = ["ann".to_string()];
    let uses = Uses {
        replies: &replies,
        ..Uses::default()
    };
    let incoming = Incoming::of(&from, &uses, None);
    assert_eq!(ids(&incoming), ["lee", "ann"]);
    assert_eq!(
        incoming.names[0].wordings,
        vec![(0, "Ann Lee Smith".into())]
    );
    assert!(incoming.names[1].wordings.is_empty());
    let back = Translation {
        names: [("ann".to_string(), "ann".to_string())].into(),
        ..Translation::default()
    };
    let undo = Incoming::of(&from, &uses, Some(&back));
    // `lee` came only by the link, which `back` does not map.
    assert_eq!(ids(&undo), ["ann"]);
    assert_eq!(undo.names[0].merged_into, None);
}

// Admitting.

#[test]
fn an_unknown_name_arrives_as_it_comes() {
    let from = table(vec![{
        let mut ann = name("ann", "Client", Person, &["Ann Lee", "Ann", "Ann Lee"]);
        ann.custom = true;
        ann
    }]);
    let to = table(vec![name("bob", "PERSON_4", Person, &["Bob"])]);
    let uses = Uses {
        refs: &refs(&[("ann", 2), ("ann", 0), ("ann", 1)]),
        ..Uses::default()
    };
    let (table, translation) = moved(&from, &uses, &to, None);
    let ann = table.name("ann").unwrap();
    assert_eq!((ann.alias.as_str(), ann.custom), ("Client", true));
    assert!(ann.earlier.is_empty());
    // Numbered in their order, a repeated wording once.
    assert_eq!(ann.wordings, some(&["Ann Lee", "Ann"]));
    assert_eq!(ann.changed, 2);
    assert_eq!(translation.wordings[&at("ann", 2)], at("ann", 0));
    assert_eq!(translation.wordings[&at("ann", 1)], at("ann", 1));
    assert_eq!(translation.names["ann"], "ann");
    assert_eq!(table.names[0], to.names[0]);
}

#[test]
fn a_live_name_takes_the_wordings_it_lacks_and_keeps_its_link() {
    let from = table(vec![name("ann", "PERSON_1", Person, &["Ann", "Ann Lee"])]);
    let to = table(vec![
        name("lee", "PERSON_7", Person, &["Lee"]),
        into(name("ann", "Client", Person, &["Ann"]), "lee"),
    ]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("ann", 1)]),
        ..Uses::default()
    };
    let (table, translation) = moved(&from, &uses, &to, None);
    let ann = table.name("ann").unwrap();
    assert_eq!(ann.wordings, some(&["Ann", "Ann Lee"]));
    assert_eq!(
        (ann.alias.as_str(), ann.merged_into.as_deref()),
        ("Client", Some("lee"))
    );
    assert_eq!(translation.wordings[&at("ann", 1)], at("ann", 1));
    assert_eq!(table.given, to.given);
}

#[test]
fn a_live_name_whose_id_is_forgotten_there_takes_a_fresh_id() {
    let from = table(vec![name("ann", "PERSON_1", Person, &["Ann"])]);
    let to = table(vec![name("ann", "PERSON_1", Person, &[""])]);
    let uses = Uses {
        refs: &refs(&[("ann", 0)]),
        ..Uses::default()
    };
    let (table, translation) = moved(&from, &uses, &to, None);
    assert_eq!(translation.names["ann"], "fresh1");
    let new = table.name("fresh1").unwrap();
    // PERSON_1 is the forgotten name's for good.
    assert_eq!(new.alias, "PERSON_2");
    assert_eq!(new.wordings, some(&["Ann"]));
    assert_eq!(table.name("ann"), to.name("ann"));
}

/// Decision 60: the forgotten name of its id, when it shows the alias the
/// text has; otherwise a new forgotten name under a fresh id.
#[test]
fn a_forgotten_name_is_the_one_there_when_it_shows_its_alias() {
    let from = table(vec![name("gone", "PERSON_1", Person, &["", "", ""])]);
    let uses = Uses {
        refs: &refs(&[("gone", 2)]),
        ..Uses::default()
    };
    let same = table(vec![name("gone", "PERSON_1", Person, &[""])]);
    let (table, translation) = moved(&from, &uses, &same, None);
    assert_eq!(table.names.len(), 1);
    assert_eq!(wordings_of(&table, "gone"), vec![None; 3]);
    for number in 0..3 {
        assert_eq!(
            translation.wordings[&at("gone", number)],
            at("gone", number)
        );
    }
    let renamed = self::table(vec![name("gone", "Client", Person, &[""])]);
    let (table, translation) = moved(&from, &uses, &renamed, None);
    assert_eq!(translation.names["gone"], "fresh1");
    let new = table.name("fresh1").unwrap();
    assert_eq!(
        (new.alias.as_str(), new.merged_into.as_deref()),
        ("PERSON_1", None)
    );
    assert_eq!(new.wordings, vec![None; 3]);
    let unknown = self::table(vec![]);
    let (table, _) = moved(&from, &uses, &unknown, None);
    assert_eq!(wordings_of(&table, "gone"), vec![None; 3]);
}

/// Decision 64: an alias held or once held there is not kept; one no
/// name holds is, even when a fresh id is taken. `given` rises over both.
#[test]
fn a_new_name_keeps_its_alias_when_free_else_takes_a_generated_one() {
    let from = table(vec![
        name("ann", "PERSON_1", Person, &["Ann"]),
        name("bob", "PERSON_2", Person, &["Bob"]),
        name("cat", "PERSON_9", Person, &["Cat"]),
    ]);
    let mut lee = name("lee", "Witness", Person, &["Lee"]);
    lee.earlier = vec!["PERSON_9".into()];
    let to = table(vec![name("zed", "PERSON_1", Person, &["Zed"]), lee]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("bob", 0), ("cat", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &to, None);
    let alias = |id: &str| table.name(id).unwrap().alias.clone();
    assert_eq!(alias("bob"), "PERSON_2");
    // Not PERSON_2, which `bob` keeps.
    assert_eq!(alias("ann"), "PERSON_3");
    assert_eq!(alias("cat"), "PERSON_4");
    assert_eq!(table.given, vec![(Person, 4)]);
}

/// Point 3 (#1589 note), one: a new name whose wording a merged group
/// holds arrives linked to the name that group shows as (names-moves.md,
/// Admitting: a match M, "every such holder shows as M"; "one: each of its
/// new names is linked to that name").
#[test]
fn a_match_in_a_merged_group_links_to_the_name_it_shows_as() {
    let from = table(vec![name("ann", "PERSON_1", Person, &["Ann Lee"])]);
    let to = table(vec![
        name("lee", "PERSON_5", Person, &["Lee"]),
        into(name("p", "PERSON_6", Person, &["Ann Lee"]), "lee"),
    ]);
    let uses = Uses {
        refs: &refs(&[("ann", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &to, None);
    let ann = table.name("ann").unwrap();
    assert_eq!(ann.merged_into.as_deref(), Some("lee"));
    // Its own alias, shown after an Unmerge (Decision 65).
    assert_eq!(ann.alias, "PERSON_1");
    // No wording is added to another id.
    assert_eq!(table.name("p"), to.name("p"));
}

/// Point 3, none and several: new names that match nothing keep their
/// links; a group whose members match two names there is taken apart,
/// each linked to its own match (names-moves.md, Admitting: "none: its new
/// names keep their links to each other"; "several: each new name is
/// linked to its own match, else unlinked").
#[test]
fn a_group_keeps_its_links_unless_it_matches_several_names() {
    let from = table(vec![
        name("lee", "PERSON_1", Person, &["Bob Lee"]),
        into(name("ann", "PERSON_2", Person, &["Ann Lee"]), "lee"),
    ]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("lee", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &self::table(vec![]), None);
    assert_eq!(
        table.name("ann").unwrap().merged_into.as_deref(),
        Some("lee")
    );
    let to = self::table(vec![
        name("p", "PERSON_5", Person, &["Ann Lee"]),
        name("r", "PERSON_6", Person, &["Bob Lee"]),
    ]);
    let (table, _) = moved(&from, &uses, &to, None);
    assert_eq!(table.name("ann").unwrap().merged_into.as_deref(), Some("p"));
    assert_eq!(table.name("lee").unwrap().merged_into.as_deref(), Some("r"));
    // Several, and one member matches nothing: it arrives unlinked.
    let only = self::table(vec![
        name("p", "PERSON_5", Person, &["Ann Lee"]),
        name("q", "PERSON_6", Person, &["Lee"]),
    ]);
    let from = self::table(vec![
        name("lee", "PERSON_1", Person, &["Lee"]),
        into(name("ann", "PERSON_2", Person, &["Ann Lee"]), "lee"),
        into(name("cy", "PERSON_3", Person, &["Cy"]), "lee"),
    ]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("lee", 0), ("cy", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &only, None);
    assert_eq!(table.name("ann").unwrap().merged_into.as_deref(), Some("p"));
    assert_eq!(table.name("lee").unwrap().merged_into.as_deref(), Some("q"));
    assert_eq!(table.name("cy").unwrap().merged_into, None);
}

/// Point 3: a wording another incoming group brings too matches nothing.
#[test]
fn a_wording_two_incoming_groups_bring_matches_nothing() {
    let from = table(vec![
        name("ann", "PERSON_1", Person, &["A. Lee"]),
        name("amy", "PERSON_2", Person, &["A. Lee"]),
    ]);
    let to = table(vec![name("p", "PERSON_5", Person, &["A. Lee"])]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("amy", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &to, None);
    assert_eq!(table.name("ann").unwrap().merged_into, None);
    assert_eq!(table.name("amy").unwrap().merged_into, None);
}

/// Decision 73: no new name is linked into a group of another category,
/// a `Live` root the destination recategorized included.
#[test]
fn no_new_name_joins_a_group_of_another_category() {
    let from = table(vec![
        name("acme", "PERSON_1", Person, &["Acme"]),
        into(name("ann", "PERSON_2", Person, &["Ann"]), "acme"),
    ]);
    let to = table(vec![name("acme", "ORG_1", Organization, &["Acme Ltd"])]);
    let uses = Uses {
        refs: &refs(&[("ann", 0)]),
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &to, None);
    let ann = table.name("ann").unwrap();
    assert_eq!((ann.category, ann.merged_into.as_deref()), (Person, None));
    assert_eq!(table.name("acme"), to.name("acme"));
}

/// The destination's links win: a reply's token of a name merged there
/// restores that group's primary.
#[test]
fn a_reply_restores_the_primary_of_the_group_it_joins() {
    let from = table(vec![name("ann", "PERSON_1", Person, &["Ann"])]);
    let to = table(vec![
        name("lee", "PERSON_5", Person, &["Ann Lee Smith"]),
        into(name("ann", "PERSON_1", Person, &["Ann"]), "lee"),
    ]);
    let replies = ["ann".to_string()];
    let uses = Uses {
        replies: &replies,
        ..Uses::default()
    };
    let (table, _) = moved(&from, &uses, &to, None);
    assert_eq!(table, to);
    assert_eq!(table.primary("ann"), Some(at("lee", 0)));
}

/// With `back`, the id a name had is claimed before another incoming name
/// of that id can take it (review of #1631): two incoming names never
/// become one, and the one `back` maps returns to its own.
#[test]
fn back_claims_the_ids_it_gives_first() {
    let from = table(vec![
        name("x", "PERSON_1", Person, &["Peter"]),
        name("y", "PERSON_2", Person, &["Anna"]),
    ]);
    let to = table(vec![name("x", "PERSON_1", Person, &["Anna"])]);
    let back = Translation {
        names: [("y".to_string(), "x".to_string())].into(),
        wordings: [(at("y", 0), at("x", 0))].into(),
    };
    let uses = Uses {
        refs: &refs(&[("x", 0), ("y", 0)]),
        ..Uses::default()
    };
    let (table, translation) = moved(&from, &uses, &to, Some(&back));
    assert_eq!(translation.names["y"], "x");
    assert_eq!(translation.wordings[&at("y", 0)], at("x", 0));
    let x = &translation.names["x"];
    assert_ne!(x, "x");
    assert_eq!(wordings_of(&table, x), some(&["Peter"]));
    assert_eq!(wordings_of(&table, "x"), some(&["Anna"]));
}

/// A document using X, moved from A into a table that links X to Y, then
/// moved back: A's table as it was.
#[test]
fn a_move_and_its_move_back_leave_the_table_it_left() {
    let a = table(vec![name("x", "PERSON_1", Person, &["Ann Lee"])]);
    let b = table(vec![
        name("y", "PERSON_4", Person, &["Lee"]),
        into(name("x", "PERSON_1", Person, &["Ann"]), "y"),
    ]);
    let uses = refs(&[("x", 0)]);
    let (b_after, there) = moved(
        &a,
        &Uses {
            refs: &uses,
            ..Uses::default()
        },
        &b,
        None,
    );
    assert_eq!(wordings_of(&b_after, "x"), some(&["Ann", "Ann Lee"]));
    let back_refs: Vec<NameRef> = uses.iter().map(|r| there.wordings[r].clone()).collect();
    let back = inverse(&there);
    let (a_after, translation) = moved(
        &b_after,
        &Uses {
            refs: &back_refs,
            ..Uses::default()
        },
        &a,
        Some(&back),
    );
    assert_eq!(a_after, a);
    assert_eq!(translation.wordings[&at("x", 1)], at("x", 0));
}

/// The translation maps every incoming id and wording, each to one of its
/// own: two incoming names never become one.
#[test]
fn the_translation_inverts() {
    let from = table(vec![
        name("ann", "PERSON_1", Person, &["Ann", "A."]),
        name("bob", "PERSON_2", Person, &["", ""]),
        into(name("cy", "PERSON_3", Person, &["Cy"]), "ann"),
    ]);
    let to = table(vec![
        name("ann", "PERSON_1", Person, &["A."]),
        name("bob", "PERSON_2", Person, &["Bob"]),
    ]);
    let uses = Uses {
        refs: &refs(&[("ann", 0), ("ann", 1), ("bob", 1), ("cy", 0)]),
        ..Uses::default()
    };
    // `back` sends two names to one id: the second takes a fresh one.
    let back = Translation {
        names: [("bob", "ann"), ("cy", "ann")]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .into(),
        ..Translation::default()
    };
    for back in [None, Some(&back)] {
        let incoming = Incoming::of(&from, &uses, back);
        let mut table = to.clone();
        let translation = admit(&incoming, &mut table, back, &mut fresh()).unwrap();
        let inverted = inverse(&translation);
        assert_eq!(inverted.names.len(), translation.names.len(), "{back:?}");
        assert_eq!(inverted.wordings.len(), translation.wordings.len());
        for name in &incoming.names {
            assert!(table.name(&translation.names[&name.id]).is_some());
            for number in 0..name.slots {
                if !name.forgotten && !name.wordings.iter().any(|(n, _)| *n == number) {
                    continue;
                }
                let there = &translation.wordings[&at(&name.id, number)];
                assert_eq!(there.name, translation.names[&name.id]);
            }
        }
    }
}

#[test]
fn a_refused_admit_leaves_the_table() {
    let from = table(vec![name("ann", "PERSON_1", Person, &["Ann"])]);
    let to = table(vec![name("ann", "PERSON_1", Person, &[""])]);
    let incoming = Incoming::of(
        &from,
        &Uses {
            refs: &refs(&[("ann", 0)]),
            ..Uses::default()
        },
        None,
    );
    let mut table = to.clone();
    let mut refuse = || Err(NameError::Store("no id".into()));
    let refused = admit(&incoming, &mut table, None, &mut refuse);
    assert!(refused.is_err());
    assert_eq!(table, to);
}

// The Vault's transaction.

fn vault_at(root: &std::path::Path) -> Vault {
    Vault::open(root, &KEY).unwrap()
}

fn document(vault: &Vault, project: Option<&str>) -> String {
    let document = vault.create_document(NewDocument {
        project: project.map(str::to_string),
        title: "Letter".into(),
        source_kind: crate::SourceKind::Pdf,
        origin: crate::DocumentOrigin::Ordinary,
        markdown: "Ann Lee wrote.".into(),
    });
    document.unwrap().id
}

fn project(vault: &Vault) -> Owner {
    Owner::Project((vault.create_project(NewProject::default()).unwrap()).id)
}

fn wording(door: &dyn mdoc_pii::names::Names, category: Category, wording: &str) -> NameRef {
    match door
        .name_wordings(&[(category, wording)])
        .unwrap()
        .remove(0)
    {
        mdoc_pii::names::Named::One(reference) => reference,
        several => panic!("{several:?}"),
    }
}

#[test]
fn admit_names_writes_the_table_joined_and_its_door_shows_it() {
    let temp = tempfile::tempdir().unwrap();
    let vault = vault_at(&temp.path().join("vault"));
    let (a, b) = (project(&vault), project(&vault));
    let document = document(&vault, Some(a.id()));
    let ann = wording(&*vault.names(&a).unwrap(), Person, "Ann Lee");
    let door = vault.names(&b).unwrap();
    let uses = [ann.clone()];
    let uses = Uses {
        refs: &uses,
        ..Uses::default()
    };
    let translation = vault.admit_names(&document, &a, &b, &uses, None).unwrap();
    assert_eq!(translation.wordings[&ann], ann);
    assert_eq!(door.table().revision, 1);
    assert_eq!(wordings_of(&door.table(), &ann.name), some(&["Ann Lee"]));
    let reread = vault_at(&temp.path().join("vault"));
    assert_eq!(*reread.names(&b).unwrap().table(), *door.table());
    // Again: nothing changes, nothing is written.
    vault.admit_names(&document, &a, &b, &uses, None).unwrap();
    assert_eq!(door.table().revision, 1);
    // From a table the document is not in, or into its own: refused.
    let other = project(&vault);
    let refused = vault.admit_names(&document, &other, &b, &uses, None);
    assert!(
        matches!(refused, Err(VaultError::NotFound { .. })),
        "{refused:?}"
    );
    let refused = vault.admit_names(&document, &a, &a, &uses, None);
    assert!(
        matches!(refused, Err(VaultError::AlreadyThere)),
        "{refused:?}"
    );
}

/// An admit that changes nothing still shows its door the ids it answers
/// with, though another handle wrote them (review of #1631).
#[test]
fn admit_names_shows_its_door_what_another_handle_wrote() {
    let temp = tempfile::tempdir().unwrap();
    let vault = vault_at(&temp.path().join("vault"));
    let (a, b) = (project(&vault), project(&vault));
    let document = document(&vault, Some(a.id()));
    let ann = wording(&*vault.names(&a).unwrap(), Person, "Ann Lee");
    let door = vault.names(&b).unwrap();
    let uses = [ann.clone()];
    let uses = Uses {
        refs: &uses,
        ..Uses::default()
    };
    let other = vault_at(&temp.path().join("vault"));
    other.admit_names(&document, &a, &b, &uses, None).unwrap();
    assert_eq!(door.table().revision, 0);
    let translation = vault.admit_names(&document, &a, &b, &uses, None).unwrap();
    assert_eq!(door.table().revision, 1);
    assert!(
        door.table()
            .name(&translation.wordings[&ann].name)
            .is_some()
    );
}

/// Decision 66: a filed document's own Unfiled table stays, and takes
/// what a move to Unfiled brings.
#[test]
fn admit_names_reaches_a_filed_documents_own_table() {
    let temp = tempfile::tempdir().unwrap();
    let vault = vault_at(&temp.path().join("vault"));
    let a = project(&vault);
    let document = document(&vault, Some(a.id()));
    let ann = wording(&*vault.names(&a).unwrap(), Person, "Ann Lee");
    let own = Owner::Document(document.clone());
    let uses = [ann.clone()];
    let uses = Uses {
        refs: &uses,
        ..Uses::default()
    };
    vault.admit_names(&document, &a, &own, &uses, None).unwrap();
    // Its door opens once it is Unfiled again.
    vault.move_document(&document, None).unwrap();
    let stored = vault.names(&own).unwrap().table();
    assert_eq!(wordings_of(&stored, &ann.name), some(&["Ann Lee"]));
}

/// A stop at either side of the table's write: the table joined is wholly
/// as it was or wholly admitted, never part of it.
#[test]
fn a_stopped_admit_leaves_the_table_old_or_new() {
    use crate::{Fault, Stage};
    use std::sync::atomic::{AtomicBool, Ordering};
    for (stage, lands) in [(Stage::BeforeRename, false), (Stage::AfterRename, true)] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let armed = Arc::new(AtomicBool::new(false));
        let stop = armed.clone();
        let hook = Arc::new(move |step: &crate::WriteStep<'_>| {
            let names = step.kind == crate::ObjectKind::Names && step.stage == stage;
            if names && stop.load(Ordering::SeqCst) {
                Fault::Crash
            } else {
                Fault::Continue
            }
        });
        let vault = Vault::open_with_hook(&root, &KEY, hook).unwrap();
        let (a, b) = (project(&vault), project(&vault));
        let document = document(&vault, Some(a.id()));
        let source = vault.names(&a).unwrap();
        let ann = wording(&*source, Person, "Ann Lee");
        let bob = wording(&*source, Person, "Bob");
        source.merge(&bob.name, &ann.name).unwrap();
        let joined = vault.names(&b).unwrap();
        wording(&*joined, Person, "Cy");
        let before = (*joined.table()).clone();
        armed.store(true, Ordering::SeqCst);
        let uses = [ann.clone(), bob.clone()];
        let uses = Uses {
            refs: &uses,
            ..Uses::default()
        };
        let stopped = vault.admit_names(&document, &a, &b, &uses, None);
        assert!(matches!(stopped, Err(VaultError::Crashed)), "{stopped:?}");
        drop((source, joined, vault));
        let reopened = vault_at(&root);
        let table = reopened.names(&b).unwrap().table();
        if lands {
            assert_eq!(table.revision, before.revision + 1);
            assert_eq!(table.names.len(), 3);
            assert_eq!(
                table.name(&bob.name).unwrap().merged_into.as_deref(),
                Some(ann.name.as_str())
            );
        } else {
            assert_eq!(*table, before);
        }
    }
}

/// Decision 73's test: a Person arriving with a wording an Organization
/// holds there is then held once per category, never `Several`.
#[test]
fn a_wording_held_in_two_categories_answers_each_ask() {
    let temp = tempfile::tempdir().unwrap();
    let vault = vault_at(&temp.path().join("vault"));
    let (a, b) = (project(&vault), project(&vault));
    let document = document(&vault, Some(a.id()));
    let acme = wording(&*vault.names(&a).unwrap(), Person, "Acme");
    let joined = vault.names(&b).unwrap();
    let org = wording(&*joined, Organization, "Acme");
    let uses = [acme.clone()];
    let uses = Uses {
        refs: &uses,
        ..Uses::default()
    };
    vault.admit_names(&document, &a, &b, &uses, None).unwrap();
    assert_eq!(wording(&*joined, Person, "Acme"), acme);
    assert_eq!(wording(&*joined, Organization, "Acme"), org);
    assert_eq!(joined.table().name(&acme.name).unwrap().merged_into, None);
}
