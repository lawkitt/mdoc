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
        session.follow_names().unwrap().is_none(),
        "nothing changed yet"
    );
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    let followed = session.follow_names().unwrap().expect("the table changed");
    assert_eq!(followed.text, "CLIENT met PERSON_2. Noted.");
    assert!(session.follow_names().unwrap().is_none(), "once only");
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
    let (_vault, project, _, session) = opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee"]);
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    session.follow_names().unwrap().expect("the table changed");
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
    let (_vault, project, _, session) =
        opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    let other = self::vault(&scratch);
    let (ann, lee) = (
        id_of(&other, &project, "Ann Lee"),
        id_of(&other, &project, "Bob Hart"),
    );
    (other.merge_name(project.clone(), lee.clone(), ann.clone())).unwrap();
    session.follow_names().unwrap().expect("merged");
    assert_eq!(text(&session), "PERSON_1 met PERSON_1.");
    other.forget_name(project.clone(), lee).unwrap();
    session.follow_names().unwrap().expect("forgotten");
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    other.forget_name(project.clone(), ann).unwrap();
    session.follow_names().unwrap();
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
    session.follow_names().unwrap().expect("renamed here");
    assert_eq!(text(&session), "CLIENT met Bob Hart.");
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.store().document(&id).unwrap().markdown,
        "CLIENT met Bob Hart."
    );
    assert_eq!(vault.readiness(id).unwrap(), crate::vault::Readiness::Ready);
}

fn states(session: &DocumentSession) -> Vec<(String, MentionState)> {
    (session.snapshot().unwrap().mentions.into_iter())
        .map(|m| (m.original, m.state))
        .collect()
}

/// Codex on #1697, finding 1: Undo and Redo across a follow keep the
/// replaced occurrences' records, and the save keeps them by name.
#[test]
fn undo_and_redo_across_a_follow_keep_what_is_replaced() {
    let scratch = Scratch::new();
    let (vault, project, id, session) =
        opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
    let end = text(&session).len() as u64;
    (session.type_text(TextRange { start: end, end }, " Noted.".into())).unwrap();
    session.end_typing();
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    session.follow_names().unwrap().expect("renamed");
    session.undo().unwrap();
    session.redo().unwrap();
    let replaced = [
        ("Ann Lee".to_string(), MentionState::Replaced),
        ("Bob Hart".to_string(), MentionState::Replaced),
    ];
    assert_eq!(states(&session), replaced);
    session.save_pending_into_vault(vault.clone()).unwrap();
    drop(session);
    let (again, opened) = reopened(&vault, &id);
    assert_eq!(opened.text, "CLIENT met PERSON_2. Noted.");
    assert_eq!(states(&again), replaced);
}

/// Codex on #1697, finding 5: a correction that changes the text's length
/// moves Undo's and Redo's focus with it.
#[test]
fn a_follow_moves_undo_and_redo_focus() {
    let scratch = Scratch::new();
    let (_vault, project, _, session) = opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee"]);
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    let other = self::vault(&scratch);
    let ann = id_of(&other, &project, "Ann Lee");
    (other.rename_name(project.clone(), ann, "CLIENT".into())).unwrap();
    let followed = session.follow_names().unwrap().expect("renamed");
    assert_eq!(followed.text, "CLIENT met PERSON_2.");
    let focus = |range: Option<TextRange>, text: &str| {
        let range = range.unwrap();
        text[range.start as usize..range.end as usize].to_owned()
    };
    let undo = followed.undo_step.unwrap().range;
    assert_eq!(focus(undo, &followed.text), "PERSON_2");
    session.undo().unwrap();
    let undone = session.snapshot().unwrap();
    assert_eq!(undone.text, "CLIENT met Bob Hart.");
    assert_eq!(
        focus(undone.redo_step.unwrap().range, &undone.text),
        "Bob Hart"
    );
}

/// Codex on #1697, finding 3: names merged here with Same as, then
/// unmerged or the merged-in name forgotten elsewhere, show apart once
/// followed: the table's groups, not the review's, decide.
#[test]
fn a_same_as_here_follows_an_unmerge_or_forget_elsewhere() {
    for forget in [false, true] {
        let scratch = Scratch::new();
        let (vault, project, _, session) =
            opened(&scratch, "Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
        let mentions = session.snapshot().unwrap().mentions;
        let ann = (mentions.iter()).find(|m| m.original == "Ann Lee").unwrap();
        let bob = (mentions.iter())
            .find(|m| m.original == "Bob Hart")
            .unwrap();
        (session.same_as(bob.range, Scope::All, ann.identity.unwrap())).unwrap();
        session.replace_all().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_1.", "forget {forget}");
        let other = self::vault(&scratch);
        let bob = id_of(&other, &project, "Bob Hart");
        match forget {
            false => other.unmerge_name(project.clone(), bob).unwrap(),
            true => other.forget_name(project.clone(), bob).unwrap(),
        }
        session.follow_names().unwrap().expect("the table changed");
        assert_eq!(text(&session), "PERSON_1 met PERSON_2.", "forget {forget}");
        session.save_pending_into_vault(vault.clone()).unwrap();
    }
}
