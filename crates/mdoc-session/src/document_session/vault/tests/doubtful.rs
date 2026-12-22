//! #2043: a lone surname that may be another person's ("Bennett" in "Daniel
//! Bennett" beside Maya Bennett) waits for its own answer, whatever is done
//! to all of the known person.
use super::{play::Letters, *};
use crate::document_session::review::Scope;
use crate::document_session::snapshot::MentionState::Proposed;

const TEXT: &str = "Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected.";

fn reviewing() -> (Arc<DocumentSession>, ReviewSnapshot) {
    let session = session(TEXT, "Letter");
    let view = propose(&session, &["Maya Bennett"]);
    (session, view)
}

/// The mention that starts where `words` does.
fn starting(view: &ReviewSnapshot, words: &str) -> u64 {
    let start = view.text.find(words).unwrap() as u64;
    (view.mentions.iter())
        .find(|m| m.range.start == start)
        .unwrap_or_else(|| panic!("no mention at {words:?}: {:?}", view.mentions))
        .id
}

/// Keep all and Not a name all on Maya leave Daniel's surname to decide, so
/// the text does not go out with it undecided; the question names both.
#[test]
fn an_action_on_all_of_a_name_leaves_a_doubtful_surname_waiting() {
    for keep in [true, false] {
        let (session, view) = reviewing();
        let (mention, scope) = (starting(&view, "Maya Bennett"), Scope::All);
        let after = session
            .review(match keep {
                true => ReviewAction::Keep { mention, scope },
                false => ReviewAction::NotAName { mention, scope },
            })
            .unwrap();
        let waiting: Vec<_> = (after.mentions.iter())
            .filter(|m| m.state == Proposed)
            .map(|m| m.original.as_str())
            .collect();
        assert_eq!(waiting, ["Bennett"], "keep: {keep}");
        assert_ne!(after.phase, crate::DocumentPhase::Ready, "keep: {keep}");
        // Kept, Maya is still someone it may be: Replace all waits too.
        if keep {
            let doubt = after.mentions.iter().find_map(|m| m.doubt.as_ref());
            assert_eq!(doubt.unwrap().known, "Maya Bennett");
            let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
            assert_eq!(replaced.text, TEXT);
        }
    }
}

/// Replace on the doubtful surname itself never does nothing in silence.
#[test]
fn replace_on_a_doubtful_surname_changes_something_or_says_why_not() {
    let (session, _) = reviewing();
    let view = session.review(ReviewAction::ReplaceAll).unwrap();
    let mention = starting(&view, "Bennett, objected");
    let scope = Scope::This;
    let answer = session.review(ReviewAction::Replace { mention, scope });
    assert!(answer.is_err() || answer.unwrap().text != view.text);
}

/// Either answer takes the whole other name, so no part of it stays as
/// written, and leaves Maya's own places hers; one Undo asks again.
#[test]
fn an_answer_takes_the_whole_name_and_one_undo_asks_again() {
    for replaced_first in [true, false] {
        for same in [true, false] {
            let (session, mut view) = reviewing();
            if replaced_first {
                view = session.review(ReviewAction::ReplaceAll).unwrap();
            }
            let mention = starting(&view, "Bennett, objected");
            let answer = ReviewAction::AnswerDoubt { mention, same };
            session.review(answer.clone()).unwrap();
            let undone = session.review(ReviewAction::Undo).unwrap();
            assert_eq!(undone.mentions, view.mentions);
            session.review(answer).unwrap();
            let done = session.review(ReviewAction::ReplaceAll).unwrap();
            let daniel = if same { "PERSON_1" } else { "PERSON_2" };
            assert_eq!(
                done.text,
                format!("PERSON_1 signed. Ms PERSON_1 agreed. Her husband, {daniel}, objected."),
                "replaced first {replaced_first}, same {same}"
            );
            assert_eq!(done.phase, crate::DocumentPhase::Ready);
        }
    }
}

/// A new alias for all of Maya never reaches Daniel's surname.
#[test]
fn a_rename_leaves_a_doubtful_surname_out() {
    let (session, view) = reviewing();
    let rename = ReviewAction::Rename {
        mention: starting(&view, "Maya Bennett"),
        scope: Scope::All,
        alias: "CLAIMANT".into(),
    };
    session.review(rename).unwrap();
    let after = session.review(ReviewAction::ReplaceAll).unwrap();
    assert!(after.text.contains("Daniel Bennett,"), "{}", after.text);
}

/// A letter answered after another one corrected her name can still be
/// saved, and opens with its aliases.
#[test]
fn an_answer_after_a_correction_elsewhere_is_saved() {
    for same in [true, false] {
        let mut letters = Letters::new();
        letters.write("A", TEXT);
        letters.play("A", "scan Maya Bennett").unwrap();
        // Closed while the other letter corrects her.
        let closed = letters.open.remove("A").unwrap();
        let id = closed.save_into_vault(letters.vault.clone()).unwrap().id;
        letters.write("B", "Maya Bennett met Ann Lee.");
        letters.play("B", "scan Maya Bennett").unwrap();
        letters.play("B", "fix Maya Bennett|Maya").unwrap();
        let session = reopened(&letters.vault, &id).0;
        letters.open.insert("A".into(), session.clone());
        let view = session.snapshot().unwrap();
        let mention = (view.mentions.iter()).find(|m| m.doubt.is_some());
        let mention = mention.unwrap().id;
        (session.review(ReviewAction::AnswerDoubt { mention, same })).unwrap();
        letters.play("A", "all").unwrap();
        let text = letters.open["A"].snapshot().unwrap().text;
        assert!(!text.contains("Daniel"), "same {same}: {text}");
        letters.play("A", "reopen").unwrap();
        let again = letters.open["A"].snapshot().unwrap().text;
        assert_eq!(again, text, "same {same}");
    }
}
