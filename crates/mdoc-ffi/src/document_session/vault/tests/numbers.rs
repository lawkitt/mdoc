//! The numbers of generated aliases (#1955, decision 6).
use super::*;
use crate::vault::SharedFrom;

/// A generated alias the letter's own words spell, `PERSON_1` or
/// `person 2`, is given to no name, wherever the letter is; a reply reads
/// it as written, as nobody's.
#[test]
fn an_alias_written_in_the_letter_names_nobody() {
    let letter = "PERSON_1 and person 2 wrote. Ann Lee signed.";
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    for (project, late) in [(None, false), (None, true), (Some(project), true)] {
        // `late`: found once the letter names in its table.
        let first: &[&str] = if late { &[] } else { &["Ann Lee"] };
        let (session, saved) = saved(&vault, project.as_deref(), letter, first, "Letter");
        if late {
            propose(&session, &["Ann Lee"]);
            session.replace_all().unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
        }
        let text = session.snapshot().unwrap().text;
        assert_eq!(text, letter.replace("Ann Lee", "PERSON_3"), "{project:?}");
        session.record_copy(vault.clone(), text.clone()).unwrap();
        let from = SharedFrom::Document { id: saved.id };
        assert_eq!(vault.restore_text(from, text).unwrap().text, letter);
    }
}
