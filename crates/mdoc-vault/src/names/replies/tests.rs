//! A reply's tokens against its owner's table, the table alone
//! (docs/specs/names-replies.md).
use super::*;
use crate::{
    ReplyOwner,
    names::{Name, Wording},
};
use mdoc_pii::Category::{self, Person};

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
        version: Default::default(),
    }
}

fn table(names: Vec<Name>) -> NamesTable {
    NamesTable { revision: 1, names }
}

/// Votes from one record of `table`'s own that carried each alias,
/// current and earlier, for the name holding it.
fn carried(table: &NamesTable) -> Votes {
    let owner = crate::Owner::Document("d".into());
    let aliases = (table.names.iter())
        .flat_map(|name| {
            (std::iter::once(&name.alias).chain(&name.earlier)).map(|alias| HandedAlias {
                alias: alias.clone(),
                name: Some(name.id.clone()),
                with: Vec::new(),
            })
        })
        .collect();
    Votes {
        owner: Some(owner.clone()),
        document: None,
        records: vec![crate::ExitRecord {
            id: "e".into(),
            made_under: owner,
            document: Some("d".into()),
            aliases,
            request: None,
        }],
    }
}

fn reply(markdown: &str, tokens: Vec<NameToken>) -> Reply {
    Reply {
        id: "r".into(),
        owner: ReplyOwner::Document("d".into()),
        title: "Answer".into(),
        source_app: None,
        markdown: markdown.into(),
        version: Default::default(),
        answers: None,
        names: Vec::new(),
        title_names: Vec::new(),
        read: None,
        created: 5,
        tokens,
    }
}

/// Codex on #1724, P1: a forgotten name's custom alias stays as written
/// in the preview, never a looser spelling of the alias of another name,
/// and so do its earlier aliases.
#[test]
fn the_preview_reads_a_forgotten_names_aliases_as_written() {
    let mut boris = name("b", "PERSON-1", Person, &[""]);
    boris.custom = true;
    boris.earlier = vec!["PAYER".into()];
    let table = table(vec![
        name("a", "PERSON_1", Person, &["Anna Petrova"]),
        boris,
    ]);
    let text = "PERSON-1 paid PERSON_1; PAYER.";
    let preview = table.restore_preview(text, &carried(&table));
    assert_eq!(preview.text, "PERSON-1 paid Anna Petrova; PAYER.");
}

/// Codex on #1716, findings 2 and 3 and its P3: a member with no wording
/// of its own restores its group's primary wording, as the preview does;
/// a merged member forgotten alone stays as written while its root
/// restores; an identity document's root with no wording, its member
/// holding the number, restores a card's line without a panic.
#[test]
fn a_map_from_the_table_s_names_restores_members_as_its_preview() {
    let preview_and_map = |table: &NamesTable, text: &str| {
        let map = RestoreMap::from_names(table.views());
        let preview = table.restore_preview(text, &carried(table)).text;
        (preview, map.restore_in_place(text).text)
    };
    // A member that holds no wording, not forgotten.
    let mut boris = name("b", "PERSON_2", Person, &[]);
    boris.merged_into = Some("a".into());
    let moved = table(vec![
        name("a", "PERSON_1", Person, &["Anna Petrova"]),
        boris,
    ]);
    let (preview, map) = preview_and_map(&moved, "PERSON_2.");
    assert_eq!(preview, "Anna Petrova.");
    assert_eq!(map, preview);

    // A merged member forgotten alone.
    let mut forgotten = name("b", "PERSON_2", Person, &[""]);
    forgotten.merged_into = Some("a".into());
    let alone = table(vec![
        name("a", "PERSON_1", Person, &["Anna Petrova"]),
        forgotten,
    ]);
    let (preview, map) = preview_and_map(&alone, "PERSON_1, PERSON_2.");
    assert_eq!(preview, "Anna Petrova, PERSON_2.");
    assert_eq!(map, preview);

    // An identity document's root with no wording.
    let mut number = name("m", "IDENTITY_2", Category::Identity, &["760531842"]);
    number.merged_into = Some("n".into());
    let card = table(vec![
        name("n", "IDENTITY_1", Category::Identity, &[]),
        number,
    ]);
    let text = "I<RUSIDENTITY_12<<<<<<<<<<<<<<<\n8807145F3307019RUS<<<<<<<<<<<6";
    let (_, map) = preview_and_map(&card, text);
    assert!(map.starts_with("I<RUS7605318422<"), "{map}");
}

/// #1589 lane 1, finding 1: a token the stored reply binds keeps its id
/// against a longer alias of another name over it. Moved where Boris
/// holds `PERSON_1-staff`, a reply binding PERSON_1 to Anna keeps her
/// through a title-only edit.
#[test]
fn a_kept_token_wins_over_a_longer_alias_over_it() {
    let mut boris = name("b", "PERSON_1-staff", Person, &["Boris"]);
    boris.custom = true;
    let table = table(vec![boris]);
    let text = "PERSON_1-staff agreed.";
    let stored = reply(text, vec![NameToken::new(0, 8, Some("anna".into()))]);
    let kept = replies::kept(&stored.markdown, &stored.tokens, text);
    assert_eq!(
        table.name_tokens(text, &carried(&table), &kept),
        [NameToken::new(0, 8, Some("anna".into()))]
    );
}
