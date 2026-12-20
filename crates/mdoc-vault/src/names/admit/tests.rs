//! Admitting a document's names (docs/specs/names-moves.md), the tables
//! alone.
use super::*;
use mdoc_pii::Category::{Organization, Person};

/// A name of `category` holding `wordings`, whose ids are their places;
/// one holding only `""` is forgotten.
fn name(id: &str, alias: &str, category: Category, wordings: &[&str]) -> Name {
    let forgotten = !wordings.is_empty() && wordings.iter().all(|text| text.is_empty());
    Name {
        id: id.into(),
        alias: alias.into(),
        custom: false,
        earlier: Vec::new(),
        category,
        wordings: (wordings.iter().enumerate())
            .filter(|_| !forgotten)
            .map(|(at, text)| Wording {
                id: at.to_string(),
                ..Wording::new(text)
            })
            .collect(),
        forgotten,
        came_forgotten: false,
        merged_into: None,
        decided: Default::default(),
        renamed: Default::default(),
        changed: 1,
    }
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

fn at(name: &str, wording: u32) -> NameRef {
    NameRef {
        name: name.into(),
        wording: wording.to_string(),
    }
}

fn refs(uses: &[(&str, u32)]) -> Vec<NameRef> {
    uses.iter()
        .map(|&(name, wording)| at(name, wording))
        .collect()
}

/// `to` after admitting what `uses` brings from `from`.
fn moved(from: &NamesTable, uses: &Uses<'_>, to: &NamesTable) -> NamesTable {
    let mut table = to.clone();
    admit(&Incoming::of(from, uses, to), &mut table).unwrap();
    table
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
        &NamesTable::default(),
    );
    assert_eq!(
        incoming.names,
        vec![IncomingName {
            id: "ann".into(),
            alias: "PERSON_1".into(),
            custom: false,
            category: Person,
            forgotten: false,
            wordings: vec![Wording {
                id: "1".into(),
                ..Wording::new("Ann")
            }],
            merged_into: None,
            decided: Default::default(),
            renamed: Default::default(),
        }]
    );
}

// Admitting.

/// A name that arrives by a wording two names of one group hold is linked
/// to one of them, not to the name they show as (review of #1859): once
/// both are unmerged, in either order, that group holds the wording no
/// more.
#[test]
fn an_arriving_name_leaves_a_group_with_its_wordings_holders() {
    let merged = |id: &str, alias: &str| Name {
        merged_into: Some("north".into()),
        ..name(id, alias, Organization, &["Elm Row LLP"])
    };
    let to = table(vec![
        name("north", "ORG_1", Organization, &["Northwind Ltd"]),
        merged("elm", "ORG_2"),
        merged("row", "ORG_3"),
    ]);
    let from = table(vec![name("came", "ORG_1", Organization, &["Elm Row LLP"])]);
    let uses = Uses {
        refs: &refs(&[("came", 0)]),
        ..Uses::default()
    };
    for order in [["elm", "row"], ["row", "elm"]] {
        let mut table = moved(&from, &uses, &to);
        assert_eq!(table.shown_id("came"), Some("north"));
        for holder in order {
            table.unmerge(holder).unwrap();
        }
        assert_ne!(table.shown_id("came"), Some("north"));
    }
}

/// Two names apart at the source, each bringing another wording of one
/// name held where they go, both match it (fresh read of #1859): only a
/// name apart that brings the same wording stands in a match's way.
#[test]
fn names_apart_with_other_wordings_of_one_holder_both_match() {
    let to = table(vec![name(
        "elm",
        "ORG_1",
        Organization,
        &["Elm Row LLP", "Elm Row"],
    )]);
    let from = table(vec![
        name("long", "ORG_1", Organization, &["Elm Row LLP"]),
        name("short", "ORG_2", Organization, &["Elm Row"]),
    ]);
    let uses = Uses {
        refs: &refs(&[("long", 0), ("short", 0)]),
        ..Uses::default()
    };
    let table = moved(&from, &uses, &to);
    assert_eq!(table.shown_id("long"), Some("elm"));
    assert_eq!(table.shown_id("short"), Some("elm"));
}

/// Two names apart at the source that bring one wording match no name
/// that holds it (Decision 3): linked to it, they would be one name where
/// they go, and one's alias would restore the other.
#[test]
fn names_apart_with_one_wording_match_no_holder() {
    let to = table(vec![name("elm", "ORG_1", Organization, &["Elm Row LLP"])]);
    let from = table(vec![
        name("one", "ORG_1", Organization, &["Elm Row LLP"]),
        name("other", "ORG_2", Organization, &["Elm Row LLP"]),
    ]);
    let uses = Uses {
        refs: &refs(&[("one", 0), ("other", 0)]),
        ..Uses::default()
    };
    let table = moved(&from, &uses, &to);
    assert_eq!(table.shown_id("one"), Some("one"));
    assert_eq!(table.shown_id("other"), Some("other"));
}
