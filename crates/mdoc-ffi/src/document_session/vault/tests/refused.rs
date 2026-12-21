//! A copy refused for a name written out while the letter shows nothing to
//! act on names the step that lets it leave (#1961).
use super::{play::Letters, *};
use crate::document_session::vault::WrittenOutRemedy;

fn played(letters: &mut Letters, script: &str) {
    for step in script.split(" / ") {
        let (letter, step) = step.split_once(": ").unwrap();
        match step.strip_prefix("doc ") {
            Some(text) => letters.write(letter, text),
            None => letters.play(letter, step).unwrap(),
        }
    }
}

/// Copy for AI of `letter`: what leaves, or `None` where it is refused.
fn copied(letters: &Letters, letter: &str) -> Option<String> {
    let id = (letters.open[letter]
        .save_into_vault(letters.vault.clone())
        .unwrap())
    .id;
    letters.vault.text_for_ai(id).ok()
}

/// Done when: a known address the letter hides only in part names Fix the
/// words of the alias inside it; fixed, the copy goes, and Undo brings the
/// shorter mark back as it was.
#[test]
fn a_name_hidden_in_part_names_fix_the_words() {
    let mut letters = Letters::new();
    played(
        &mut letters,
        "A: doc Dee paid 12 Harbour Street, Leeds today. / A: scan Leeds / A: all \
         / B: doc Dee met 12 Harbour Street, Leeds. / B: scan 12 Harbour Street, Leeds / B: all",
    );
    let a = letters.open["A"].clone();
    let shorter = a.snapshot().unwrap().text;
    assert_eq!(shorter, "Dee paid 12 Harbour Street, ADDRESS_1 today.");
    assert_eq!(copied(&letters, "A"), None);
    assert_eq!(
        a.written_out_remedy(letters.vault.clone()),
        Some(WrittenOutRemedy::FixWords {
            wording: "12 Harbour Street, Leeds".into(),
            alias: "ADDRESS_1".into(),
        })
    );
    played(&mut letters, "A: fix Leeds|12 Harbour Street, Leeds");
    let sent = copied(&letters, "A").expect("the copy goes");
    assert!(!sent.contains("Harbour"), "{sent}");
    letters.play("A", "undo").unwrap();
    assert_eq!(a.snapshot().unwrap().text, shorter);
}

/// Done when: a known name the letter writes out whole and shows nothing
/// of names a reopen, which proposes it.
#[test]
fn a_name_the_letter_does_not_show_names_a_reopen() {
    let mut letters = Letters::new();
    played(
        &mut letters,
        "A: doc Bob met Ann Lee today. / A: scan Bob / A: all \
         / B: doc Ann Lee wrote. / B: scan Ann Lee / B: all",
    );
    let a = letters.open["A"].clone();
    assert_eq!(copied(&letters, "A"), None);
    assert_eq!(
        a.written_out_remedy(letters.vault.clone()),
        Some(WrittenOutRemedy::Reopen)
    );
    letters.play("A", "reopen").unwrap();
    let reopened = &letters.open["A"];
    let proposed = (reopened.snapshot().unwrap().mentions.iter())
        .any(|m| m.original == "Ann Lee" && m.state == MentionState::Proposed);
    assert!(proposed, "reopened, Ann Lee is proposed");
}
