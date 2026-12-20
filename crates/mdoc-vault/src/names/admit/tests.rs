//! Admitting a document's names (docs/specs/names-moves.md), the tables
//! alone.
use super::*;
use mdoc_pii::Category::{Organization, Person};

/// A name of `category` holding `wordings`, whose ids are their places;
/// `""` is an erased one, and a name of those alone is forgotten.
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
                text: (!text.is_empty()).then(|| text.to_string()),
            })
            .collect(),
        forgotten,
        merged_into: None,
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

fn wordings_of(table: &NamesTable, id: &str) -> Vec<Option<String>> {
    (table.name(id).unwrap().wordings.iter())
        .map(|wording| wording.text.clone())
        .collect()
}

fn some(wordings: &[&str]) -> Vec<Option<String>> {
    (wordings.iter())
        .map(|w| (!w.is_empty()).then(|| w.to_string()))
        .collect()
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
            wordings: vec![("1".into(), "Ann".into())],
            merged_into: None,
        }]
    );
}

// Admitting.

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
        let (mut table, _) = moved(&from, &uses, &to, None);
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
    let (table, _) = moved(&from, &uses, &to, None);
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
    let (table, _) = moved(&from, &uses, &to, None);
    assert_eq!(table.shown_id("one"), Some("one"));
    assert_eq!(table.shown_id("other"), Some("other"));
}
