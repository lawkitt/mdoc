//! #1696, part 1: an open document follows a names-table edit made
//! elsewhere, through another handle, when its host calls
//! `DocumentSession::follow_names`. Its edits and its Undo stay; a Forget
//! writes no wording back (names.md).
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

/// A merge elsewhere shows its group's alias; a Forget elsewhere of the
/// group (its root, as a names list asks it, ADR 0130) shows each name's
/// own alias again and writes no wording back.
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
    forget_group(&other, &project, &ann).unwrap();
    session.follow_names().unwrap().expect("forgotten");
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
    assert!(!text(&session).contains("Lee") && !text(&session).contains("Hart"));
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

/// How a letter comes to its name's category.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reaches {
    /// Set in the letter.
    Here,
    /// Changed elsewhere, then followed.
    Followed,
    /// Changed elsewhere, then acted on before a follow.
    Unfollowed,
    /// Changed elsewhere, then opened again.
    Reopened,
}

/// "Maya Bennett met Daniel Bennett. Acme paid." as Replace all leaves it
/// where Maya comes to `categories`, one after another, each as said; with
/// `replaced`, her full name is replaced first.
fn replaced_once_maya_is(replaced: bool, categories: &[(Reaches, Category)]) -> String {
    use crate::document_session::review::Scope;
    let letter = "Maya Bennett met Daniel Bennett. Acme paid.";
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let mut session = session(letter, "Letter");
    (session.join_project(vault.clone(), project.clone())).unwrap();
    let found = [
        ("Maya Bennett", Category::Person),
        ("Acme", Category::Organization),
    ];
    let found = found.map(|(name, category)| Candidate {
        range: at(letter, name, 0),
        category,
        score: 0.9,
    });
    session.add_candidates(found.to_vec()).unwrap();
    let maya = |session: &DocumentSession| {
        (session.snapshot().unwrap().mentions.into_iter())
            .find(|m| m.original == "Maya Bennett")
            .unwrap()
            .id
    };
    if replaced {
        let (mention, scope) = (maya(&session), Scope::This);
        (session.review(ReviewAction::Replace { mention, scope })).unwrap();
    }
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    for (reaches, category) in categories {
        if *reaches == Reaches::Here {
            let set = ReviewAction::SetCategory {
                mention: maya(&session),
                scope: Scope::All,
                category: *category,
            };
            session.review(set).unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
            continue;
        }
        let other = self::vault(&scratch);
        let maya = id_of(&other, &project, "Maya Bennett");
        (other.set_name_category(project.clone(), maya, *category)).unwrap();
        match reaches {
            Reaches::Followed => drop(session.follow_names().unwrap().expect("changed")),
            Reaches::Reopened => session = reopened(&other, &id).0,
            _ => {}
        }
    }
    session.review(ReviewAction::ReplaceAll).unwrap().text
}

/// A name's category changed elsewhere, or here: the surname of someone
/// else with the name's is left to decide, however the letter comes to it
/// and whatever the category, its full name replaced already or not (#2047).
#[test]
fn a_category_changed_elsewhere_leaves_a_doubtful_surname_to_decide() {
    use Category::{Organization, Person};
    let person = "PERSON_1 met Daniel Bennett. ORG_1 paid.";
    let organization = "ORG_2 met Daniel Bennett. ORG_1 paid.";
    for replaced in [false, true] {
        assert_eq!(replaced_once_maya_is(replaced, &[]), person);
        for reaches in [
            Reaches::Here,
            Reaches::Followed,
            Reaches::Unfollowed,
            Reaches::Reopened,
        ] {
            let once = replaced_once_maya_is(replaced, &[(reaches, Organization)]);
            assert_eq!(once, organization, "{reaches:?}, replaced {replaced}");
            let back = [(Reaches::Here, Organization), (reaches, Person)];
            let back = replaced_once_maya_is(replaced, &back);
            assert_eq!(back, person, "{reaches:?} and back, replaced {replaced}");
        }
    }
}

/// An action before a follow takes two names merged elsewhere as the one
/// person the table has them as: Replace all hides both under one alias,
/// Keep on all of one keeps both.
#[test]
fn an_action_before_a_follow_takes_a_merge_made_elsewhere() {
    use crate::document_session::review::Scope;
    let text = "Ann Lee met Bob Hart.";
    let merged_then = |same_handle: bool, action: &dyn Fn(u64) -> ReviewAction| {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let session = session(text, "Letter");
        (session.join_project(vault.clone(), project.clone())).unwrap();
        let ann = propose(&session, &["Ann Lee", "Bob Hart"]).mentions[0].id;
        session.save_into_vault(vault.clone()).unwrap();
        let other = if same_handle {
            vault
        } else {
            self::vault(&scratch)
        };
        let [first, second] = ["Ann Lee", "Bob Hart"].map(|name| id_of(&other, &project, name));
        other.merge_name(project, second, first).unwrap();
        session.review(action(ann)).unwrap();
        session
    };
    for same_handle in [false, true] {
        let replaced = merged_then(same_handle, &|_| ReviewAction::ReplaceAll);
        assert_eq!(self::text(&replaced), "PERSON_1 met PERSON_1.");
    }
    let kept = merged_then(false, &|mention| ReviewAction::Keep {
        mention,
        scope: Scope::All,
    });
    let kept = states(&kept);
    assert!(
        kept.iter().all(|(_, state)| *state == MentionState::Kept),
        "{kept:?}"
    );
}
