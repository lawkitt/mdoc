//! #1696, part 1: an open document follows a names-table edit made
//! elsewhere, through another handle, when its host calls
//! `DocumentSession::follow_names`. Its edits, its Undo and its
//! `left_off` stay; a Forget writes no wording back (names.md).
use super::*;
use crate::vault::TableName;

fn names(vault: &Vault, project: &str) -> Vec<TableName> {
    vault.project_names(project.into()).unwrap()
}

fn id_of(vault: &Vault, project: &str, wording: &str) -> String {
    (names(vault, project).into_iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap()
        .id
}

/// A Project with one member saved over `names`, opened again from the
/// Vault: the handle, the Project's id, the member's id and its session.
fn opened(
    scratch: &Scratch,
    text: &str,
    names: &[&str],
) -> (Arc<Vault>, String, String, Arc<DocumentSession>) {
    let vault = vault(scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, stored) = saved(&vault, Some(&project.id), text, names, "One");
    let (session, _) = reopened(&vault, &stored.id);
    (vault, project.id, stored.id, session)
}

fn text(session: &DocumentSession) -> String {
    session.snapshot().unwrap().text
}

/// A rename through another handle shows in the open document; its
/// typing since stays, Undo and Redo keep the new alias, and it saves so.
#[test]
fn a_rename_elsewhere_shows_in_an_open_document() {
    let scratch = Scratch::new();
    let (vault, project, id, session) =
        opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    let end = text(&session).len() as u64;
    (session.type_text(TextRange { start: end, end }, " Noted.".into())).unwrap();
    session.end_typing();
    assert!(
        session.follow_names(vault.clone()).unwrap().is_none(),
        "nothing changed yet"
    );
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    let followed = session
        .follow_names(vault.clone())
        .unwrap()
        .expect("the table changed");
    assert_eq!(followed.text, "CLIENT met PERSON_2. Noted.");
    assert!(
        session.follow_names(vault.clone()).unwrap().is_none(),
        "once only"
    );
    session.undo().unwrap();
    assert_eq!(text(&session), "CLIENT met PERSON_2.");
    session.redo().unwrap();
    assert_eq!(text(&session), "CLIENT met PERSON_2. Noted.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.store().document(&id).unwrap().markdown,
        "CLIENT met PERSON_2. Noted."
    );
}

/// Undo across a follow reaches a state written before the rename: it
/// shows the new alias too, and Redo comes back to the followed state.
#[test]
fn undo_across_a_follow_shows_the_new_alias() {
    let scratch = Scratch::new();
    let (vault, project, _, session) = opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee"]);
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    session
        .follow_names(vault.clone())
        .unwrap()
        .expect("the table changed");
    assert_eq!(text(&session), "CLIENT met PERSON_2.");
    session.undo().unwrap();
    assert_eq!(text(&session), "CLIENT met Bob Hart.");
    session.redo().unwrap();
    assert_eq!(text(&session), "CLIENT met PERSON_2.");
    session.undo().unwrap();
    assert_eq!(text(&session), "CLIENT met Bob Hart.");
}

/// A merge elsewhere shows its group's alias; a Forget elsewhere of the
/// name merged in shows that name's own alias again and writes no
/// wording back; a Forget of a name in no group leaves the text as it is.
#[test]
fn a_merge_and_a_forget_elsewhere_show_as_the_table_has_them() {
    let scratch = Scratch::new();
    let (vault, project, _, session) =
        opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    let other = self::vault(&scratch);
    let (ann, lee) = (
        id_of(&other, &project, "Ann Lee"),
        id_of(&other, &project, "Bob Hart"),
    );
    (other.merge_name(project.clone(), lee.clone(), ann.clone())).unwrap();
    session
        .follow_names(vault.clone())
        .unwrap()
        .expect("merged");
    assert_eq!(text(&session), "PERSON_1 met PERSON_1.");
    other.forget_name(project.clone(), lee).unwrap();
    session
        .follow_names(vault.clone())
        .unwrap()
        .expect("forgotten");
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    other.forget_name(project.clone(), ann).unwrap();
    session.follow_names(vault.clone()).unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    assert!(!text(&session).contains("Lee") && !text(&session).contains("Hart"));
}

/// A rename on this handle's own names list follows too, and what the
/// document left off stays left off: it saves Ready with the new alias.
#[test]
fn a_follow_keeps_what_the_document_leaves_off() {
    let scratch = Scratch::new();
    let (vault, project, id, session) = opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee"]);
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    session.save_pending_into_vault(vault.clone()).unwrap();
    session.undo().unwrap();
    session.undo().unwrap();
    assert_eq!(text(&session), "PERSON_1 met Bob Hart.");
    let ann = id_of(&vault, &project, "Ann Lee");
    (vault.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    session
        .follow_names(vault.clone())
        .unwrap()
        .expect("renamed here");
    assert_eq!(text(&session), "CLIENT met Bob Hart.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.store().document(&id).unwrap().markdown,
        "CLIENT met Bob Hart."
    );
    assert_eq!(vault.readiness(id).unwrap(), crate::vault::Readiness::Ready);
}
