//! A move's names, the tables and records alone
//! (docs/specs/names-moves.md).
use super::*;
use crate::{NameToken, ReplyOwner, names::Name};
use mdoc_pii::{
    Category::{self, Person},
    names::WordingNo,
    saved::{
        RestoreError,
        v3::{SavedApplied, SavedWording},
    },
};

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

/// `fresh1`, `fresh2`, …
fn fresh() -> impl FnMut() -> Result<NameId, NameError> {
    let mut given = 0;
    move || {
        given += 1;
        Ok(format!("fresh{given}"))
    }
}

/// A review whose only names are its applied occurrences.
fn review(applied: &[(std::ops::Range<usize>, NameRef)]) -> SavedReview {
    SavedReview {
        applied: (applied.iter().enumerate())
            .map(|(id, (range, name))| SavedApplied {
                id: id as u64,
                range: range.clone(),
                name: name.clone(),
            })
            .collect(),
        ..SavedReview::default()
    }
}

fn reply(id: &str, markdown: &str, tokens: Vec<NameToken>) -> Reply {
    Reply {
        id: id.into(),
        owner: ReplyOwner::Document("d".into()),
        title: "Answer".into(),
        source_app: None,
        markdown: markdown.into(),
        created: 5,
        tokens: Some(tokens),
    }
}

const TEXT: &str = "PERSON_1 signed.";

/// Anna as `a`, PERSON_1, in the source.
fn source() -> NamesTable {
    table(vec![name("a", "PERSON_1", Person, &["Anna Petrova"])])
}

fn moved(
    review: &SavedReview,
    replies: &[Reply],
    from: &NamesTable,
    to: NamesTable,
    back: Option<&Translation>,
) -> Result<Carry, Refused> {
    let carried = Carried {
        text: TEXT,
        review,
        replies,
    };
    carry(carried, from, to, back, &mut fresh())
}

/// Into an empty table, a new Project's: every name under its own id and
/// alias, the text and the replies as they were.
#[test]
fn into_an_empty_table_nothing_is_renamed() {
    let review = review(&[(0..8, at("a", 0))]);
    let replies = [reply(
        "r",
        "PERSON_1 agrees.",
        vec![NameToken::new(0, 8, Some("a".into()))],
    )];
    let carry = moved(&review, &replies, &source(), NamesTable::default(), None).unwrap();
    assert_eq!((carry.text.as_str(), carry.renumbered), (TEXT, 0));
    assert_eq!(carry.review, review);
    assert_eq!(carry.replies, [], "no reply changed");
    assert_eq!(carry.table.names, source().names);
    assert_eq!(carry.back.names, [("a".into(), "a".into())].into());
}

/// Its id forgotten where it goes, Anna arrives under a fresh id and a
/// new alias: the text, the review's positions and the reply's token
/// follow; a token of a name the source never held names no one.
#[test]
fn a_name_under_a_fresh_id_renames_its_text_and_replies() {
    let gone = name("a", "PERSON_1", Person, &[""]);
    let to = table(vec![gone]);
    let review = review(&[(0..8, at("a", 0))]);
    let tokens = vec![
        NameToken::new(0, 8, Some("a".into())),
        NameToken::new(13, 21, Some("stray".into())),
    ];
    let replies = [
        reply("r", "PERSON_1 and PERSON_9.", tokens),
        reply("s", "Nothing named.", Vec::new()),
    ];
    let carry = moved(&review, &replies, &source(), to, None).unwrap();
    let anna = carry.table.name("fresh1").unwrap();
    assert_ne!(anna.alias, "PERSON_1");
    assert_eq!(carry.text, format!("{} signed.", anna.alias));
    assert_eq!(carry.renumbered, 1);
    let end = anna.alias.len();
    assert_eq!(carry.review.applied[0].range, 0..end);
    assert_eq!(carry.review.applied[0].name, at("fresh1", 0));
    let [moved_reply] = carry.replies.as_slice() else {
        panic!("{:?}", carry.replies)
    };
    assert_eq!(moved_reply.id, "r");
    let names: Vec<_> = (moved_reply.tokens.iter().flatten())
        .map(|token| token.name.as_deref())
        .collect();
    assert_eq!(names, [Some("fresh1"), None]);
    assert_eq!(carry.back.names, [("fresh1".into(), "a".into())].into());
}

