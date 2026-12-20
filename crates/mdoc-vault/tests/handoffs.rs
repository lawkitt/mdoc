//! What a Document handed out to AI (#1776), through the Vault's public
//! interface: across a move and a restart, the name an alias meant when it
//! left stays apart from the name the destination gives that alias; Forget
//! and deletion leave nothing to restore.
mod common;

use common::{Folder, Person, new_document, new_project, person, seed};
use mdoc_pii::Review;
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::saved::{SavedApplied, SavedReview};
use mdoc_vault::{NewReply, Owner, ProjectDocuments, ReplyOwner, Vault, VaultError};
use std::ops::Range;

/// A Ready Document of `project` holding `text`, each of `applied`
/// replaced as that name's first wording.
fn ready(vault: &Vault, project: &str, text: &str, applied: &[(Range<usize>, &str)]) -> String {
    let new = new_document(Some(project), "Letter", text);
    let id = vault.create_document(new).unwrap().id;
    let table = vault
        .names(&Owner::Project(project.into()))
        .unwrap()
        .table();
    let applied = (applied.iter().enumerate())
        .map(|(at, (range, name))| SavedApplied {
            id: at as u64 + 1,
            range: range.clone(),
            name: NameRef {
                name: name.to_string(),
                wording: (table.name(name).unwrap().texts())
                    .next()
                    .map(|(id, _)| id.clone())
                    .unwrap(),
            },
        })
        .collect::<Vec<_>>();
    let review = SavedReview {
        next_id: applied.len() as u64 + 1,
        applied,
        ..Default::default()
    };
    set_ready(vault, &id, Some(review));
    id
}

/// Saved Ready, scanned, with `review` when given.
fn set_ready(vault: &Vault, id: &str, review: Option<SavedReview>) {
    vault
        .update_document(id, |d| {
            if let Some(review) = review {
                d.review = Some(review);
            }
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
}

/// The id of the name holding `alias` in `owner`'s table.
fn holder(vault: &Vault, owner: &Owner, alias: &str) -> String {
    vault.names(owner).unwrap().alias_holder(alias).unwrap()
}

/// A Ready "PERSON_1 signed." in a Project where Anna Petrova is
/// `PERSON_1`; the Document's id, the Project's and Anna's.
fn letter(vault: &Vault) -> (String, String, String) {
    let project = new_project(vault, "Petrova", &[person("PERSON_1", &["Anna Petrova"])]).id;
    let anna = holder(vault, &Owner::Project(project.clone()), "PERSON_1");
    let letter = ready(vault, &project, "PERSON_1 signed.", &[(0..8, &anna)]);
    (letter, project, anna)
}

/// The id `alias` read when Document `id` handed it out, as it reads now.
fn handed(vault: &Vault, id: &str, alias: &str) -> Option<String> {
    let handoffs = vault.handoffs(id).unwrap();
    let mut read = (handoffs.iter().flat_map(|handoff| &handoff.aliases))
        .filter(|handed| handed.alias == alias)
        .map(|handed| handed.name.clone());
    let first = read.next().expect("handed out");
    assert!(read.all(|other| other == first), "one name per alias");
    first
}

/// Name `id` of `owner`'s table by its first wording.
fn first(vault: &Vault, owner: &Owner, id: &str) -> NameRef {
    let name = vault.names(owner).unwrap().name(id).unwrap();
    NameRef {
        name: name.id,
        wording: name.wordings[0].0.clone(),
    }
}

/// The wording `id` restores to in `owner`'s table; `None`: nothing.
fn restores(vault: &Vault, owner: &Owner, id: &str) -> Option<String> {
    let table = vault.names(owner).unwrap().table();
    let primary = table.primary(id)?;
    let name = table.name(&primary.name)?;
    name.text(&primary.wording).map(str::to_string)
}

/// #1774 Q1: after a move into a Project where Bob Hart is `PERSON_1`, and
/// a restart, the `PERSON_1` the letter handed out is still Anna, never
/// the destination's Bob.
#[test]
fn a_handed_out_alias_keeps_its_name_across_a_move_and_a_restart() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, from, _) = letter(&vault);
    let sent = vault.hand_out(&letter).unwrap();
    assert!(sent.ends_with("PERSON_1 signed."));
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    drop(vault);

    let vault = folder.open();
    let there = Owner::Project(to);
    let bob = vault
        .names(&there)
        .unwrap()
        .alias_holder("PERSON_1")
        .unwrap();
    let anna = handed(&vault, &letter, "PERSON_1").expect("Anna came with the letter");
    assert_ne!(anna, bob);
    assert_eq!(
        restores(&vault, &there, &anna).as_deref(),
        Some("Anna Petrova")
    );
    assert_eq!(restores(&vault, &there, &bob).as_deref(), Some("Bob Hart"));
    let handoffs = vault.handoffs(&letter).unwrap();
    assert_eq!(handoffs[0].project.as_deref(), Some(from.as_str()));
}

/// A name only a handoff still uses (the letter no longer mentions Anna)
/// comes with the move, so a late reply to the text sent still restores.
#[test]
fn a_name_only_a_handoff_uses_comes_with_a_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    vault
        .update_document(&letter, |d| {
            d.markdown = "Signed.".into();
            d.review = None;
        })
        .unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let anna = handed(&vault, &letter, "PERSON_1").expect("Anna came with the handoff");
    assert_eq!(
        restores(&vault, &Owner::Project(to), &anna).as_deref(),
        Some("Anna Petrova")
    );
}

/// Forget where the letter is now: its handed-out alias restores nothing
/// from that moment, and it never falls to the alias's holder there.
#[test]
fn forget_stops_a_handed_out_alias_restoring_at_once() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    let there = Owner::Project(to);
    let anna = handed(&vault, &letter, "PERSON_1").unwrap();

    vault.names(&there).unwrap().forget(&anna).unwrap();
    assert_eq!(handed(&vault, &letter, "PERSON_1"), Some(anna.clone()));
    assert_eq!(restores(&vault, &there, &anna), None);
}

