//! A move's names, the tables and records alone
//! (docs/specs/names-moves.md).
use super::*;
use crate::{
    NameToken, ReplyOwner,
    names::{Name, Wording},
};
use mdoc_pii::{
    Category::{self, Person},
    saved::{SavedApplied, SavedWording},
};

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
        tokens,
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
        handoffs: &[],
        project: None,
    };
    carry(carried, from, to, back, &mut fresh())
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
        handoffs: &[],
        project: None,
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
    assert!(anna.forgotten, "{anna:?}");
    assert!(
        (back.table.names.iter()).all(|name| name.wordings.is_empty()),
        "a wording came back: {:?}",
        back.table.names
    );
    assert_eq!(back.text, format!("{} signed.", anna.alias));
    assert_eq!(back.review.applied[0].name, at("fresh1", 0));
    let token = &back.replies[0].tokens[0];
    assert_eq!(token.name.as_deref(), Some("fresh1"));
}

/// A spelling moved from `a` to `b` keeps `a` as its seed (Decision 98).
/// When `a` does not hold that spelling, the seed names only `a`:
/// `a` comes with the document with no wording, and none of its unrelated
/// wordings leaves the table (names-moves.md, What comes). The seed
/// follows `a` to its id where the document goes.
#[test]
fn a_seed_that_lacks_its_spelling_comes_without_a_wording() {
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
        // As a save writes a seed whose name lacks the spelling.
        seed: Some(NameRef {
            name: "a".into(),
            wording: String::new(),
        }),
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
    assert!(comes.wordings.is_empty(), "no wording came");
    let wordings: Vec<&str> = (carry.table.names.iter())
        .flat_map(|name| name.texts().map(|(_, text)| text))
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
