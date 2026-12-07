//! #1698 (names-actions.md, Decision 52): Undo or Redo leaves an
//! occurrence of a name forgotten since where it is: replaced, under the
//! forgotten name's own alias, its wording never back in the text.
use super::*;

pub(super) fn id_of(vault: &Vault, project: &str, wording: &str) -> String {
    (vault.project_names(project.into()).unwrap().into_iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap()
        .id
}

pub(super) fn text(session: &DocumentSession) -> String {
    session.snapshot().unwrap().text
}

/// A member of a Project, saved with "Ann Lee" replaced, opened again,
/// " Noted." typed and scanned, then "Bob Hart" marked and replaced.
pub(super) fn replaced_bob(
    scratch: &Scratch,
) -> (Arc<Vault>, String, String, Arc<DocumentSession>) {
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
        forget_group(&by, &project, &bob).unwrap();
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
        forget_group(&by, &project, &bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        session.redo().unwrap();
        assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.", "{when}");
        saves_ready(&vault, &id, &session, &when);
    }
}

fn states(session: &DocumentSession) -> Vec<(String, MentionState)> {
    (session.snapshot().unwrap().mentions.into_iter())
        .map(|m| (m.original, m.state))
        .collect()
}

/// Codex on #1699, missed requirement: saved and reopened right after the
/// Undo, the alias stays, replaced by its forgotten name, with nothing
/// proposed.
#[test]
fn saved_right_after_the_undo_it_reopens_replaced() {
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
        forget_group(&by, &project, &bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        session.undo().unwrap();
        saves_ready(&vault, &id, &session, &when);
        drop(session);
        let (again, opened) = reopened(&vault, &id);
        assert_eq!(opened.text, "PERSON_1 met PERSON_2. Noted.", "{when}");
        assert_eq!(opened.proposed, 0, "{when}");
        let replaced = (states(&again).into_iter()).filter(|(_, s)| *s == MentionState::Replaced);
        assert_eq!(replaced.count(), 2, "{when}");
    }
}

/// Codex on #1699, finding 2: Redo after the Undos keeps every replaced
/// occurrence's record, and the save keeps them by name.
#[test]
fn redo_after_the_undos_keeps_what_is_replaced() {
    let scratch = Scratch::new();
    let (vault, project, id, session) = replaced_bob(&scratch);
    let bob = id_of(&vault, &project, "Bob Hart");
    forget_group(&vault, &project, &bob).unwrap();
    for _ in 0..3 {
        session.undo().unwrap();
    }
    session.redo().unwrap();
    session.redo().unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2. Noted.");
    let replaced = (states(&session).into_iter()).filter(|(_, s)| *s == MentionState::Replaced);
    assert_eq!(replaced.count(), 2);
    saves_ready(&vault, &id, &session, "redo after undos");
}

/// Codex on #1699, finding 1: an earlier edit wider than the occurrence
/// still leaves it replaced when Undo goes back past it.
#[test]
fn undo_past_a_wider_edit_leaves_the_occurrence_replaced() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let (_, stored) = saved(
        &vault,
        Some(&project.id),
        "Ann Lee met Bob Hart.",
        &["Ann Lee"],
        "One",
    );
    let (session, _) = reopened(&vault, &stored.id);
    let wide = at(&text(&session), "Bob Hart.", 0);
    session.type_text(wide, "Bob Hart!".into()).unwrap();
    session.end_typing();
    session.scan_edits(None, None).unwrap();
    let bob = at(&text(&session), "Bob Hart", 0);
    (session.add_selection(bob, Some(Category::Person))).unwrap();
    session.replace(bob, Scope::All).unwrap();
    assert_eq!(text(&session), "PERSON_1 met PERSON_2!");
    let bob = id_of(&vault, &project.id, "Bob Hart");
    forget_group(&vault, &project.id, &bob).unwrap();
    for _ in 0..3 {
        session.undo().unwrap();
        assert!(!text(&session).contains("Bob Hart"), "{}", text(&session));
    }
    assert_eq!(text(&session), "PERSON_1 met PERSON_2.");
}

/// Codex on #1699, finding 3: Keep of an occurrence of a name forgotten
/// writes no wording back; it shows its alias, as a reopened one does.
#[test]
fn keep_of_a_forgotten_name_s_occurrence_shows_its_alias() {
    for undone in [false, true] {
        let when = format!("undone {undone}");
        let scratch = Scratch::new();
        let (vault, project, _, session) = replaced_bob(&scratch);
        let bob = id_of(&vault, &project, "Bob Hart");
        forget_group(&vault, &project, &bob).unwrap();
        if undone {
            session.undo().unwrap();
        }
        let alias = at(&text(&session), "PERSON_2", 0);
        let _ = session.keep(alias, Scope::All);
        assert!(
            !text(&session).contains("Bob Hart"),
            "{when}: {}",
            text(&session)
        );
        // Nor does the kept mention, its menu or the names list (#1732).
        let shown = session.snapshot().unwrap();
        let lists = format!(
            "{:?} {:?} {:?}",
            shown.mentions, shown.identities, shown.kept_identities
        );
        assert!(!lists.contains("Bob Hart"), "{when}: {lists}");
    }
}