/// Forgotten before a move, a name only a handoff uses does not come: no
/// id, no wording of it reaches the destination, and a reply with its
/// alias restores no one there.
#[test]
fn a_name_forgotten_before_a_move_does_not_come_for_a_handoff() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, from, anna) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    vault
        .update_document(&letter, |d| {
            d.markdown = "Signed.".into();
            d.review = None;
        })
        .unwrap();
    let source = Owner::Project(from);
    vault.names(&source).unwrap().forget(&anna).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let table = vault.names(&Owner::Project(to)).unwrap().table();
    assert!(table.name(&anna).is_none(), "she does not go");
    let late = vault
        .save_reply(NewReply {
            owner: ReplyOwner::Document(letter),
            title: "Late".into(),
            source_app: None,
            markdown: "PERSON_1 agrees.".into(),
        })
        .unwrap();
    let late = vault.restore_reply(&late.id).unwrap().text;
    assert_eq!(late, "PERSON_1 agrees.", "nor is she Bob there");
}

/// Deleting the Document deletes what it handed out: no file of it stays.
#[test]
fn deleting_a_document_deletes_its_handoffs() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    assert_eq!(vault.handoffs(&letter).unwrap().len(), 1);

    vault.delete_document(&letter).unwrap();
    assert!(matches!(
        vault.handoffs(&letter),
        Err(VaultError::NotFound { .. })
    ));
    assert!(
        folder
            .files()
            .keys()
            .all(|path| !path.starts_with(folder.root.join("docs"))
                || !path.to_string_lossy().contains(&letter))
    );
}

/// Codex on #1796, P1: an applied `PERSON_1` decides what it names, even
/// where a longer custom alias (`PERSON_1-staff`, Boris's) runs over it or
/// underscores hug it; Boris's wording never comes with a move.
#[test]
fn a_replaced_occurrence_records_its_own_name_whatever_surrounds_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let staff = Person {
        custom: true,
        ..person("PERSON_1-staff", &["Boris Ivanov"])
    };
    let from = new_project(
        &vault,
        "Petrova",
        &[person("PERSON_1", &["Anna Petrova"]), staff],
    )
    .id;
    let anna = holder(&vault, &Owner::Project(from.clone()), "PERSON_1");
    let text = "PERSON_1-staff wrote; _PERSON_1_ signed.";
    let at = text.rfind("PERSON_1_").unwrap();
    let letter = ready(&vault, &from, text, &[(0..8, &anna), (at..at + 8, &anna)]);
    vault.hand_out(&letter).unwrap();
    let handoffs = vault.handoffs(&letter).unwrap();
    assert!(
        handoffs[0]
            .aliases
            .iter()
            .all(|handed| handed.alias == "PERSON_1")
    );

    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    let there = Owner::Project(to);
    let moved = handed(&vault, &letter, "PERSON_1").unwrap();
    assert_eq!(
        restores(&vault, &there, &moved).as_deref(),
        Some("Anna Petrova")
    );
    let table = vault.names(&there).unwrap().table();
    assert!((table.names.iter()).all(|name| name.holding("Boris Ivanov").is_none()));
}

/// Codex on #1796, P3: `PERSON_1` handed out for Anna before a move and for
/// Bob after it stay two handoffs, each with its own name and Project,
/// across a restart.
#[test]
fn two_handoffs_of_one_alias_keep_their_own_names_and_projects() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Bob Hart"]),
    ];
    let from = new_project(&vault, "Petrova", &people).id;
    let source = Owner::Project(from.clone());
    let (anna, bob) = (
        holder(&vault, &source, "PERSON_1"),
        holder(&vault, &source, "PERSON_2"),
    );
    let text = "PERSON_1 met PERSON_2.";
    let letter = ready(&vault, &from, text, &[(0..8, &anna), (13..21, &bob)]);
    vault.hand_out(&letter).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    set_ready(&vault, &letter, None);
    let sent = vault.hand_out(&letter).unwrap();
    drop(vault);

    let vault = folder.open();
    let there = Owner::Project(to.clone());
    let handoffs = vault.handoffs(&letter).unwrap();
    let handoffs: Vec<_> = handoffs.into_iter().filter(|h| !h.moved).collect();
    assert_eq!(handoffs.len(), 2);
    assert_eq!(handoffs[0].project.as_deref(), Some(from.as_str()));
    assert_eq!(handoffs[1].project.as_deref(), Some(to.as_str()));
    let read = |at: usize| {
        let handoff = &handoffs[at];
        let handed = handoff
            .aliases
            .iter()
            .find(|handed| handed.alias == "PERSON_1");
        handed.and_then(|handed| handed.name.clone()).unwrap()
    };
    assert!(sent.ends_with("PERSON_1."), "Bob is PERSON_1 there: {sent}");
    assert_eq!(
        restores(&vault, &there, &read(0)).as_deref(),
        Some("Anna Petrova")
    );
    assert_eq!(
        restores(&vault, &there, &read(1)).as_deref(),
        Some("Bob Hart")
    );
}

/// A reply to "PERSON_1 signed.", saved from Document `id` now, restored.
fn reply_restores(vault: &Vault, id: &str) -> String {
    let from = mdoc_vault::SharedFrom::Document(id.into());
    let reply = vault
        .save_shared_reply(&from, "Reply".into(), None, "PERSON_1 agreed.".into())
        .unwrap();
    vault.restore_reply(&reply.id).unwrap().text
}

/// #1781: text nobody recorded (copied before #1776, or as Markdown) that
/// says `PERSON_1` for Anna, replied to after the letter moved into a
/// Project where Bob Hart is `PERSON_1`, restores no one, never Bob;
/// across a restart too.
#[test]
fn an_unrecorded_alias_a_move_gave_another_name_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    drop(vault);

    let vault = folder.open();
    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
    assert!(restored.contains("PERSON_1"), "{restored}");
}

/// The move's Undo gives Anna `PERSON_1` again: a reply to that text
/// restores her.
#[test]
fn an_unrecorded_alias_restores_again_once_its_move_is_undone() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    let moved = vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();

    assert_eq!(reply_restores(&vault, &letter), "Anna Petrova agreed.");
}

/// Codex on #1799, P2 7: a recorded Copy for AI says `PERSON_1` was Anna,
/// so after the move into Bob's `PERSON_1` Project a late reply restores
/// her; the move's own entry speaks only for text nobody recorded.
#[test]
fn a_recorded_copy_still_restores_after_a_colliding_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    assert_eq!(reply_restores(&vault, &letter), "Anna Petrova agreed.");
}

