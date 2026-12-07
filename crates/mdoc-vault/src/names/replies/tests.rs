//! A reply's tokens against its owner's table, the table alone
//! (docs/specs/names-replies.md).
use super::*;
use crate::{ReplyOwner, names::Name};
use mdoc_pii::Category::{self, Person};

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

fn table(names: Vec<Name>) -> NamesTable {
    NamesTable {
        revision: 1,
        names,
        given: Vec::new(),
    }
}

fn reply(markdown: &str, tokens: Vec<NameToken>) -> Reply {
    Reply {
        id: "r".into(),
        owner: ReplyOwner::Document("d".into()),
        title: "Answer".into(),
        source_app: None,
        markdown: markdown.into(),
        created: 5,
        tokens: Some(tokens),
    }
}

fn restored(table: &NamesTable, reply: &Reply) -> String {
    table.restore_reply(reply).text
}

/// Each alias token takes its holder's id, an earlier alias and a
/// forgotten name's included; a loose spelling names the generated
/// alias's holder; an alias as written names its holder before a looser
/// reading of it; an alias no name holds names no one.
#[test]
fn a_token_takes_the_id_of_the_alias_holder() {
    let mut anna = name("a", "PERSON_1", Person, &["Anna Petrova"]);
    anna.earlier = vec!["PERSON_7".into()];
    let mut custom = name("c", "PERSON-2", Person, &["Carl"]);
    custom.custom = true;
    let table = table(vec![
        anna,
        custom,
        name("b", "PERSON_2", Person, &["Boris"]),
        name("f", "PERSON_3", Person, &[""]),
    ]);
    let text = "PERSON_1, PERSON_7, person-1, PERSON-2, PERSON_3 and PERSON_9.";
    let names: Vec<_> = (table.name_tokens(text).into_iter())
        .map(|token| (&text[token.start..token.end], token.name))
        .collect();
    let id = |id: &str| Some(id.to_string());
    assert_eq!(
        names,
        [
            ("PERSON_1", id("a")),
            ("PERSON_7", id("a")),
            ("person-1", id("a")),
            ("PERSON-2", id("c")),
            ("PERSON_3", id("f")),
            ("PERSON_9", None),
        ]
    );
}

/// An edit keeps the id the stored reply gives an alias, whatever the
/// table gives it now; an alias new to the reply is read from the table.
#[test]
fn an_edit_keeps_the_ids_the_stored_reply_gives() {
    let table = table(vec![
        name("a", "PERSON_1", Person, &["Anna"]),
        name("b", "PERSON_2", Person, &["Boris"]),
    ]);
    let stored = reply(
        "PERSON_1 wrote.",
        vec![NameToken::new(0, 8, Some("moved".into()))],
    );
    let tokens = table.name_tokens_keeping("PERSON_2 and PERSON_1 wrote.", &stored);
    let names: Vec<_> = tokens.into_iter().map(|token| token.name).collect();
    assert_eq!(names, [Some("b".into()), Some("moved".into())]);
}

/// A token restores to the fullest wording of the group its name shows
/// in, under the alias it holds: a merged name's token restores the
/// group's; a forgotten name's, an unknown one's and one naming no one
/// stay as written.
#[test]
fn a_token_restores_its_groups_primary_wording() {
    let mut boris = name("b", "PERSON_2", Person, &["Boris"]);
    boris.merged_into = Some("a".into());
    let table = table(vec![
        name("a", "PERSON_1", Person, &["Anna", "Anna Petrova"]),
        boris,
        name("f", "PERSON_3", Person, &[""]),
    ]);
    let text = "PERSON_1, PERSON_2, PERSON_3, PERSON_4, PERSON_5.";
    let token = |at: usize, id: Option<&str>| NameToken::new(at, at + 8, id.map(str::to_string));
    let reply = reply(
        text,
        vec![
            token(0, Some("a")),
            token(10, Some("b")),
            token(20, Some("f")),
            token(30, Some("gone")),
            token(40, None),
        ],
    );
    assert_eq!(
        restored(&table, &reply),
        "Anna Petrova, Anna Petrova, PERSON_3, PERSON_4, PERSON_5."
    );
    assert_eq!(table.restore_reply(&reply).values, 1);
}

