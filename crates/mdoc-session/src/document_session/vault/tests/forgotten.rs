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

/// #1996: names only proposed, forgotten in the names list, then the
/// document opened and saved: each is proposed still, and nothing is
/// handed over with them.
#[test]
fn a_proposed_name_forgotten_since_stays_proposed_when_opened() {
    for between in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let names = ["Ann Ray", "Cyd Fox"];
        let letter = session("Ann Ray and Cyd Fox came.", "Letter");
        (letter.join_project(vault.clone(), project.clone())).unwrap();
        propose(&letter, &names);
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        for name in names {
            forget_group(&vault, &project, &id_of(&vault, &project, name)).unwrap();
            if between || name == "Cyd Fox" {
                let (opened, view) = reopened(&vault, &id);
                assert_eq!(view.proposed, 2, "between {between}, {name} forgotten");
                opened.save_into_vault(vault.clone()).unwrap();
                assert!(vault.text_for_ai(id.clone()).is_err());
            }
        }
    }
}

/// #1996: the same while the document is open, and for names marked by
/// hand: still to decide, then replaced and saved as people of their own.
#[test]
fn a_mark_or_a_proposal_of_an_open_document_outlives_a_forget() {
    for marked in [false, true] {
        for reopen in [false, true] {
            let case = format!("marked {marked}, reopen {reopen}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let letter = session("Ann Ray and Cyd Fox met Dan.", "Letter");
            (letter.join_project(vault.clone(), project.clone())).unwrap();
            propose(&letter, &["Dan"]);
            letter.replace_all().unwrap();
            let names = ["Ann Ray", "Cyd Fox"];
            match marked {
                true => names.iter().for_each(|name| {
                    let mark = ReviewAction::Mark {
                        range: at("Ann Ray and Cyd Fox", name, 0),
                        category: Some(Category::Person),
                    };
                    letter.review(mark).unwrap();
                }),
                false => drop(propose(&letter, &names)),
            }
            let id = letter.save_into_vault(vault.clone()).unwrap().id;
            for name in names {
                forget_group(&vault, &project, &id_of(&vault, &project, name)).unwrap();
            }
            let letter = match reopen {
                true => reopened(&vault, &id).0,
                false => letter,
            };
            letter.follow_names().unwrap();
            assert_eq!(letter.snapshot().unwrap().proposed, 2, "{case}");
            letter.save_into_vault(vault.clone()).expect(&case);
            assert!(vault.text_for_ai(id.clone()).is_err(), "{case}");
            letter.replace_all().unwrap();
            letter.save_into_vault(vault.clone()).expect(&case);
            assert!(
                !vault.text_for_ai(id.clone()).unwrap().contains("Ray"),
                "{case}"
            );
            assert_eq!(reopened(&vault, &id).1.mentions.len(), 3, "{case}");
        }
    }
}

/// Not a name on a forgotten name's alias is refused, so the alias stays
/// hers: moved back home, it reads as it did.
#[test]
fn not_a_name_on_a_forgotten_name_s_alias_is_refused() {
    for scope in [Scope::This, Scope::All] {
        let case = format!("{scope:?}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let stored = saved(&vault, None, "Bob Hart left.", &["Bob Hart"], "Letter").1;
        let project = vault.create_project("Lease".into()).unwrap().id;
        let to = |project| vault.move_document(stored.id.clone(), project, vec![]);
        to(Some(project.clone())).unwrap().done().unwrap();
        forget_group(&vault, &project, &id_of(&vault, &project, "Bob Hart")).unwrap();
        let letter = reopened(&vault, &stored.id).0;
        let before = letter.snapshot().unwrap();
        let mention = before.mentions[0].id;
        let refused = letter.review(ReviewAction::NotAName { mention, scope });
        let refused = refused.expect_err(&case).to_string();
        assert_eq!(refused, "This name was forgotten.", "{case}");
        let after = letter.snapshot().unwrap();
        assert_eq!((after.text, after.mentions), (before.text, before.mentions));
        letter.save_into_vault(vault.clone()).expect(&case);
        to(None).unwrap().done().unwrap();
        let home = reopened(&vault, &stored.id).1;
        assert_eq!(home.mentions[0].original, "Bob Hart", "{case}");
    }
}

/// A name that is live with no words, brought by a link alone: its alias
/// is none of them, so Fix the words has nothing to start from.
#[test]
fn fix_the_words_of_a_name_with_none_is_refused() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let [home, lease, third] =
        ["Home", "Lease", "Third"].map(|name| vault.create_project(name.into()).unwrap().id);
    let names = ["Ann Ray", "Bob Cox"];
    let (_, one) = saved(&vault, Some(&home), "Ann Ray met Bob Cox.", &names, "One");
    let names = ["Lee Kim", "Ann Ray"];
    let (_, two) = saved(&vault, Some(&home), "Lee Kim left Ann Ray.", &names, "Two");
    let to = |id: &str, project: &str| {
        (vault
            .move_document(id.into(), Some(project.into()), vec![])
            .unwrap())
        .done()
        .unwrap()
    };
    to(&two.id, &third);
    let [lee, ann] = names.map(|name| id_of(&vault, &third, name));
    vault.merge_name(third, lee, ann).unwrap();
    let (session, _) = reopened(&vault, &two.id);
    let alias = in_order(&session)[1].range;
    session.type_text(alias, "someone".into()).unwrap();
    session.save_into_vault(vault.clone()).unwrap();
    forget_group(&vault, &home, &id_of(&vault, &home, "Ann Ray")).unwrap();
    to(&one.id, &lease);
    to(&two.id, &lease);
    let (session, _) = reopened(&vault, &one.id);
    let mention = in_order(&session)[0].id;
    assert!(session.fix_words_draft(mention).is_err());
}