/// The destination's links win: Anna, merged there into another name,
/// shows that name's alias in the moved text.
#[test]
fn a_name_merged_where_it_goes_shows_its_groups_alias() {
    let mut anna = name("a", "PERSON_1", Person, &["Anna Petrova"]);
    anna.merged_into = Some("m".into());
    let to = table(vec![anna, name("m", "PERSON_7", Person, &["A. Petrova"])]);
    let review = review(&[(0..8, at("a", 0))]);
    let carry = moved(&review, &[], &source(), to, None).unwrap();
    assert_eq!(
        (carry.text.as_str(), carry.renumbered),
        ("PERSON_7 signed.", 1)
    );
    assert_eq!(carry.review.applied[0].name, at("a", 0));
}

/// The Undo carries `back`: the document returns to its ids and aliases,
/// and the table it left gains no name and no wording.
#[test]
fn an_undo_returns_every_name_to_its_id_and_alias() {
    let review = review(&[(0..8, at("a", 0))]);
    let replies = [reply(
        "r",
        "PERSON_1 agrees.",
        vec![NameToken::new(0, 8, Some("a".into()))],
    )];
    let to = table(vec![name("a", "PERSON_1", Person, &[""])]);
    let there = moved(&review, &replies, &source(), to, None).unwrap();
    let returned = Carried {
        text: &there.text,
        review: &there.review,
        replies: &there.replies,
    };
    let source = source();
    let back = carry(
        returned,
        &there.table,
        source.clone(),
        Some(&there.back),
        &mut fresh(),
    );
    let back = back.unwrap();
    assert_eq!((back.text.as_str(), back.review), (TEXT, review));
    assert_eq!(back.replies[0].tokens, replies[0].tokens);
    assert_eq!(back.table.names, source.names);
    assert_eq!(back.renumbered, 1);
}

/// Undone after the Project it returns to forgot Anna: she arrives
/// forgotten, under a fresh id, and no wording of hers comes back.
#[test]
fn an_undo_after_its_source_forgot_a_name_brings_no_wording() {
    let review = review(&[(0..8, at("a", 0))]);
    let replies = [reply(
        "r",
        "PERSON_1 agrees.",
        vec![NameToken::new(0, 8, Some("a".into()))],
    )];
    let there = moved(&review, &replies, &source(), NamesTable::default(), None).unwrap();
    let forgot = table(vec![name("a", "PERSON_1", Person, &[""])]);
    let returned = Carried {
        text: &there.text,
        review: &there.review,
        replies: &replies,
    };
    let back = carry(
        returned,
        &there.table,
        forgot,
        Some(&there.back),
        &mut fresh(),
    )
    .unwrap();
    let anna = back.table.name("fresh1").expect("a fresh id");
    assert!(anna.forgotten(), "{anna:?}");
    assert!(
        (back.table.names.iter()).all(|name| name.wordings.iter().all(Option::is_none)),
        "a wording came back: {:?}",
        back.table.names
    );
    assert_eq!(back.text, format!("{} signed.", anna.alias));
    assert_eq!(back.review.applied[0].name, at("fresh1", 0));
    let token = &back.replies[0].tokens.as_ref().unwrap()[0];
    assert_eq!(token.name.as_deref(), Some("fresh1"));
}

/// A closed document still shows the alias its Project renamed before it
/// forgot the name. Where it goes holds that id forgotten under the alias
/// the text shows: that name is it (Decision 60), and nothing is renamed.
#[test]
fn a_forgotten_name_is_matched_by_the_alias_its_text_shows() {
    let from = table(vec![name("a", "PERSON_3", Person, &[""])]);
    let to = table(vec![name("a", "PERSON_1", Person, &[""])]);
    let review = review(&[(0..8, at("a", 0))]);
    let carry = moved(&review, &[], &from, to.clone(), None).unwrap();
    assert_eq!(carry.table.names, to.names);
    assert_eq!((carry.text.as_str(), carry.renumbered), (TEXT, 0));
    assert_eq!(carry.review.applied[0].name, at("a", 0));
}

/// A saved review that does not fit its text, or names a name the table
/// it leaves lacks, refuses the move as it refuses to open.
#[test]
fn a_review_that_does_not_fit_refuses_the_move() {
    let past = review(&[(0..40, at("a", 0))]);
    let refused = moved(&past, &[], &source(), NamesTable::default(), None);
    assert_eq!(refused, Err(Refused::Review(RestoreError::Mismatch)));
    let ghost = review(&[(0..8, at("ghost", 0))]);
    let refused = moved(&ghost, &[], &source(), NamesTable::default(), None);
    let unknown = RestoreError::UnknownName("ghost".into());
    assert_eq!(refused, Err(Refused::Review(unknown)));
}