/// Codex on #1799, P1 2: a loose spelling of the collided alias restores
/// no one either, never Bob.
#[test]
fn a_loose_spelling_of_a_collided_alias_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let from = mdoc_vault::SharedFrom::Document(letter.clone());
    for text in ["PERSON-1 agreed.", "person 1 agreed."] {
        let reply = vault
            .save_shared_reply(&from, "Reply".into(), None, text.into())
            .unwrap();
        let restored = vault.restore_reply(&reply.id).unwrap().text;
        assert!(!restored.contains("Bob Hart"), "{restored}");
    }
}

/// Codex on #1799, P1 4: Anna forgotten before the move still leaves her
/// `PERSON_1` naming no one where Bob holds it.
#[test]
fn a_forgotten_names_collided_alias_restores_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, from, anna) = letter(&vault);
    vault
        .names(&Owner::Project(from))
        .unwrap()
        .forget(&anna)
        .unwrap();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
}

/// Codex on #1799, P1 6: two Projects handed out `PERSON_1`; a reply with
/// it inflected (`PERSON_1у`) ties them, never picks one.
#[test]
fn an_inflected_alias_two_places_handed_out_ties_them() {
    let folder = Folder::new();
    let vault = folder.open();
    let (first, _, _) = letter(&vault);
    let (second, _, _) = letter(&vault);
    vault.hand_out(&first).unwrap();
    vault.hand_out(&second).unwrap();

    let places = vault.reply_places("PERSON_1у согласна.").unwrap();
    assert_eq!(places.len(), 2, "{places:?}");
}

/// Codex on #1799, P1 1: a proposal the Project made, still pending when
/// the move is undone, goes with its wording: the document opens again,
/// and so moves again.
#[test]
fn an_undone_move_leaves_a_review_that_opens() {
    use mdoc_pii::saved::{SavedMention, SavedWording};
    let folder = Folder::new();
    let vault = folder.open();
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    let bob = holder(&vault, &Owner::Project(to.clone()), "PERSON_1");
    let text = "Bob Hart signed.";
    let letter = vault
        .create_document(new_document(None, "Letter", text))
        .unwrap()
        .id;
    let moved = vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    // The Project's names propose Bob, undetected, still pending.
    let proposed = SavedWording {
        id: 1,
        name: Some(first(&vault, &Owner::Project(to.clone()), &bob)),
        category: Some(mdoc_pii::Category::Person),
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
        seed: None,
        automatic: false,
        every_mention: false,
        surname: false,
    };
    let review = SavedReview {
        wordings: vec![proposed],
        pending: vec![SavedMention {
            id: 2,
            wording: 1,
            range: 0..8,
        }],
        next_id: 3,
        ..Default::default()
    };
    (vault.update_document(&letter, |d| d.review = Some(review))).unwrap();
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();

    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
}

/// #1820, seed 1001001: a scanned letter whose finds the Project's names
/// named, still pending when the move is undone, opens with them still to
/// decide: nothing counts it Ready, so Copy for AI sends no name it found.
#[test]
fn an_undone_move_keeps_the_finds_the_project_named() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, stored) = undone_pending_find(&vault, |_, _| ());

    // It opens with Bob Hart still to decide, so nothing counts it Ready.
    let names = vault.names(&Owner::Document(letter.clone())).unwrap();
    let review = Review::restore_names(stored.review.unwrap(), &stored.markdown, names, 0).unwrap();
    let found: Vec<&str> = (review.candidates().iter())
        .map(|candidate| &stored.markdown[candidate.range.clone()])
        .collect();
    assert_eq!(found, ["Bob Hart"]);
}

/// #1820, Codex on #1823, P1: a find whose wording Adjust Words narrowed
/// in the Project since is not proposed wider than the name now reads;
/// the next open scans again, as it would have in the Project.
#[test]
fn an_undone_move_scans_again_for_a_find_narrowed_since() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, stored) = undone_pending_find(&vault, |names, bob| {
        names.correct_wording(bob, "Bob Hart", "Bob").unwrap();
    });
    assert!(!stored.scanned);
}

/// "Bob Hart signed.", scanned in Project Hart, where Bob Hart (or Bob) is
/// PERSON_1, with the find still pending; `between` acts on the Project's
/// names before the move is undone. The letter's id and record.
fn undone_pending_find(
    vault: &Vault,
    between: impl FnOnce(&mdoc_vault::VaultNames, &str),
) -> (String, mdoc_vault::Document) {
    use mdoc_pii::saved::{SavedMention, SavedWording};
    let to = new_project(vault, "Hart", &[person("PERSON_1", &["Bob Hart", "Bob"])]).id;
    let bob = holder(vault, &Owner::Project(to.clone()), "PERSON_1");
    let letter = vault
        .create_document(new_document(None, "Letter", "Bob Hart signed."))
        .unwrap()
        .id;
    let moved = vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    let proposed = SavedWording {
        id: 1,
        name: Some(first(vault, &Owner::Project(to.clone()), &bob)),
        category: Some(mdoc_pii::Category::Person),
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
        seed: None,
        automatic: false,
        every_mention: false,
        surname: false,
    };
    let review = SavedReview {
        wordings: vec![proposed],
        pending: vec![SavedMention {
            id: 2,
            wording: 1,
            range: 0..8,
        }],
        next_id: 3,
        ..Default::default()
    };
    (vault.update_document(&letter, |d| {
        d.review = Some(review);
        d.scanned = true;
    }))
    .unwrap();
    between(&vault.names(&Owner::Project(to)).unwrap(), &bob);
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();
    let stored = vault.document(&letter).unwrap();
    (letter, stored)
}

