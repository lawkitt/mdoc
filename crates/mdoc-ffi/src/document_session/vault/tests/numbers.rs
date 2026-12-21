//! The numbers of generated aliases (#1955, decision 6).
use super::*;
use crate::vault::SharedFrom;

/// A generated alias the letter's own words spell, `PERSON_1` or
/// `person 2`, is given to no name, wherever the letter is; a reply reads
/// it as written, as nobody's.
#[test]
fn an_alias_written_in_the_letter_names_nobody() {
    let letter = "PERSON_1 and person 2 wrote. Ann Lee signed.";
    for (filed, late) in [(false, false), (false, true), (true, true)] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let project = filed.then_some(project);
        // `late`: found once the letter names in its table.
        let first: &[&str] = if late { &[] } else { &["Ann Lee"] };
        let (session, saved) = saved(&vault, project.as_deref(), letter, first, "Letter");
        if late {
            propose(&session, &["Ann Lee"]);
            session.replace_all().unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
        }
        let text = session.snapshot().unwrap().text;
        assert_eq!(
            text,
            letter.replace("Ann Lee", "PERSON_3"),
            "{filed} {late}"
        );
        session.record_copy(vault.clone(), text.clone()).unwrap();
        let from = SharedFrom::Document { id: saved.id };
        assert_eq!(vault.restore_text(from, text).unwrap().text, letter);
    }
}

/// A letter begun before the Vault opens counts from 1, so its first person
/// has the alias of someone in the Vault. Filed beside them, it takes another
/// (names-commit.md, Before the Vault), and a reply to the copy made before
/// reads as its own person, in its box and nowhere as the other.
#[test]
fn a_letter_begun_before_the_vault_opens_never_reads_as_another_s() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let (_, _) = saved(
        &vault,
        Some(&lease),
        "Bob Hart paid.",
        &["Bob Hart"],
        "Paid",
    );
    let early = session("Ann Lee signed.", "Signed");
    propose(&early, &["Ann Lee"]);
    early.replace_all().unwrap();
    let copy = early.snapshot().unwrap().text;
    assert_eq!(copy, "PERSON_1 signed.");
    let letter = early.save_into_vault(vault.clone()).unwrap().id;
    early.record_copy(vault.clone(), copy.clone()).unwrap();

    (vault.move_document(letter.clone(), Some(lease.clone()), vec![])).unwrap();
    let text = vault.store().document(&letter).unwrap().markdown;
    assert_eq!(text, "PERSON_2 signed.");
    let read = |from| vault.restore_text(from, copy.clone()).unwrap().text;
    let own = SharedFrom::Document { id: letter };
    assert_eq!(read(own), "Ann Lee signed.");
    assert_ne!(read(SharedFrom::Project { id: lease }), "Bob Hart signed.");
}
