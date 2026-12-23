//! What a Document handed out to AI (#1776), through the Vault's public
//! interface: across a move and a restart, the name an alias meant when it
//! left stays apart from the name the destination gives that alias; Forget
//! and deletion leave nothing to restore.
mod common;

use common::{Folder, Person, new_document, new_project, person, seed};
use mdoc_pii::Review;
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::saved::{SavedApplied, SavedReview};
use mdoc_vault::{
    Exit, ExitRecord, NewReply, Owner, ProjectDocuments, ReplyOwner, Vault, VaultError,
};
use std::ops::Range;

/// Copy for AI's exit, and a document's records of its exits.
trait Exits {
    fn hand_out(&self, id: &str) -> Result<String, VaultError>;
    fn handoffs(&self, id: &str) -> Result<Vec<ExitRecord>, VaultError>;
}

impl Exits for Vault {
    fn hand_out(&self, id: &str) -> Result<String, VaultError> {
        let exited = self.exit(Exit::Copy { document: id })?;
        Ok(exited.expect("a copy always leaves or is refused").text)
    }
    fn handoffs(&self, id: &str) -> Result<Vec<ExitRecord>, VaultError> {
        self.records(id)
    }
}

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
            form_of: None,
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
    letter_of(vault, "Anna Petrova")
}

/// [`letter`], its `PERSON_1` being `wording`.
fn letter_of(vault: &Vault, wording: &str) -> (String, String, String) {
    let project = new_project(vault, "Petrova", &[person("PERSON_1", &[wording])]).id;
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
    assert_eq!(handoffs[0].project(), Some(from.as_str()));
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
    assert_eq!(handoffs.len(), 2);
    assert_eq!(handoffs[0].project(), Some(from.as_str()));
    assert_eq!(handoffs[1].project(), Some(to.as_str()));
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

/// Codex on #1799, P2 7: a recorded Copy for AI says `PERSON_1` was Anna,
/// so after the move into Bob's `PERSON_1` Project a late reply restores
/// her.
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
        form_of: None,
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
        form_of: None,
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

/// Independent read of d30f68f0, P1: another member's recorded copy of
/// Bob's `PERSON_1` does not silence the letter's own copy from before its
/// move, which carried it for Anna: they disagree, so a reply from the
/// letter restores no one, never Bob.
#[test]
fn another_members_copy_does_not_silence_the_letters_own() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, _, _) = letter(&vault);
    vault.hand_out(&letter).unwrap();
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