/// Codex on #1799, P1 3: a reply's stored binding of `PERSON_1` to Anna
/// stands where it is written after its Unfiled document joins a Project
/// whose handoffs carried Boris's longer `PERSON_1-staff`: an edit keeps
/// Anna (#1527 Decision 59).
#[test]
fn a_stored_binding_stands_before_a_longer_handed_out_alias() {
    let folder = Folder::new();
    let vault = folder.open();
    let to = new_project(
        &vault,
        "Ivanov",
        &[person("PERSON_1-staff", &["Boris Ivanov"])],
    )
    .id;
    let boris = holder(&vault, &Owner::Project(to.clone()), "PERSON_1-staff");
    let memo = ready(&vault, &to, "PERSON_1-staff wrote.", &[(0..14, &boris)]);
    vault.hand_out(&memo).unwrap();

    let letter = vault
        .create_document(new_document(None, "Letter", "PERSON_1 signed."))
        .unwrap()
        .id;
    let own = Owner::Document(letter.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Anna Petrova"])]);
    let from = mdoc_vault::SharedFrom::Document(letter.clone());
    let reply = vault
        .save_shared_reply(&from, "Reply".into(), None, "PERSON_1-staff met.".into())
        .unwrap();
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let edited = vault
        .update_shared_reply(
            &reply.id,
            &from,
            "Reply".into(),
            "PERSON_1-staff met again.".into(),
        )
        .unwrap();
    let restored = vault.restore_reply(&edited.id).unwrap().text;
    assert!(restored.starts_with("Anna Petrova"), "{restored}");
}

/// Independent read of d30f68f0, P1: another member's recorded copy of
/// Bob's `PERSON_1` does not silence the letter's own move entry: they
/// disagree, so a reply from the letter restores no one, never Bob.
#[test]
fn another_members_copy_does_not_silence_a_move_entry() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    let to = new_project(&vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    let bob = holder(&vault, &Owner::Project(to.clone()), "PERSON_1");
    let memo = ready(&vault, &to, "PERSON_1 wrote.", &[(0..8, &bob)]);
    vault.hand_out(&memo).unwrap();
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();

    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
}

/// The letter moved into Bob Hart's `PERSON_1` Project, then copied for
/// AI with a line where Bob is `PERSON_1`: a copy made after the move
/// gives the collided alias to Bob. The letter's id and Bob's.
fn recopied_after_a_colliding_move(vault: &Vault) -> (String, String) {
    let (letter, _, _) = letter(vault);
    let to = new_project(vault, "Hart", &[person("PERSON_1", &["Bob Hart"])]).id;
    vault
        .move_document(&letter, Some(&to), &[])
        .unwrap()
        .done()
        .unwrap();
    let owner = Owner::Project(to);
    let bob = holder(vault, &owner, "PERSON_1");
    let named = first(vault, &owner, &bob);
    let markdown = vault.document(&letter).unwrap().markdown;
    let witnessed = markdown.trim_end().to_string() + " PERSON_1 witnessed.";
    let at = witnessed.len() - "PERSON_1 witnessed.".len();
    vault
        .update_document(&letter, |d| {
            d.markdown = witnessed.clone();
            let review = d.review.as_mut().unwrap();
            review.applied.push(SavedApplied {
                id: review.next_id,
                range: at..at + 8,
                name: named.clone(),
            });
            review.next_id += 1;
        })
        .unwrap();
    set_ready(vault, &letter, None);
    vault.hand_out(&letter).unwrap();
    (letter, bob)
}

/// #1809: text from before a copy made after a colliding move, saying
/// `PERSON_1` for Anna, never restores the Bob that copy gave the alias:
/// the move's entry and the later copy disagree, so it names no one.
#[test]
fn a_copy_after_a_colliding_move_does_not_name_older_text() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _) = recopied_after_a_colliding_move(&vault);

    let restored = reply_restores(&vault, &letter);
    assert_eq!(restored, "PERSON_1 agreed.");
}

/// #1809's cost: a reply to that later copy reads its `PERSON_1` as no
/// one too, and Who is names it.
#[test]
fn a_reply_to_a_copy_after_a_colliding_move_is_named_by_who_is() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, bob) = recopied_after_a_colliding_move(&vault);
    let from = mdoc_vault::SharedFrom::Document(letter);
    let reply = (vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 agreed.".into()))
        .unwrap()
        .id;

    vault.assign_reply_alias(&reply, "PERSON_1", &bob).unwrap();

    assert_eq!(
        vault.restore_reply(&reply).unwrap().text,
        "Bob Hart agreed."
    );
}

/// A Project where Carl Berg is `PERSON_1`, Dan Ross `PERSON_2` and Anna
/// Petrova the custom `PERSON-1`, with a document handing out `text`, each
/// of those aliases it holds replaced; the Project's id and Anna's and
/// Carl's.
fn berg(vault: &Vault, text: &str) -> (String, String, String) {
    let anna = Person {
        custom: true,
        ..person("PERSON-1", &["Anna Petrova"])
    };
    let names = [
        person("PERSON_1", &["Carl Berg"]),
        person("PERSON_2", &["Dan Ross"]),
        anna,
    ];
    let project = new_project(vault, "Berg", &names).id;
    let owner = Owner::Project(project.clone());
    let mut applied: Vec<_> = ["PERSON_1", "PERSON_2", "PERSON-1"]
        .into_iter()
        .filter_map(|alias| {
            let at = text.find(alias)?;
            Some((at..at + alias.len(), holder(vault, &owner, alias)))
        })
        .collect();
    applied.sort_by_key(|(range, _)| range.start);
    let applied: Vec<_> = (applied.iter())
        .map(|(r, id)| (r.clone(), id.as_str()))
        .collect();
    let memo = ready(vault, &project, text, &applied);
    vault.hand_out(&memo).unwrap();
    let anna = holder(vault, &owner, "PERSON-1");
    let carl = holder(vault, &owner, "PERSON_1");
    (project, anna, carl)
}

fn berg_reply(vault: &Vault, project: &str, markdown: &str) -> String {
    let from = mdoc_vault::SharedFrom::Project(project.into());
    (vault.save_shared_reply(&from, "Reply".into(), None, markdown.into()))
        .unwrap()
        .id
}

/// #1810: `PERSON-1` is Anna's custom alias, which no copy carried, and
/// the spelling of the `PERSON_1` a copy carried for Carl: two readings,
/// so it names no one until Who is names either.
#[test]
fn a_custom_alias_like_a_generated_one_handed_out_for_another_names_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = berg(&vault, "PERSON_1 met PERSON_2.");
    let reply = berg_reply(&vault, &project, "PERSON-1 wrote to PERSON_2.");

    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "PERSON-1 wrote to Dan Ross.");
    let offered: Vec<_> = (vault.reply_choices(&reply, "PERSON-1").unwrap().into_iter())
        .map(|choice| choice.wording)
        .collect();
    assert!(offered.iter().any(|w| w == "Anna Petrova"), "{offered:?}");
    assert!(offered.iter().any(|w| w == "Carl Berg"), "{offered:?}");
    vault.assign_reply_alias(&reply, "PERSON-1", &anna).unwrap();
    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "Anna Petrova wrote to Dan Ross.");
}

