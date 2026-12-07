//! #1698 (names-actions.md, Decision 52): Undo or Redo leaves an
//! occurrence of a name forgotten since where it is: replaced, under the
//! forgotten name's own alias, its wording never back in the text.
use super::*;

fn id_of(vault: &Vault, project: &str, wording: &str) -> String {
    (vault.project_names(project.into()).unwrap().into_iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap()
        .id
}

fn text(session: &DocumentSession) -> String {
    session.snapshot().unwrap().text
}

/// A member of a Project, saved with "Ann Lee" replaced, opened again,
/// " Noted." typed and scanned, then "Bob Hart" marked and replaced.
fn replaced_bob(scratch: &Scratch) -> (Arc<Vault>, String, String, Arc<DocumentSession>) {
    let vault = vault(scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, stored) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &["Ann Lee"],
        "One",
    );
    let (session, _) = reopened(&vault, &stored.id);
    let end = text(&session).len() as u64;
    (session.type_text(TextRange { start: end, end }, " Noted.".into())).unwrap();
    session.end_typing();
    session.scan_edits(None, None).unwrap();
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.");
    (vault, project.id, stored.id, session)
}

/// Saved and reopened, the document shows no wording of Bob and is Ready.
fn saves_ready(vault: &Arc<Vault>, id: &str, session: &DocumentSession, when: &str) {
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(id.into()).unwrap(),
        crate::vault::Readiness::Ready,
        "{when}"
    );
    let (_, opened) = reopened(vault, id);
    assert!(!opened.text.contains("Bob Hart"), "{when}: {}", opened.text);
}

#[test]
fn undo_leaves_an_occurrence_of_a_name_forgotten_since() {
    for elsewhere in [false, true] {
        let when = format!("elsewhere {elsewhere}");
        let scratch = Scratch::new();
        let (vault, project, id, session) = replaced_bob(&scratch);
        let by = if elsewhere {
            self::vault(&scratch)
        } else {
            vault.clone()
        };
        let bob = id_of(&by, &project, "Bob Hart");
        by.forget_name(project.clone(), bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        session.undo().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.", "{when}");
        // The steps before it still undo.
        session.undo().unwrap();
        session.undo().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_2.", "{when}");
        saves_ready(&vault, &id, &session, &when);
    }
}

#[test]
fn redo_leaves_an_occurrence_of_a_name_forgotten_since() {
    for elsewhere in [false, true] {
        let when = format!("elsewhere {elsewhere}");
        let scratch = Scratch::new();
        let (vault, project, id, session) = replaced_bob(&scratch);
        let bob = at(&text(&session), "PERSON_2", 0);
        session.keep(bob, Scope::All).unwrap();
        assert_eq!(text(&session), "PERSON_1 met Bob Hart. Noted.", "{when}");
        session.undo().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.", "{when}");
        let by = if elsewhere {
            self::vault(&scratch)
        } else {
            vault.clone()
        };
        let bob = id_of(&by, &project, "Bob Hart");
        by.forget_name(project.clone(), bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        session.redo().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.", "{when}");
        saves_ready(&vault, &id, &session, &when);
    }
}