/// The letter copied for AI, moved into Bob Hart's `PERSON_1` Project,
/// then copied again with a line where Bob is `PERSON_1`: the copy made
/// after the move gives the collided alias to Bob. The letter's id and
/// Bob's.
fn recopied_after_a_colliding_move(vault: &Vault) -> (String, String) {
    let (letter, _, _) = letter(vault);
    vault.hand_out(&letter).unwrap();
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
                form_of: None,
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
/// the two copies disagree, so it names no one.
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

fn berg_reply(vault: &Vault, project: &str, markdown: &str) -> String {
    let from = mdoc_vault::SharedFrom::Project(project.into());
    (vault.save_shared_reply(&from, "Reply".into(), None, markdown.into()))
        .unwrap()
        .id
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
    unfiled_copied_of(vault, "Nina Bell")
}

/// [`unfiled_copied`], its `PERSON_1` being `wording`.
fn unfiled_copied_of(vault: &Vault, wording: &str) -> String {
    let id = (vault.create_document(new_document(None, "Note", "PERSON_1 wrote.")))
        .unwrap()
        .id;
    let own = Owner::Document(id.clone());
    common::seed(vault, &own, &[person("PERSON_1", &[wording])]);
    let applied = SavedApplied {
        form_of: None,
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
        form_of: None,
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
    // Copied by hand there.
    common::copied_now(&vault, &note);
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

/// #1955 correction 3: in the note's reply `PERSON_9`, which no one held,
/// was named Nina by Who is; the note moved where Carl is `PERSON_9`. An
/// edit that leaves that token alone keeps its binding: Nina, never Carl.
#[test]
fn an_edit_keeps_a_who_is_on_a_token_it_leaves_alone_through_a_move() {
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
    let edited = vault.update_shared_reply(
        &saved,
        &from,
        "Reply".into(),
        edit.into(),
        mdoc_vault::ReplyChange::Edit,
    );
    let edited = edited.unwrap().id;
    let restored = vault.restore_reply(&edited).unwrap().text;
    assert_eq!(restored, "Nina Bell says hi.");
}

/// After a colliding move and a copy giving Bob `PERSON_1`, Who is names
/// it Anna in a reply; that reply restores her, and so does its next edit,
/// which leaves the token alone (#1955 correction 3).
#[test]
fn a_who_is_for_an_alias_a_move_gave_away_lasts_through_an_edit() {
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

    // Also where the edit puts another script's letters right beside the
    // token, which is the same alias still (#2082).
    for (edit, expected) in [
        ("PERSON_1 agreed!", "Anna Petrova agreed!"),
        ("PERSON_1は同意した。", "Anna Petrovaは同意した。"),
        (
            "契約はPERSON_1は同意した。",
            "契約はAnna Petrovaは同意した。",
        ),
    ] {
        (vault.update_shared_reply(
            &saved,
            &from,
            "Reply".into(),
            edit.into(),
            mdoc_vault::ReplyChange::Edit,
        ))
        .unwrap();
        let restored = vault.restore_reply(&saved).unwrap().text;
        assert_eq!(restored, expected);
    }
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
            form_of: None,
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

/// Review of #2014, finding 6: a deleted Project's records count a loose
/// spelling of a generated alias (`person-1` for `PERSON_1`) as they count
/// it written exactly: tied with a live Project that handed it out, the
/// reply's place is not picked.
#[test]
fn a_deleted_projects_records_read_a_loose_spelling_too() {
    let folder = Folder::new();
    let vault = folder.open();
    let (first, gone, _) = letter(&vault);
    let (second, _, _) = letter(&vault);
    vault.hand_out(&first).unwrap();
    vault.hand_out(&second).unwrap();
    (vault.delete_project(&gone, mdoc_vault::ProjectDocuments::MoveToUnfiled)).unwrap();
    for reply in ["PERSON_1 agreed.", "person-1 agreed."] {
        let places = vault.reply_places(reply).unwrap();
        assert_eq!(places, [], "{reply}");
    }
}

/// A hand copy read, then recorded after its Document or its Project was
/// deleted, writes nothing back for either (reader S on #2014).
#[test]
fn a_late_record_for_what_was_deleted_writes_nothing() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Lease", &[person("PERSON_1", &["Ann Lee"])]).id;
    let new = |title, text| {
        let document = new_document(Some(&project), title, text);
        vault.create_document(document).unwrap().id
    };
    let (letter, memo) = (
        new("Letter", "PERSON_1 wrote."),
        new("Memo", "PERSON_1 paid."),
    );
    let read = |id: &str| {
        let placed = common::placed(&vault, id);
        vault.read_exit(id, "PERSON_1 wrote.", &placed).unwrap()
    };
    let (late, later) = (read(&letter), read(&memo));
    assert!(!late.1.is_empty());
    vault.delete_document(&letter).unwrap();
    let written = vault.record_read(&letter, &late.0, late.1);
    assert!(
        matches!(written, Err(VaultError::NotFound { .. })),
        "{written:?}"
    );
    vault
        .delete_project(&project, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    let after_delete = folder.files();
    let written = vault.record_read(&memo, &later.0, later.1);
    assert!(
        matches!(written, Err(VaultError::NotFound { .. })),
        "{written:?}"
    );
    assert_eq!(
        folder.files().keys().collect::<Vec<_>>(),
        after_delete.keys().collect::<Vec<_>>()
    );
}

/// #2082: a hand copy and a connected app's read record an alias that
/// stands right against Japanese text, as Copy for AI does, and the note
/// before the text gives it: a reply restores whichever way the text left.
#[test]
fn an_alias_right_against_japanese_text_is_recorded_at_every_exit() {
    let text = "契約PERSON_7と締結。";
    for exit in ["copy", "hand copy", "connector"] {
        let folder = Folder::new();
        let vault = folder.open();
        let project = new_project(&vault, "Sale", &[person("PERSON_7", &["Anna Petrova"])]).id;
        let anna = holder(&vault, &Owner::Project(project.clone()), "PERSON_7");
        let at = text.find("PERSON_7").unwrap();
        let letter = ready(&vault, &project, text, &[(at..at + 8, &anna)]);
        match exit {
            "copy" => {
                let sent = vault.hand_out(&letter).unwrap();
                let (note, _) = sent.split_once(text).unwrap();
                assert!(note.contains("PERSON_7"), "{note}");
            }
            "hand copy" => common::copied_now(&vault, &letter),
            _ => {
                let read = vault.text_for_ai_in(&project, &letter).unwrap();
                let checked = read.checked.unwrap();
                let connector = Exit::Connector {
                    project: &project,
                    app: "Claude",
                    document: &letter,
                    part: None,
                    at: read.at,
                    // Without the note, which names the alias apart.
                    text: &checked.markdown,
                    request: None,
                };
                assert!(vault.exit(connector).unwrap().is_some());
            }
        }
        assert_eq!(handed(&vault, &letter, "PERSON_7"), Some(anna), "{exit}");
        let from = mdoc_vault::SharedFrom::Document(letter);
        assert_eq!(
            restores_from(&vault, from, "PERSON_7は同意した。"),
            "Anna Petrovaは同意した。",
            "{exit}"
        );
    }
}

/// #2082: an edit that makes a bound alias part of a longer one, or of a
/// word, drops its name, though the edit is not right beside it: the
/// longer alias's holder was carried nowhere, so it restores no one.
#[test]
fn an_edit_that_makes_an_alias_part_of_more_drops_its_name() {
    let folder = Folder::new();
    let vault = folder.open();
    let custom = |alias: &str, name: &str| common::Person {
        custom: true,
        ..person(alias, &[name])
    };
    let people = [
        custom("BUYER", "Boris Ivanov"),
        custom("BUYER-2", "Clara Moss"),
    ];
    let project = new_project(&vault, "Sale", &people).id;
    let letter = common::handed(&vault, &project, "BUYER signed.");
    let from = mdoc_vault::SharedFrom::Document(letter);
    for (saved, edit) in [
        ("契約BUYER-", "契約BUYER-2は"),
        ("BUYER-2é signed", "BUYER-2は signed"),
        ("あ\u{301}BUYERは", "e\u{301}BUYERは"),
    ] {
        let reply = vault.save_shared_reply(&from, "Reply".into(), None, saved.into());
        let reply = reply.unwrap().id;
        let edited = vault.update_shared_reply(
            &reply,
            &from,
            "Reply".into(),
            edit.into(),
            mdoc_vault::ReplyChange::Edit,
        );
        let edited = edited.unwrap().id;
        assert_eq!(vault.restore_reply(&edited).unwrap().text, edit);
    }
}

/// #2082: a reply saved with no place given is found by the aliases it
/// shows, in Japanese as in English, also where a longer alias of someone
/// no copy carried stands around one that was.
#[test]
fn a_reply_in_japanese_finds_the_place_an_english_one_does() {
    let folder = Folder::new();
    let vault = folder.open();
    let custom = |alias: &str, name: &str| common::Person {
        custom: true,
        ..person(alias, &[name])
    };
    let people = [
        custom("BUYER", "Boris Ivanov"),
        custom("BUYER-2", "Clara Moss"),
    ];
    let project = new_project(&vault, "Sale", &people).id;
    common::handed(&vault, &project, "BUYER signed.");
    let place = [mdoc_vault::SharedFrom::Project(project)];
    for reply in [
        "BUYER signed.",
        "契約BUYERと締結。",
        "BUYER-2 signed.",
        "契約BUYER-2と締結。",
    ] {
        assert_eq!(vault.reply_places(reply).unwrap(), place, "{reply}");
    }
}

/// A reply to `letter`, an answer to its copy, promoted: the new document
/// holds "PERSON_1у передали." as it stands, PERSON_1 Петров's alias, as no
/// review would find "Петрову".
fn promoted(vault: &Vault, letter: &str) -> String {
    vault.hand_out(letter).unwrap();
    let from = mdoc_vault::SharedFrom::Document(letter.into());
    let text = "PERSON_1у передали.";
    let reply = vault.save_shared_reply(&from, "Reply".into(), None, text.into());
    let document = vault.promote_reply(&reply.unwrap().id).unwrap();
    assert_eq!(document.markdown, text);
    document.id
}

/// #2082: an alias promotion left in a document names no one once it may be
/// another's: in a Project where a name has it, or had it and was renamed,
/// merged or forgotten since, or in a table that gave it to someone new.
/// Neither a reply to the document, nor one to another document there, nor
/// one to the Project reads anyone.
#[test]
fn an_alias_left_by_promotion_names_no_one_where_another_name_had_it() {
    use mdoc_vault::SharedFrom::{Document, Project};
    let reply = "PERSON_1 agreed.";
    for since in ["held", "renamed", "merged", "forgotten"] {
        let folder = Folder::new();
        let vault = folder.open();
        let new = promoted(&vault, &letter_of(&vault, "Петров").0);
        let people = [
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Carl Berg"]),
        ];
        let to = new_project(&vault, "Hart", &people).id;
        let owner = Owner::Project(to.clone());
        let bob = holder(&vault, &owner, "PERSON_1");
        let second = ready(&vault, &to, "PERSON_1 paid.", &[(0..8, &bob)]);
        vault.hand_out(&second).unwrap();
        let names = vault.names(&owner).unwrap();
        match since {
            "renamed" => {
                names.rename(&bob, "SELLER").unwrap();
            }
            "merged" => {
                let carl = holder(&vault, &owner, "PERSON_2");
                names.merge(&bob, &carl).unwrap();
            }
            "forgotten" => names.forget(&bob).unwrap(),
            _ => {}
        }
        let moved = vault.move_document(&new, Some(&to), &[]).unwrap();
        moved.done().unwrap();
        set_ready(&vault, &new, None);
        vault.hand_out(&new).unwrap();
        for from in [Document(new), Document(second), Project(to)] {
            assert_eq!(restores_from(&vault, from, reply), reply, "{since}");
        }
    }

    // Петров renamed, and the document taken out: a move brings no earlier
    // alias, so its own table gave PERSON_1 to Nina.
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, project, petrov) = letter_of(&vault, "Петров");
    let new = promoted(&vault, &letter);
    (vault.names(&Owner::Project(project)).unwrap())
        .rename(&petrov, "CLIENT")
        .unwrap();
    let moved = vault.move_document(&new, None, &[]).unwrap();
    moved.done().unwrap();
    seed(
        &vault,
        &Owner::Document(new.clone()),
        &[person("PERSON_1", &["Nina Bell"])],
    );
    set_ready(&vault, &new, None);
    vault.hand_out(&new).unwrap();
    assert_eq!(restores_from(&vault, Document(new), reply), reply);
}

/// #2082: a letter's own word that was a person's alias for a while stays
/// that word once they are renamed again, in replies to the letter and to
/// the Project.
#[test]
fn a_letters_own_word_is_no_one_once_a_name_no_longer_has_it() {
    use mdoc_vault::SharedFrom::{Document, Project};
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Sale", &[person("PERSON_1", &["Anna Petrova"])]).id;
    let owner = Owner::Project(project.clone());
    let anna = holder(&vault, &owner, "PERSON_1");
    let own = "PERSON_1 signed. Any CLIENT may appeal.";
    let letter = ready(&vault, &project, own, &[(0..8, &anna)]);
    let second = ready(&vault, &project, "PERSON_1 paid.", &[(0..8, &anna)]);
    for alias in ["CLIENT", "TENANT"] {
        (vault.names(&owner).unwrap()).rename(&anna, alias).unwrap();
        vault.hand_out(&letter).unwrap();
        vault.hand_out(&second).unwrap();
    }
    let reply = "TENANT agreed. Any CLIENT may appeal.";
    for from in [Document(letter), Project(project)] {
        let restored = restores_from(&vault, from, reply);
        assert_eq!(restored, "Anna Petrova agreed. Any CLIENT may appeal.");
    }
}

/// #2082: promotion says whose an alias is only where it left one that the
/// document's names hold. One the answer made up, one Who is gave a name in
/// that reply alone, another's or nobody's, and one typed into the document
/// later stay no one's.
#[test]
fn only_an_alias_promotion_left_is_said_to_be_someones() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("PERSON_1", &["Петров"]),
        person("PERSON_2", &["Bob Hart"]),
        person("PERSON_3", &["Carl Berg"]),
    ];
    let project = new_project(&vault, "Sale", &people).id;
    let petrov = holder(&vault, &Owner::Project(project.clone()), "PERSON_1");
    let letter = ready(&vault, &project, "PERSON_1 signed.", &[(0..8, &petrov)]);
    vault.hand_out(&letter).unwrap();
    let from = mdoc_vault::SharedFrom::Document(letter);
    let text = "PERSON_1у, PERSON_3у, PERSON_7у, PERSON_9у.";
    let reply = vault.save_shared_reply(&from, "Reply".into(), None, text.into());
    let reply = reply.unwrap().id;
    for alias in ["PERSON_3", "PERSON_9"] {
        vault.assign_reply_alias(&reply, alias, &petrov).unwrap();
    }
    let new = vault.promote_reply(&reply).unwrap();
    assert_eq!(new.markdown, text);
    let answer = "PERSON_1, PERSON_2, PERSON_3, PERSON_7, PERSON_9.";
    let answered = || {
        let from = mdoc_vault::SharedFrom::Document(new.id.clone());
        restores_from(&vault, from, answer)
    };
    let only_petrov = answer.replace("PERSON_1", "Петров");
    assert_eq!(answered(), only_petrov);
    let typed = |d: &mut mdoc_vault::Document| d.markdown.push_str(" PERSON_2 too.");
    vault.update_document(&new.id, typed).unwrap();
    set_ready(&vault, &new.id, None);
    vault.hand_out(&new.id).unwrap();
    assert_eq!(answered(), only_petrov);
}

/// #2082: an alias promotion left stood for everyone it was one with, so it
/// names no one once they come apart, though the letter left before they
/// were one.
#[test]
fn an_alias_left_by_promotion_names_no_one_once_its_people_come_apart() {
    let folder = Folder::new();
    let vault = folder.open();
    let people = [
        person("PERSON_1", &["Петров"]),
        person("PERSON_2", &["Bob Hart"]),
    ];
    let project = new_project(&vault, "Sale", &people).id;
    let owner = Owner::Project(project.clone());
    let petrov = holder(&vault, &owner, "PERSON_1");
    let bob = holder(&vault, &owner, "PERSON_2");
    let letter = ready(&vault, &project, "PERSON_1 signed.", &[(0..8, &petrov)]);
    vault.hand_out(&letter).unwrap();
    let from = mdoc_vault::SharedFrom::Document(letter);
    let text = "PERSON_1у передали.";
    let reply = vault.save_shared_reply(&from, "Reply".into(), None, text.into());
    vault.names(&owner).unwrap().merge(&bob, &petrov).unwrap();
    let new = vault.promote_reply(&reply.unwrap().id).unwrap();
    assert_eq!(new.markdown, text);
    let answered = || {
        let from = mdoc_vault::SharedFrom::Document(new.id.clone());
        restores_from(&vault, from, "PERSON_1 agreed.")
    };
    assert_eq!(answered(), "Петров agreed.");
    vault.names(&owner).unwrap().unmerge(&bob).unwrap();
    assert_eq!(answered(), "PERSON_1 agreed.");
}

/// #2082: an Unfiled letter and the document its answer became both have
/// the alias, so a reply with no place given fits both, and mdoc asks.
#[test]
fn a_reply_that_fits_a_letter_and_its_promoted_answer_picks_neither() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = unfiled_copied_of(&vault, "Петров");
    let place = |id: &str| mdoc_vault::SharedFrom::Document(id.into());
    let reply = "PERSON_1 agreed.";
    assert_eq!(vault.reply_places(reply).unwrap(), [place(&letter)]);
    let new = promoted(&vault, &letter);
    let places = vault.reply_places(reply).unwrap();
    assert_eq!(places.len(), 2);
    assert!(places.contains(&place(&letter)) && places.contains(&place(&new)));
}