/// A custom alias whose generated spelling no copy carried still names
/// its holder.
#[test]
fn a_custom_alias_no_copy_contradicts_names_its_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _, _) = berg(&vault, "Then PERSON_2 left.");
    let reply = berg_reply(&vault, &project, "PERSON-1 wrote to PERSON_2.");

    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "Anna Petrova wrote to Dan Ross.");
}

/// Codex on #1814, P1 1: Project X handed out Anna's custom `PERSON-1`;
/// Project Y its own custom `PERSON-1` for Boris and `PERSON_1` for Carl.
/// In Y a reply's `PERSON-1` is that custom alias, not `PERSON_1`: each
/// counts it once, a tie, never Y alone.
#[test]
fn a_custom_alias_two_places_handed_out_ties_them() {
    let folder = Folder::new();
    let vault = folder.open();
    let custom = |wording: &str| Person {
        custom: true,
        ..person("PERSON-1", &[wording])
    };
    let x = new_project(&vault, "X", &[custom("Anna Petrova")]).id;
    let anna = holder(&vault, &Owner::Project(x.clone()), "PERSON-1");
    vault
        .hand_out(&ready(&vault, &x, "PERSON-1 signed.", &[(0..8, &anna)]))
        .unwrap();
    let names = [person("PERSON_1", &["Carl Berg"]), custom("Boris Ivanov")];
    let y = new_project(&vault, "Y", &names).id;
    let owner = Owner::Project(y.clone());
    let (carl, boris) = (
        holder(&vault, &owner, "PERSON_1"),
        holder(&vault, &owner, "PERSON-1"),
    );
    let memo = ready(
        &vault,
        &y,
        "PERSON-1 met PERSON_1.",
        &[(0..8, &boris), (13..21, &carl)],
    );
    vault.hand_out(&memo).unwrap();

    let places = vault.reply_places("PERSON-1 agreed.").unwrap();
    assert_eq!(places.len(), 2, "{places:?}");
}

/// Codex on #1814, P1 2: after the reply above was saved, another copy
/// hands out Anna's own `PERSON-1`. Carl's `PERSON_1` still stands, so
/// the older text, edited or pasted again, still names no one.
#[test]
fn a_later_copy_of_the_custom_alias_leaves_older_text_unresolved() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = berg(&vault, "PERSON_1 met PERSON_2.");
    let reply = berg_reply(&vault, &project, "PERSON-1 wrote to PERSON_2.");
    let signed = ready(&vault, &project, "PERSON-1 signed.", &[(0..8, &anna)]);
    vault.hand_out(&signed).unwrap();

    let from = mdoc_vault::SharedFrom::Project(project.clone());
    let edited = "PERSON-1 wrote to PERSON_2!".to_string();
    (vault.update_shared_reply(&reply, &from, "Reply".into(), edited)).unwrap();
    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "PERSON-1 wrote to Dan Ross!", "edited");
    let pasted = berg_reply(&vault, &project, "PERSON-1 wrote to PERSON_2.");
    let restored = vault.restore_reply(&pasted).unwrap().text;
    assert_eq!(restored, "PERSON-1 wrote to Dan Ross.", "pasted again");
}

/// #1810's cost: a copy carrying both Anna's `PERSON-1` and Carl's
/// `PERSON_1` leaves a reply's `PERSON-1` to Who is.
#[test]
fn a_copy_of_a_custom_alias_and_its_generated_spelling_leaves_it_to_who_is() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, anna, _) = berg(&vault, "PERSON-1 met PERSON_1.");
    let reply = berg_reply(&vault, &project, "PERSON-1 agreed.");

    assert_eq!(
        vault.restore_reply(&reply).unwrap().text,
        "PERSON-1 agreed."
    );
    vault.assign_reply_alias(&reply, "PERSON-1", &anna).unwrap();
    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "Anna Petrova agreed.");
}

/// Codex on #1814's delta, P1: Anna handed out `PERSON_1`, then was
/// renamed `PERSON-1`; Boris's letter, which handed out its own custom
/// `PERSON-1`, moved in. A reply's `PERSON-1` is Boris's copy or Anna's
/// spelled loosely: no one, never Boris.
#[test]
fn a_custom_alias_whose_copies_disagree_with_its_spelling_names_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project, anna) = letter(&vault);
    vault.hand_out(&letter).unwrap();
    let owner = Owner::Project(project.clone());
    (vault.names(&owner).unwrap().rename(&anna, "PERSON-1")).unwrap();
    let boris = Person {
        custom: true,
        ..person("PERSON-1", &["Boris Ivanov"])
    };
    let hart = new_project(&vault, "Ivanov", &[boris]).id;
    let boris = holder(&vault, &Owner::Project(hart.clone()), "PERSON-1");
    let note = ready(&vault, &hart, "PERSON-1 wrote.", &[(0..8, &boris)]);
    vault.hand_out(&note).unwrap();
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let reply = berg_reply(&vault, &project, "PERSON-1 agreed.");
    assert_eq!(
        vault.restore_reply(&reply).unwrap().text,
        "PERSON-1 agreed."
    );
}

/// Codex on #1814's delta, P2: `PERSON__1` is no spelling of `PERSON_1`
/// the matcher reads, so Carl's `PERSON_1` beside it leaves Anna's
/// custom `PERSON__1` hers.
#[test]
fn a_custom_alias_no_generated_spelling_reads_names_its_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let anna = Person {
        custom: true,
        ..person("PERSON__1", &["Anna Petrova"])
    };
    let project = new_project(&vault, "Berg", &[person("PERSON_1", &["Carl Berg"]), anna]).id;
    let owner = Owner::Project(project.clone());
    let (carl, anna) = (
        holder(&vault, &owner, "PERSON_1"),
        holder(&vault, &owner, "PERSON__1"),
    );
    let memo = ready(
        &vault,
        &project,
        "PERSON__1 met PERSON_1.",
        &[(0..9, &anna), (14..22, &carl)],
    );
    vault.hand_out(&memo).unwrap();

    let reply = berg_reply(&vault, &project, "PERSON__1 agreed.");
    assert_eq!(
        vault.restore_reply(&reply).unwrap().text,
        "Anna Petrova agreed."
    );
}