/// The mention `session`'s review shows at `range`.
fn mention_at(session: &DocumentSession, range: TextRange) -> Mention {
    (session.snapshot().unwrap().mentions.into_iter())
        .find(|m| m.range == range)
        .unwrap()
}

/// Codex on #1731, P2 4 (#1732): with the document open, a replaced
/// occurrence of a name forgotten since shows its alias in the mention
/// menu, and Adjust Words has no words of it to draft: no wording comes
/// back, and none of its alias becomes one.
#[test]
fn the_menu_of_a_forgotten_name_s_occurrence_shows_its_alias() {
    for elsewhere in [false, true] {
        let when = format!("elsewhere {elsewhere}");
        let scratch = Scratch::new();
        let (vault, project, _, session) = replaced_bob(&scratch);
        let by = if elsewhere {
            self::vault(&scratch)
        } else {
            vault.clone()
        };
        let bob = id_of(&by, &project, "Bob Hart");
        forget_group(&by, &project, &bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        let alias = at(&text(&session), "PERSON_2", 0);
        let mention = mention_at(&session, alias);
        assert_eq!(
            (mention.original.as_str(), mention.state),
            ("PERSON_2", MentionState::Replaced),
            "{when}"
        );
        let before = text(&session);
        assert!(session.fix_words_draft(mention.id).is_err(), "{when}");
        let words = TextRange {
            start: alias.start,
            end: alias.start + "PERSON".len() as u64,
        };
        let action = ReviewAction::FixWords {
            mention: mention.id,
            words,
        };
        assert!(session.review(action).is_err(), "{when}");
        assert_eq!(text(&session), before, "{when}");
    }
}

/// Codex on #1731, P2 4 (#1732): a narrowing in another document erased
/// the wording an open document's replaced occurrence holds (#1717): its
/// menu shows the group's primary wording, the narrowed one.
#[test]
fn the_menu_of_an_occurrence_whose_wording_was_narrowed_away_shows_the_primary() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let wide = ["Mr Ann Lee"];
    let (_, one) = saved(
        &vault,
        Some(&project.id),
        "Mr Ann Lee signed.",
        &wide,
        "One",
    );
    let (_, two) = saved(&vault, Some(&project.id), "Mr Ann Lee paid.", &wide, "Two");
    let (first, _) = reopened(&vault, &one.id);
    let (second, shown) = reopened(&vault, &two.id);
    let mention = mention_at(&second, at(&shown.text, "PERSON_1", 0)).id;
    let draft = second.fix_words_draft(mention).unwrap();
    assert_eq!(draft.snapshot.text, "Mr Ann Lee paid.");
    let words = at(&draft.snapshot.text, "Ann Lee", 0);
    let fixed = (second.review(ReviewAction::FixWords { mention, words })).unwrap();
    assert_eq!(fixed.text, "Mr PERSON_1 paid.");
    let ann = id_of(&vault, &project.id, "Ann Lee");
    let names = vault.project_names(project.id.clone()).unwrap();
    let wordings = (names.iter().find(|n| n.id == ann)).map(|n| n.wordings.clone());
    assert_eq!(wordings, Some(vec!["Ann Lee".to_owned()]));
    let alias = at(&text(&first), "PERSON_1", 0);
    assert_eq!(mention_at(&first, alias).original, "Ann Lee");
    let rows = first.snapshot().unwrap().identities;
    let originals: Vec<_> = rows.iter().map(|r| r.originals.clone()).collect();
    assert_eq!(originals, [["Ann Lee"]]);
    // Keep puts back what the menu and its label name, as a reopen would.
    let _ = first.keep(alias, Scope::All).unwrap();
    assert_eq!(text(&first), "Ann Lee signed.");
    first.undo().unwrap();
    assert_eq!(text(&first), "PERSON_1 signed.");
    // Adjust Words narrows that wording here too.
    let mention = mention_at(&first, alias).id;
    let draft = first.fix_words_draft(mention).unwrap();
    assert_eq!(draft.snapshot.text, "Ann Lee signed.");
    let words = at(&draft.snapshot.text, "Lee", 0);
    let fixed = (first.review(ReviewAction::FixWords { mention, words })).unwrap();
    assert_eq!(fixed.text, "Ann PERSON_1 signed.");
}