/// A reply-only name brings its primary wording as the reply restores it:
/// of two spellings as long in NFC, the composed one.
#[test]
fn a_reply_only_name_brings_its_composed_spelling() {
    let from = table(vec![name(
        "a",
        "PERSON_1",
        Person,
        &["Jose\u{301} García", "José García"],
    )]);
    let replies = [reply(
        "r",
        "PERSON_1 agrees.",
        vec![NameToken::new(0, 8, Some("a".into()))],
    )];
    let carry = moved(
        &SavedReview::default(),
        &replies,
        &from,
        NamesTable::default(),
        None,
    );
    let anna = carry.unwrap().table.name("a").unwrap().clone();
    assert_eq!(anna.wordings, [Some("José García".to_string())]);
}

/// X moves into a table that links it to Y: the text shows Y's alias and
/// the reply restores to Y's primary wording. Undone, both return to X,
/// and the table it left is as it was.
#[test]
fn a_move_into_a_merge_and_its_undo() {
    let review = review(&[(0..8, at("a", 0))]);
    let replies = [reply(
        "r",
        "PERSON_1 agrees.",
        vec![NameToken::new(0, 8, Some("a".into()))],
    )];
    let mut anna = name("a", "PERSON_1", Person, &["Anna Petrova"]);
    anna.merged_into = Some("m".into());
    let fuller = name("m", "PERSON_7", Person, &["Anna Petrova Ivanovna"]);
    let to = table(vec![anna, fuller]);
    let there = moved(&review, &replies, &source(), to, None).unwrap();
    assert_eq!(there.text, "PERSON_7 signed.");
    assert_eq!(there.table.primary("a"), Some(at("m", 0)));
    assert_eq!(there.replies, [], "the token still names a");

    let returned = Carried {
        text: &there.text,
        review: &there.review,
        replies: &replies,
    };
    let source = source();
    let back = carry(
        returned,
        &there.table,
        source.clone(),
        Some(&there.back),
        &mut fresh(),
    )
    .unwrap();
    assert_eq!((back.text.as_str(), &back.review), (TEXT, &review));
    assert_eq!(back.replies, []);
    assert_eq!(back.table, source);
    assert_eq!(back.table.primary("a"), Some(at("a", 0)));
}

/// A managed surname's own is a name (Decision 100): it comes with the
/// document as an assignment's name does, with no wording, and the review
/// follows it under the id it takes where it goes.
#[test]
fn a_managed_surnames_own_name_comes_without_a_wording() {
    let from = table(vec![
        name("a", "PERSON_1", Person, &["Anna Petrova"]),
        name("s", "PERSON_2", Person, &["Petrov"]),
    ]);
    let mut review = review(&[(0..8, at("a", 0))]);
    review.wordings.push(SavedWording {
        id: 1,
        name: Some(at("a", 0)),
        category: None,
        mentions: Vec::new(),
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: false,
        recognizer: None,
        mid_sentence: false,
        cues: None,
        managed: true,
        own: Some("s".into()),
        seed: None,
        automatic: false,
        every_mention: false,
        surname: true,
    });
    // `s` is forgotten where it goes: it arrives under a fresh id.
    let to = table(vec![name("s", "PERSON_7", Person, &[""])]);
    let carry = moved(&review, &[], &from, to, None).unwrap();
    assert_eq!(carry.review.wordings[0].own.as_deref(), Some("fresh1"));
    let own = carry.table.name("fresh1").expect("the own name came");
    assert_eq!(
        own.wordings,
        Vec::<Option<String>>::new(),
        "no wording came"
    );
    assert_eq!(
        carry.back.names.get("fresh1").map(String::as_str),
        Some("s")
    );
}