/// An Unfiled document "PERSON_1 wrote." whose own `PERSON_1` is Nina
/// Bell, Ready and handed out to AI there.
fn unfiled_copied(vault: &Vault) -> String {
    let id = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(id.clone());
    common::seed(vault, &own, &[person("PERSON_1", &["Nina Bell"])]);
    let applied = SavedApplied {
        id: 1,
        range: 0..8,
        name: first(vault, &own, &holder(vault, &own, "PERSON_1")),
    };
    let review = SavedReview {
        next_id: 2,
        applied: vec![applied],
        ..Default::default()
    };
    set_ready(vault, &id, Some(review));
    vault.hand_out(&id).unwrap();
    id
}

fn restores_from(vault: &Vault, from: mdoc_vault::SharedFrom, markdown: &str) -> String {
    let reply = vault.save_shared_reply(&from, "Reply".into(), None, markdown.into());
    vault.restore_reply(&reply.unwrap().id).unwrap().text
}

/// #1818: a note handed out `PERSON_1` for Nina while Unfiled, then moved
/// into the letter's Project, where `PERSON_1` is Anna. A reply from the
/// letter, which never copied, or from the Project, names no one, never
/// Nina; one from the note still names her (its own copy).
#[test]
fn a_members_copy_from_outside_the_project_speaks_only_for_its_own_replies() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project, _) = letter(&vault);
    let note = unfiled_copied(&vault);
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    use mdoc_vault::SharedFrom::{Document, Project};
    let reply = "PERSON_1 replied.";
    assert_eq!(
        restores_from(&vault, Document(letter), reply),
        reply,
        "the letter's"
    );
    assert_eq!(
        restores_from(&vault, Project(project), reply),
        reply,
        "the Project's"
    );
    let own = restores_from(&vault, Document(note), reply);
    assert_eq!(own, "Nina Bell replied.", "the note's own");
}

/// Codex on #1818, P1: the note handed out Nina's custom `PERSON-1`, then
/// renamed her `WITNESS`, and moved into the letter's Project, where no
/// one holds `PERSON-1` and it spells Anna's `PERSON_1`. The letter's
/// reply names no one, never Nina.
#[test]
fn a_copy_from_outside_whose_alias_spells_the_projects_names_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project, _) = letter(&vault);
    let note = (vault.create_document(new_document(None, "Note", "PERSON-1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    let nina = Person {
        custom: true,
        ..person("PERSON-1", &["Nina Bell"])
    };
    common::seed(&vault, &own, &[nina]);
    let nina = holder(&vault, &own, "PERSON-1");
    let applied = SavedApplied {
        id: 1,
        range: 0..8,
        name: first(&vault, &own, &nina),
    };
    let review = SavedReview {
        next_id: 2,
        applied: vec![applied],
        ..Default::default()
    };
    set_ready(&vault, &note, Some(review));
    vault.hand_out(&note).unwrap();
    (vault.names(&own).unwrap().rename(&nina, "WITNESS")).unwrap();
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let reply = "PERSON-1 replied.";
    let from = mdoc_vault::SharedFrom::Document(letter);
    assert_eq!(restores_from(&vault, from, reply), reply);
}

/// #1824: Anna, `PERSON_1` in the letter's Project, was renamed `CLIENT`;
/// the letter moved out, and a move brings no earlier alias (Decision 64),
/// so its own table gave `PERSON_1` to Nina. Older text saying `PERSON_1`
/// for Anna names no one, never Nina.
#[test]
fn an_earlier_alias_a_move_dropped_names_no_one_its_new_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project, anna) = letter(&vault);
    let owner = Owner::Project(project.clone());
    (vault.names(&owner).unwrap().rename(&anna, "CLIENT")).unwrap();
    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let own = Owner::Document(letter.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina Bell"])]);

    assert_eq!(reply_restores(&vault, &letter), "PERSON_1 agreed.");
}

/// Codex on #1824, P1: in the letter's Project the note's Nina showed as
/// that Project's Nina, `WITNESS`; the move's Undo took her back to her
/// own `PERSON_1`, and `WITNESS` later went to Carl. Text from the Project
/// saying `WITNESS` names no one, never Carl.
#[test]
fn an_alias_its_group_showed_that_an_undo_drops_names_no_one_its_new_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let nina = Person {
        custom: true,
        ..person("WITNESS", &["Nina Bell"])
    };
    let project = new_project(&vault, "Bell", &[nina]).id;
    let note = unfiled_copied(&vault);
    let moved = vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    vault.undo_move(&moved.undo, &[]).unwrap().done().unwrap();
    let carl = Person {
        custom: true,
        ..person("WITNESS", &["Carl Dunn"])
    };
    common::seed(&vault, &Owner::Document(note.clone()), &[carl]);

    let reply = "WITNESS replied.";
    let from = mdoc_vault::SharedFrom::Document(note);
    assert_eq!(restores_from(&vault, from, reply), reply);
}

/// Codex on #1824, P1: the note's Nina, `PERSON_1`, joined the Project's
/// Nina Bell there, who holds `PERSON_1` too; the note still shows it, as
/// hers. After an Unmerge, a reply saved there restores the Project's
/// Nina Bell, as its table read it, never the note's own name.
#[test]
fn an_alias_a_name_still_shows_through_its_group_reads_as_its_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let bell = person("PERSON_1", &["Nina Bell", "Nina"]);
    let project = new_project(&vault, "Bell", &[bell]).id;
    let owner = Owner::Project(project.clone());
    let bell = holder(&vault, &owner, "PERSON_1");
    let note = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina"])]);
    let applied = SavedApplied {
        id: 1,
        range: 0..8,
        name: first(&vault, &own, &holder(&vault, &own, "PERSON_1")),
    };
    let review = SavedReview {
        next_id: 2,
        applied: vec![applied],
        ..Default::default()
    };
    set_ready(&vault, &note, Some(review));
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    let from = mdoc_vault::SharedFrom::Document(note);
    let reply = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 replied.".into());
    let reply = reply.unwrap().id;
    let names = vault.names(&owner).unwrap();
    let joined = (names.table().names.iter())
        .find(|name| name.id != bell && !name.forgotten)
        .map(|name| name.id.clone())
        .unwrap();
    names.unmerge(&joined).unwrap();

    let restored = vault.restore_reply(&reply).unwrap().text;
    assert_eq!(restored, "Nina Bell replied.");
}