/// A restore map made from the table's names (`RestoreMap::from_names`,
/// #1624) restores as a reply's preview does: a merged name's token to
/// its group's primary wording, a forgotten or unknown one's as written.
#[test]
fn a_map_from_the_table_s_names_restores_as_its_preview() {
    let mut boris = name("b", "PERSON_2", Person, &["Boris"]);
    boris.merged_into = Some("a".into());
    let table = table(vec![
        name("a", "PERSON_1", Person, &["Anna", "Anna Petrova"]),
        boris,
        name("f", "PERSON_3", Person, &[""]),
    ]);
    let text = "PERSON_1, PERSON_2, PERSON_3, PERSON_4.";
    let map = RestoreMap::from_names(table.names.iter().map(Name::view).collect());
    let preview = table.restore_preview(text).text;
    assert_eq!(preview, "Anna Petrova, Anna Petrova, PERSON_3, PERSON_4.");
    assert_eq!(map.restore_in_place(text).text, preview);
    assert_eq!(restore_reply(&table, text), preview);
}

/// The reply box's reading of a table's names (`RestoreMap::restore_reply`).
fn restore_reply(table: &NamesTable, text: &str) -> String {
    let names: Vec<_> = table.names.iter().map(Name::view).collect();
    RestoreMap::restore_reply(&names, text).text
}

/// Codex on #1724, P1: a forgotten name's custom alias stays as written
/// in the box as in the preview, never a looser spelling of the alias of
/// another name, and so do its earlier aliases.
#[test]
fn the_box_reads_a_forgotten_names_aliases_as_the_preview_does() {
    let mut boris = name("b", "PERSON-1", Person, &[""]);
    boris.custom = true;
    boris.earlier = vec!["PAYER".into()];
    let table = table(vec![
        name("a", "PERSON_1", Person, &["Anna Petrova"]),
        boris,
    ]);
    let text = "PERSON-1 paid PERSON_1; PAYER.";
    let preview = table.restore_preview(text);
    assert_eq!(preview.text, "PERSON-1 paid Anna Petrova; PAYER.");
    let names: Vec<_> = table.names.iter().map(Name::view).collect();
    assert_eq!(RestoreMap::restore_reply(&names, text), preview);
}

/// Codex on #1716, findings 2 and 3 and its P3: a member with no wording
/// of its own restores its group's primary wording, as the preview does;
/// a merged member forgotten alone stays as written while its root
/// restores; an identity document's root with no wording, its member
/// holding the number, restores a card's line without a panic.
#[test]
fn a_map_from_the_table_s_names_restores_members_as_its_preview() {
    let preview_and_map = |table: &NamesTable, text: &str| {
        let map = RestoreMap::from_names(table.names.iter().map(Name::view).collect());
        let preview = table.restore_preview(text).text;
        assert_eq!(restore_reply(table, text), preview, "the box");
        (preview, map.restore_in_place(text).text)
    };
    // A member that holds no wording (no slot: not forgotten).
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

/// An identity document's alias glued to its check digit on a card's
/// line (#495) is read by its holder's wording: 760531842's check digit
/// is 2, which `IDENTITY_1`, the alias, would never validate.
#[test]
fn a_document_numbers_alias_on_a_card_is_read_by_its_wording() {
    let table = table(vec![name(
        "n",
        "IDENTITY_1",
        Category::Identity,
        &["760531842"],
    )]);
    let text = "I<RUSIDENTITY_12<<<<<<<<<<<<<<<\n8807145F3307019RUS<<<<<<<<<<<6";
    let tokens = table.name_tokens(text);
    assert_eq!(tokens, [NameToken::new(5, 15, Some("n".into()))]);
    let saved = reply(text, tokens);
    assert!(restored(&table, &saved).starts_with("I<RUS7605318422<"));
}

/// A custom alias the stored reply names stays a token through an edit
/// once its name was renamed: kept as written and as a second
/// occurrence, the table holding only the new alias.
#[test]
fn an_edit_keeps_a_custom_alias_the_table_no_longer_holds() {
    let mut client = name("c", "WITNESS", Person, &["Carl"]);
    client.custom = true;
    let table = table(vec![client]);
    let stored = reply(
        "CLIENT wrote.",
        vec![NameToken::new(0, 6, Some("c".into()))],
    );
    let edited = "CLIENT wrote again. CLIENT agrees.";
    let tokens = table.name_tokens_keeping(edited, &stored);
    assert_eq!(
        tokens,
        [
            NameToken::new(0, 6, Some("c".into())),
            NameToken::new(20, 26, Some("c".into())),
        ]
    );
    assert_eq!(
        restored(&table, &reply(edited, tokens)),
        "Carl wrote again. Carl agrees."
    );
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
    assert_eq!(
        table.name_tokens_keeping(text, &stored),
        [NameToken::new(0, 8, Some("anna".into()))]
    );
}