/// A spelling moved from `a` to `b` keeps `a` as its seed (Decision 98).
/// When `a` holds no slot with that spelling, the seed names only `a`:
/// `a` comes with the document with no wording, and none of its unrelated
/// wordings leaves the table (names-moves.md, What comes). The seed
/// follows `a` to its id where the document goes.
#[test]
fn a_seed_with_no_slot_of_its_spelling_comes_without_a_wording() {
    let from = table(vec![
        name("a", "PERSON_1", Person, &["Alice Adams"]),
        name("b", "PERSON_2", Person, &["Bob Brown", "A. Adams"]),
    ]);
    let mut review = review(&[(0..8, at("b", 1))]);
    review.wordings.push(SavedWording {
        id: 1,
        name: Some(at("b", 1)),
        category: None,
        mentions: Vec::new(),
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: false,
        recognizer: None,
        mid_sentence: false,
        cues: None,
        managed: false,
        own: None,
        // The converter and the live saver fall back to slot 0.
        seed: Some(at("a", 0)),
        automatic: false,
        every_mention: false,
        surname: false,
    });
    let to = table(vec![name("a", "PERSON_7", Person, &[""])]);
    let carry = moved(&review, &[], &from, to, None).unwrap();
    let seed = carry.review.wordings[0]
        .seed
        .clone()
        .expect("its seed stays");
    assert_eq!(seed.name, "fresh1", "the seed follows its name");
    let comes = carry.table.name("fresh1").expect("the seed's name came");
    assert_eq!(
        comes.wordings,
        Vec::<Option<String>>::new(),
        "no wording came"
    );
    let wordings: Vec<&str> = (carry.table.names.iter())
        .flat_map(|name| name.wordings.iter().flatten())
        .map(String::as_str)
        .collect();
    assert!(!wordings.contains(&"Alice Adams"), "{wordings:?}");
    assert!(wordings.contains(&"A. Adams"), "{wordings:?}");
    // It reopens where it went, the seed its only reference to `fresh1`,
    // and saves the same.
    let door = MemoryNames::of(carry.table.clone());
    let reopened = Review::restore_names(carry.review.clone(), &carry.text, door, 0)
        .expect("it reopens where it went");
    let again = reopened.save_names(&carry.text).unwrap();
    assert_eq!(again.wordings, carry.review.wordings);
}

/// A seed whose slot holds its spelling comes with that wording.
#[test]
fn a_seed_holding_its_spelling_comes_with_it() {
    let from = table(vec![
        name("a", "PERSON_1", Person, &["Alice Adams", "A. Adams"]),
        name("b", "PERSON_2", Person, &["Bob Brown", "A. Adams"]),
    ]);
    let mut review = review(&[(0..8, at("b", 1))]);
    review.wordings.push(SavedWording {
        id: 1,
        name: Some(at("b", 1)),
        category: None,
        mentions: std::iter::once(0..8).collect(),
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: false,
        recognizer: None,
        mid_sentence: false,
        cues: None,
        managed: false,
        own: None,
        seed: Some(at("a", 1)),
        automatic: false,
        every_mention: false,
        surname: false,
    });
    let carry = moved(&review, &[], &from, NamesTable::default(), None).unwrap();
    let seed = carry.review.wordings[0]
        .seed
        .clone()
        .expect("its seed stays");
    let comes = carry.table.name(&seed.name).expect("the seed's name came");
    let spelling = comes.wordings.get(seed.wording as usize).cloned().flatten();
    assert_eq!(spelling.as_deref(), Some("A. Adams"));
    assert!(!comes.wordings.iter().flatten().any(|w| w == "Alice Adams"));
}

/// #1589 lane 1, finding 2: Decision 60 compares the alias the text
/// shows, never the source's current one. The text shows PERSON_1, the
/// source renamed the name WITNESS before forgetting it, and where it goes
/// holds that id forgotten as WITNESS: it arrives under a fresh id with
/// the text's alias, and the forgotten WITNESS stays.
#[test]
fn a_forgotten_name_renamed_since_the_text_is_not_reused() {
    let mut witness = name("a", "WITNESS", Person, &[""]);
    witness.custom = true;
    let from = table(vec![witness.clone()]);
    let to = table(vec![witness.clone()]);
    let review = review(&[(0..8, at("a", 0))]);
    let carry = moved(&review, &[], &from, to, None).unwrap();
    let id = &carry.review.applied[0].name.name;
    assert_ne!(id, "a");
    let arrived = carry.table.name(id).unwrap();
    assert_eq!(
        (arrived.alias.as_str(), arrived.custom),
        ("PERSON_1", false)
    );
    assert_eq!(carry.table.name("a"), Some(&witness));
    assert_eq!(carry.text, TEXT);
}