/// #1826: the note's reply bound `PERSON_1` to Nina while Unfiled; in the
/// letter's Project `PERSON_1` is Anna's, and Nina took another alias.
/// An edit of that reply, a fresh paste over it, reads `PERSON_1` as no
/// one, never Nina for text that may mean Anna.
#[test]
fn an_edit_reads_a_kept_alias_another_now_holds_as_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, project, _) = letter(&vault);
    let note = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina Bell"])]);
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 wrote back.".into());
    let saved = saved.unwrap().id;
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let edit = "PERSON_1 says hi.";
    let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
    let edited = edited.unwrap().id;
    assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
}

/// #1826, a Who is carried: in the note's reply `PERSON_9`, which no one
/// held, was named Nina; the note moved where Carl is `PERSON_9`. An edit
/// of that reply reads `PERSON_9` as no one, never Nina for text that may
/// mean Carl.
#[test]
fn an_edit_reads_an_alias_who_is_named_that_a_move_found_held_as_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let carl = person("PERSON_9", &["Carl Dunn"]);
    let project = new_project(&vault, "Dunn", &[carl]).id;
    let note = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina Bell"])]);
    let nina = holder(&vault, &own, "PERSON_1");
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_9 agreed.".into());
    let saved = saved.unwrap().id;
    vault.assign_reply_alias(&saved, "PERSON_9", &nina).unwrap();
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let edit = "PERSON_9 says hi.";
    let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
    let edited = edited.unwrap().id;
    assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
}

/// Codex on #1826, P1 3: Who is named the note's `PERSON_9` Nina while no
/// one held it; Carl took it since, and a copy carried it for him. The
/// first edit reads it as no one, and so does the next, never Carl for
/// text that may mean Nina.
#[test]
fn a_token_an_edit_read_as_no_one_stays_so_in_the_next() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 wrote to PERSON_9.";
    let note = (vault.create_document(new_document(None, "Note", text)))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina Bell"])]);
    let nina = holder(&vault, &own, "PERSON_1");
    let applied = |id: u64, range: std::ops::Range<usize>, name: &str| SavedApplied {
        id,
        range,
        name: first(&vault, &own, name),
    };
    let review = SavedReview {
        next_id: 2,
        applied: vec![applied(1, 0..8, &nina)],
        ..Default::default()
    };
    set_ready(&vault, &note, Some(review));
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_9 agreed.".into());
    let saved = saved.unwrap().id;
    vault.assign_reply_alias(&saved, "PERSON_9", &nina).unwrap();
    common::seed(&vault, &own, &[person("PERSON_9", &["Carl Dunn"])]);
    let carl = holder(&vault, &own, "PERSON_9");
    let review = SavedReview {
        next_id: 3,
        applied: vec![applied(1, 0..8, &nina), applied(2, 18..26, &carl)],
        ..Default::default()
    };
    set_ready(&vault, &note, Some(review));
    vault.hand_out(&note).unwrap();

    for edit in ["PERSON_9 agreed. Fine.", "PERSON_9 agreed. Fine!"] {
        let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
        let edited = edited.unwrap().id;
        assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
    }
}

/// Codex on #1826, P1 2: the note copied and saved Nina's custom
/// `PERSON-1`, renamed her `WITNESS` and moved where `PERSON_1`, which
/// `PERSON-1` spells there, is Anna's. An edit's `PERSON-1` and
/// `PERSON_1` name no one, never Nina for text that may mean Anna.
#[test]
fn an_edit_reads_a_kept_custom_spelling_the_move_gave_away_as_no_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, project, _) = letter(&vault);
    let note = (vault.create_document(new_document(None, "Note", "PERSON-1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    let nina = Person {
        custom: true,
        ..person("PERSON-1", &["Nina Bell"])
    };
    common::seed(&vault, &own, &[nina]);
    let nina = holder(&vault, &own, "PERSON-1");
    let applied = SavedApplied {
        id: 1,
        range: 0..8,
        name: first(&vault, &own, &nina),
    };
    let review = SavedReview {
        next_id: 2,
        applied: vec![applied],
        ..Default::default()
    };
    set_ready(&vault, &note, Some(review));
    vault.hand_out(&note).unwrap();
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON-1 agreed.".into());
    let saved = saved.unwrap().id;
    (vault.names(&own).unwrap().rename(&nina, "WITNESS")).unwrap();
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let edit = "PERSON-1 agreed. Ask PERSON_1.";
    let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
    let edited = edited.unwrap().id;
    assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
}

/// Codex on #1826, P1 1: the note's reply read `PERSON_1-staff` as Nina's
/// `PERSON_1` and a word; it moved where `PERSON_1` is Carl's and Boris
/// holds `PERSON_1-staff`. An edit still reads Nina's `PERSON_1` there,
/// now as no one, never Boris.
#[test]
fn an_edit_keeps_a_kept_alias_inside_a_longer_one_held_there() {
    let folder = Folder::new();
    let vault = folder.open();
    let boris = Person {
        custom: true,
        ..person("PERSON_1-staff", &["Boris Ivanov"])
    };
    let carl = person("PERSON_1", &["Carl Dunn"]);
    let project = new_project(&vault, "Dunn", &[carl, boris]).id;
    let note = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    common::seed(&vault, &own, &[person("PERSON_1", &["Nina Bell"])]);
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let reply = "PERSON_1-staff agreed.";
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, reply.into());
    let saved = saved.unwrap().id;
    assert_eq!(
        vault.restore_reply(&saved).unwrap().text,
        "Nina Bell-staff agreed."
    );
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    for edit in [
        "PERSON_1-staff agreed again.",
        "PERSON_1-staff agreed again!",
    ] {
        let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
        let edited = edited.unwrap().id;
        assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
    }
}

