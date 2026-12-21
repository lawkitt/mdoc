//! A lone word of a known name written out, where another name's custom
//! alias is spelled as that word (#1958; #1955 Further Notes), through the
//! Vault's public interface. "Anna" of "Anna Petrova" left unmarked must
//! not leave because Boris Ivanov's alias is `Anna`.
mod common;

use common::{Person, new_document, new_project, person, seed};
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::restore::RestoreMap;
use mdoc_pii::saved::{SavedApplied, SavedReview};
use mdoc_vault::{Owner, Vault};
use std::ops::Range;

/// Marked "PERSON_1"; the unmarked "Anna" is Anna Petrova's first name.
const LETTER: &str = "PERSON_1 wrote. Anna signed.";

fn custom(alias: &str, originals: &[&str]) -> Person {
    Person {
        custom: true,
        ..person(alias, originals)
    }
}

/// A Document of `owner` holding `text`, saved Ready, each of `applied`
/// marked as the first wording of the name holding that alias.
fn ready(vault: &Vault, owner: &Owner, text: &str, applied: &[(Range<usize>, &str)]) -> String {
    let project = match owner {
        Owner::Project(project) => Some(project.as_str()),
        Owner::Document(_) => None,
    };
    let id = (vault.create_document(new_document(project, "Letter", text)))
        .unwrap()
        .id;
    let owner = match owner {
        Owner::Document(_) => Owner::Document(id.clone()),
        owner => owner.clone(),
    };
    let door = vault.names(&owner).unwrap();
    let table = door.table();
    let applied = (applied.iter().enumerate())
        .map(|(at, (range, alias))| {
            let name = door.alias_holder(alias).unwrap();
            let wording = table.name(&name).unwrap().wordings[0].id.clone();
            SavedApplied {
                form_of: None,
                id: at as u64 + 1,
                range: range.clone(),
                name: NameRef { name, wording },
            }
        })
        .collect::<Vec<_>>();
    let review = SavedReview {
        next_id: applied.len() as u64 + 1,
        applied,
        ..Default::default()
    };
    (vault.update_document(&id, |d| {
        d.review = Some(review);
        d.scanned = true;
        d.set_ready(true);
    }))
    .unwrap();
    id
}

/// Every exit with its own check refuses `letter` of `project`, whose
/// text holds the lone word "Anna": Copy for AI, Share and the shelf
/// (`text_for_ai`), the connector's read, and a hand copy of "Anna
/// signed." checked against the names the Vault gives it. Every exit that
/// lets it out is named.
fn assert_anna_stays(vault: &Vault, project: &str, letter: &str, case: &str) {
    let mut leaks = Vec::new();
    let readiness = vault.readiness(letter).unwrap();
    if readiness.is_ready() {
        leaks.push(format!("readiness {readiness:?}"));
    }
    if let Ok(sent) = vault.text_for_ai(letter) {
        leaks.push(format!("Copy for AI sent {sent:?}"));
    }
    if let Ok(read) = vault.text_for_ai_in(project, letter).unwrap().checked {
        leaks.push(format!("the connector read {:?}", read.markdown));
    }
    let known = RestoreMap::from_names(vault.known_identities(letter).unwrap());
    if known.known_names("Anna signed.") == 0 {
        leaks.push("a hand copy of \"Anna signed.\" holds no known name".into());
    }
    assert!(leaks.is_empty(), "{case}:\n{}", leaks.join("\n"));
}

#[test]
fn a_lone_word_does_not_leave_as_another_names_custom_alias() {
    let anna = || person("PERSON_1", &["Anna Petrova"]);
    // Boris under a generated alias: the lone word "Anna" is held.
    let folder = common::Folder::new();
    let vault = folder.open();
    let boris = person("PERSON_2", &["Boris Ivanov"]);
    let project = new_project(&vault, "Matter", &[anna(), boris]).id;
    let letter = ready(
        &vault,
        &Owner::Project(project.clone()),
        LETTER,
        &[(0..8, "PERSON_1")],
    );
    assert_anna_stays(&vault, &project, &letter, "Boris as PERSON_2");

    // Boris under the custom alias `Anna`, nowhere in the letter: the same
    // "Anna" is still Anna Petrova's.
    let folder = common::Folder::new();
    let vault = folder.open();
    let boris = custom("Anna", &["Boris Ivanov"]);
    let project = new_project(&vault, "Matter", &[anna(), boris]).id;
    let letter = ready(
        &vault,
        &Owner::Project(project.clone()),
        LETTER,
        &[(0..8, "PERSON_1")],
    );
    assert_anna_stays(&vault, &project, &letter, "Boris as Anna");
}

#[test]
fn a_custom_alias_a_move_brings_does_not_let_a_lone_word_leave() {
    let folder = common::Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Matter", &[person("PERSON_1", &["Anna Petrova"])]).id;
    let owner = Owner::Project(project.clone());
    let letter = ready(&vault, &owner, LETTER, &[(0..8, "PERSON_1")]);
    assert_anna_stays(&vault, &project, &letter, "before the move");

    // An Unfiled memo marks Boris Ivanov under the custom alias `Anna`, and
    // moves into the Project: Boris arrives there as `Anna`.
    let memo = vault
        .create_document(new_document(None, "Memo", "Anna called."))
        .unwrap()
        .id;
    let memo_owner = Owner::Document(memo.clone());
    seed(&vault, &memo_owner, &[custom("Anna", &["Boris Ivanov"])]);
    let door = vault.names(&memo_owner).unwrap();
    let boris = door.alias_holder("Anna").unwrap();
    let wording = door.table().name(&boris).unwrap().wordings[0].id.clone();
    let applied = SavedApplied {
        form_of: None,
        id: 1,
        range: 0..4,
        name: NameRef {
            name: boris,
            wording,
        },
    };
    (vault.update_document(&memo, |d| {
        d.review = Some(SavedReview {
            next_id: 2,
            applied: vec![applied],
            ..Default::default()
        });
        d.scanned = true;
        d.set_ready(true);
    }))
    .unwrap();
    vault.move_document(&memo, Some(&project), &[]).unwrap();
    assert!(vault.names(&owner).unwrap().alias_holder("Anna").is_some());

    assert_anna_stays(&vault, &project, &letter, "after the move");
}

/// A known name written out in capitals is not replaced (#1961, Q2): the
/// whole wording and its lone word keep the letter from leaving.
#[test]
fn a_known_name_in_capitals_does_not_leave() {
    let folder = common::Folder::new();
    let vault = folder.open();
    let anna = person("PERSON_1", &["Anna Petrova"]);
    let project = new_project(&vault, "Matter", &[anna]).id;
    let owner = Owner::Project(project.clone());
    for text in [
        "PERSON_1 wrote. ANNA PETROVA signed.",
        "PERSON_1 wrote. ANNA signed.",
    ] {
        let letter = ready(&vault, &owner, text, &[(0..8, "PERSON_1")]);
        assert!(!vault.readiness(&letter).unwrap().is_ready(), "{text}");
        assert!(vault.text_for_ai(&letter).is_err(), "{text}");
    }
}