/// Codex on #1826, P2 6: the note's reply named Carl's `PERSON_1` and
/// Nina's custom `PERSON-1`; renamed `WITNESS`, Nina's spelling is
/// `PERSON_1`'s after the move. An edit reads Nina's as no one and still
/// Carl's as Carl; a new spelling of `PERSON_1`, which the reply binds to
/// both, as no one (#1804).
#[test]
fn a_kept_spelling_that_binds_no_more_leaves_its_alias_kept() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Empty", &[]).id;
    let note = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(note.clone());
    let nina = Person {
        custom: true,
        ..person("PERSON-1", &["Nina Bell"])
    };
    common::seed(&vault, &own, &[person("PERSON_1", &["Carl Dunn"]), nina]);
    let nina = holder(&vault, &own, "PERSON-1");
    let from = mdoc_vault::SharedFrom::Document(note.clone());
    let reply = "PERSON_1 and PERSON-1 agreed.";
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, reply.into());
    let saved = saved.unwrap().id;
    (vault.names(&own).unwrap().rename(&nina, "WITNESS")).unwrap();
    vault
        .move_document(&note, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();

    let edit = "PERSON_1 and PERSON-1 agreed again. Ask PERSON 1.";
    let edited = vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into());
    let edited = edited.unwrap().id;
    let restored = vault.restore_reply(&edited).unwrap().text;
    assert_eq!(
        restored,
        "Carl Dunn and PERSON-1 agreed again. Ask PERSON 1."
    );
}

/// #1826's cost: after a colliding move and a copy giving Bob `PERSON_1`,
/// Who is names it Anna in a reply; that reply restores her, but its next
/// edit reads `PERSON_1` as no one again, until Who is.
#[test]
fn a_who_is_for_an_alias_a_move_gave_away_lasts_until_the_next_edit() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, bob) = recopied_after_a_colliding_move(&vault);
    let project = vault.document(&letter).unwrap().project.unwrap();
    let names = vault.names(&Owner::Project(project)).unwrap();
    let anna = (names.table().names.iter())
        .find(|name| name.id != bob && !name.forgotten)
        .map(|name| name.id.clone())
        .unwrap();
    let from = mdoc_vault::SharedFrom::Document(letter);
    let saved = vault.save_shared_reply(&from, "Reply".into(), None, "PERSON_1 agreed.".into());
    let saved = saved.unwrap().id;
    vault.assign_reply_alias(&saved, "PERSON_1", &anna).unwrap();
    assert_eq!(
        vault.restore_reply(&saved).unwrap().text,
        "Anna Petrova agreed."
    );

    let edit = "PERSON_1 agreed!";
    (vault.update_shared_reply(&saved, &from, "Reply".into(), edit.into())).unwrap();
    assert_eq!(vault.restore_reply(&saved).unwrap().text, edit);
}

/// #1870: Bob Hart is `PERSON_1` in a letter's own table, Anna Petrova in
/// the Project it joins, where its Anna and Bob join hers and his. Forget
/// takes Anna's group there, and the letter is saved as it shows now: its
/// Anna by her own alias. With `merged_again`, Anna's group joins another
/// Anna there first, and Forget takes that. The letter and that Project's
/// id.
fn a_letter_after_its_projects_forget(vault: &Vault, merged_again: bool) -> (String, String) {
    let text = "PERSON_1 and PERSON_2 signed.";
    let letter = vault
        .create_document(new_document(None, "Letter", text))
        .unwrap()
        .id;
    let own = Owner::Document(letter.clone());
    seed(
        vault,
        &own,
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Anna Petrova"]),
        ],
    );
    let (bob, anna) = (
        holder(vault, &own, "PERSON_1"),
        holder(vault, &own, "PERSON_2"),
    );
    let applied = [(0..8, &bob), (13..21, &anna)].map(|(range, name)| (range, name.as_str()));
    let review = review_of(vault, &own, &applied);
    set_ready(vault, &letter, Some(review));
    let project = new_project(
        vault,
        "Petrova",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Bob Hart"]),
            person("PERSON_3", &["A. Petrova"]),
        ],
    )
    .id;
    vault
        .move_document(&letter, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    let there = Owner::Project(project.clone());
    let annas = holder(vault, &there, "PERSON_1");
    let names = vault.names(&there).unwrap();
    let own_anna = (names.table().names.iter())
        .find(|name| name.merged_into.as_ref() == Some(&annas))
        .map(|name| name.alias.clone())
        .expect("the letter's Anna joins the Project's");
    let group = match merged_again {
        true => holder(vault, &there, "PERSON_3"),
        false => annas.clone(),
    };
    if merged_again {
        names.merge(&annas, &group).unwrap();
    }
    names.forget(&group).unwrap();
    let shown = format!("PERSON_2 and {own_anna} signed.");
    (vault.update_document(&letter, |d| d.markdown = shown)).unwrap();
    (letter, project)
}

/// #1870: the Project's delete brings the letter home, where Bob holds
/// `PERSON_1` again. A reply to the Project's text, `PERSON_1` for Anna,
/// restores no one, never Bob.
#[test]
fn a_forgotten_groups_alias_restores_no_one_after_a_delete_brings_a_member_home() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project) = a_letter_after_its_projects_forget(&vault, false);

    let members = vec![letter.clone()];
    let deleted =
        vault.delete_project_with(&project, ProjectDocuments::MoveToUnfiled, &members, &[]);
    assert!(deleted.unwrap());
    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
}

/// #1870: so too when the letter moves to Unfiled itself.
#[test]
fn a_forgotten_groups_alias_restores_no_one_after_a_move_home() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _) = a_letter_after_its_projects_forget(&vault, false);

    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
}

/// #1870: and when Anna's group joined another there before the Forget,
/// so that the letter showed `PERSON_1` and then `PERSON_3` for her.
#[test]
fn each_alias_a_forgotten_name_showed_on_its_links_restores_no_one_after_a_move_home() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _) = a_letter_after_its_projects_forget(&vault, true);

    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let restored = reply_restores(&vault, &letter);
    assert!(!restored.contains("Bob Hart"), "{restored}");
}

/// A review applying each of `applied`, as that name's first wording in
/// `owner`'s table.
fn review_of(vault: &Vault, owner: &Owner, applied: &[(Range<usize>, &str)]) -> SavedReview {
    let table = vault.names(owner).unwrap().table();
    let applied = (applied.iter().enumerate())
        .map(|(at, (range, name))| SavedApplied {
            id: at as u64 + 1,
            range: range.clone(),
            name: NameRef {
                name: name.to_string(),
                wording: (table.name(name).unwrap().texts())
                    .next()
                    .map(|(id, _)| id.clone())
                    .unwrap(),
            },
        })
        .collect::<Vec<_>>();
    SavedReview {
        next_id: applied.len() as u64 + 1,
        applied,
        ..Default::default()
    }
}
