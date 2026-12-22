//! A document mdoc made by restoring an AI's text: each name it put back
//! stays to decide, whatever letters stand beside it (#2082).
use super::*;
use crate::document_session::selection::SelectionCheck;
use crate::vault::Readiness;
use mdoc_vault::{Exit, NewDelivery, SharedFrom};

const ANNA: &str = "Anna Petrova";

/// How a restored text becomes a document.
#[derive(Clone, Copy, Debug)]
enum By {
    /// Promote to Document, of a reply saved in a Project or Unfiled.
    Promote { filed: bool },
    /// A connected app's answer, landed as a document.
    Delivery,
}

const WAYS: [By; 3] = [
    By::Promote { filed: true },
    By::Promote { filed: false },
    By::Delivery,
];

/// `name` replaced in a letter that left for an AI, whose answer `reply`
/// became a document: its id.
fn made(vault: &Arc<Vault>, name: &str, reply: &str, by: By) -> String {
    let filed = !matches!(by, By::Promote { filed: false });
    let project = filed.then(|| vault.create_project("Lease".into()).unwrap().id);
    let letter = format!("{name} signed.");
    let (_, letter) = saved(vault, project.as_deref(), &letter, &[name], "Letter");
    let store = vault.store();
    if let (By::Delivery, Some(project)) = (by, &project) {
        let read = store.text_for_ai_in(project, &letter.id).unwrap();
        let text = read.checked.unwrap().markdown;
        let exit = Exit::Connector {
            project,
            app: "Claude",
            document: &letter.id,
            part: None,
            at: read.at,
            text: &text,
            request: None,
        };
        store.exit(exit).unwrap();
        let delivery = NewDelivery {
            read: vec![letter.id],
            title: None,
            app: "Claude".into(),
            markdown: reply.into(),
            as_document: true,
        };
        return store
            .deliver_in(project, delivery)
            .unwrap()
            .document
            .unwrap();
    }
    vault.text_for_ai(letter.id.clone()).unwrap();
    let from = SharedFrom::Document(letter.id);
    let reply = store
        .save_shared_reply(&from, "Reply".into(), None, reply.into())
        .unwrap();
    store.promote_reply(&reply.id).unwrap().id
}

fn states(session: &DocumentSession) -> Vec<(String, MentionState)> {
    (session.snapshot().unwrap().mentions.into_iter())
        .map(|m| (m.original, m.state))
        .collect()
}

fn proposed(name: &str) -> Vec<(String, MentionState)> {
    vec![(name.to_string(), MentionState::Proposed)]
}

/// The name goes to no AI while it is to decide, and then as its alias.
#[test]
fn a_restored_name_beside_other_letters_never_leaves_undecided() {
    let replies = [
        (ANNA, "契約PERSON_1と締結。", "契約PERSON_1と締結。"),
        (ANNA, "由PERSON_1签署。", "由PERSON_1签署。"),
        ("Tanaka", "PERSON_1は同意した。", "PERSON_1は同意した。"),
        ("Tanaka", "замPERSON_1 подписал.", "замPERSON_1 подписал."),
        ("Tanaka", "PERSON_1у передали.", "PERSON_1у передали."),
        ("田中太郎", "PERSON_1は同意した。", "PERSON_1は同意した。"),
        ("Петров", "PERSON_1は同意した。", "PERSON_1は同意した。"),
        ("Acme Inc.", "契約PERSON_1.", "契約PERSON_1"),
        (ANNA, "PERSON_1 agreed.", "PERSON_1 agreed."),
    ];
    for (name, reply, sent) in replies {
        for by in WAYS {
            let case = format!("{name} | {reply} | {by:?}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let id = made(&vault, name, reply, by);
            assert!(vault.text_for_ai(id.clone()).is_err(), "{case}");

            let (session, _) = reopened(&vault, &id);
            assert_eq!(states(&session), proposed(name), "{case}");
            // A scan that finds nothing of its own, twice.
            for _ in 0..2 {
                session.add_candidates(Vec::new()).unwrap();
                assert_eq!(states(&session), proposed(name), "{case}");
            }
            session.save_pending_into_vault(vault.clone()).unwrap();
            assert!(vault.text_for_ai(id.clone()).is_err(), "{case}");

            session.replace_all().unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
            assert_eq!(vault.readiness(id.clone()).unwrap(), Readiness::Ready);
            let text = vault.text_for_ai(id).unwrap();
            assert!(
                text.ends_with(sent) && !text.contains(name),
                "{case}: {text}"
            );
        }
    }
}

/// It stays to decide through typing elsewhere, a save, Undo and Redo.
#[test]
fn a_restored_name_stays_to_decide_through_edits_and_saves() {
    for by in WAYS {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let id = made(&vault, ANNA, "契約PERSON_1と締結。", by);
        let (session, _) = reopened(&vault, &id);
        session.add_candidates(Vec::new()).unwrap();
        for text in ["甲は", "\n\n"] {
            let start = TextRange { start: 0, end: 0 };
            session.type_text(start, text.into()).unwrap();
            session.end_typing();
            session.discover().unwrap();
            assert_eq!(states(&session), proposed(ANNA), "{by:?}");
        }
        session.undo().unwrap();
        session.redo().unwrap();
        assert_eq!(states(&session), proposed(ANNA), "{by:?}");
        session.save_pending_into_vault(vault.clone()).unwrap();
        let (session, _) = reopened(&vault, &id);
        session.add_candidates(Vec::new()).unwrap();
        assert_eq!(states(&session), proposed(ANNA), "{by:?}");

        session.replace_all().unwrap();
        session.undo().unwrap();
        assert_eq!(states(&session), proposed(ANNA), "{by:?}");
        session.save_pending_into_vault(vault.clone()).unwrap();
        assert!(vault.text_for_ai(id.clone()).is_err(), "{by:?}");
        session.redo().unwrap();
        let text = session.snapshot().unwrap().text;
        assert_eq!(text, "\n\n甲は契約PERSON_1と締結。", "{by:?}");
    }
}

/// And through a move, into a Project and out of one.
#[test]
fn a_restored_name_stays_to_decide_where_it_moves() {
    for by in WAYS {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let id = made(&vault, ANNA, "契約PERSON_1と締結。", by);
        let other = vault.create_project("Other".into()).unwrap().id;
        // Someone else has the number there.
        saved(
            &vault,
            Some(&other),
            "Bob Hart paid.",
            &["Bob Hart"],
            "Paid",
        );
        for to in [Some(other.clone()), None] {
            vault.move_document(id.clone(), to, vec![]).unwrap();
            let (session, _) = reopened(&vault, &id);
            session.add_candidates(Vec::new()).unwrap();
            assert_eq!(states(&session), proposed(ANNA), "{by:?}");
            session.save_pending_into_vault(vault.clone()).unwrap();
            assert!(vault.text_for_ai(id.clone()).is_err(), "{by:?}");
        }
    }
}

/// Keep and Not a name decide it as they do any name.
#[test]
fn a_restored_name_marked_not_a_name_is_decided() {
    for by in WAYS {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let id = made(&vault, ANNA, "契約PERSON_1と締結。", by);
        let (session, _) = reopened(&vault, &id);
        let mention = session.add_candidates(Vec::new()).unwrap().mentions[0].id;
        let scope = Scope::This;
        (session.review(ReviewAction::NotAName { mention, scope })).unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        let (session, _) = reopened(&vault, &id);
        session.add_candidates(Vec::new()).unwrap();
        assert_eq!(states(&session), [], "{by:?}");
        assert_eq!(vault.readiness(id.clone()).unwrap(), Readiness::Ready);
    }
    // A Keep is enough only while Unfiled (#1429).
    for filed in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let id = made(&vault, ANNA, "契約PERSON_1と締結。", By::Promote { filed });
        let (session, _) = reopened(&vault, &id);
        let range = session.add_candidates(Vec::new()).unwrap().mentions[0].range;
        session.keep(range, Scope::All).unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        let ready = vault.readiness(id.clone()).unwrap() == Readiness::Ready;
        assert_eq!(ready, !filed);
    }
}

/// Where no proposal can stand, as in a link's address over the name's own
/// `*`, the text still does not leave.
#[test]
fn a_restored_name_no_review_can_propose_keeps_its_text_here() {
    const STAR: &str = "Star *Trade";
    for by in WAYS {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let reply = "[契約](https://a.example/契約PERSON_1と)";
        let id = made(&vault, STAR, reply, by);
        let text = vault.store().document(&id).unwrap().markdown;
        assert!(text.contains(STAR));
        let (session, _) = reopened(&vault, &id);
        session.add_candidates(Vec::new()).unwrap();
        session.replace_all().unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        assert!(vault.text_for_ai(id).is_err(), "{by:?}");
        // Nor does a copy of a selection of it pass as clean.
        let all = TextRange {
            start: 0,
            end: session.snapshot().unwrap().text.len() as u64,
        };
        let checked = session.check_selection(vault, all).unwrap();
        assert_ne!(checked, SelectionCheck::Clean, "{by:?}");
    }
}

/// Typing right against it, or a find of only a part of it, leaves it whole.
#[test]
fn a_restored_name_stays_whole_beside_new_text_and_smaller_finds() {
    for by in WAYS {
        for typed in ["様", "s", " "] {
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let id = made(&vault, ANNA, "契約PERSON_1と締結。", by);
            let (session, view) = reopened(&vault, &id);
            let TextRange { start, end } = at(&view.text, ANNA, 0);
            for at in [end, start] {
                let at = TextRange { start: at, end: at };
                session.type_text(at, typed.into()).unwrap();
                session.end_typing();
            }
            session.discover().unwrap();
            assert_eq!(states(&session), proposed(ANNA), "{by:?} {typed}");
        }
        for found in ["Petrova", "契約Anna"] {
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let id = made(&vault, ANNA, "契約PERSON_1と締結。", by);
            let (session, _) = reopened(&vault, &id);
            propose(&session, &[found]);
            assert_eq!(states(&session), proposed(ANNA), "{by:?} {found}");
        }
    }
}

/// A Forget or a rename in the Project before it is first opened leaves
/// nothing of it decided, and Replace of one place decides that one.
#[test]
fn a_restored_name_changed_in_its_project_stays_to_decide() {
    for by in [By::Promote { filed: true }, By::Delivery] {
        for forget in [false, true] {
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let id = made(&vault, ANNA, "契約PERSON_1と、PERSON_1は同意。", by);
            let project = vault.store().document(&id).unwrap().project.unwrap();
            let anna = vault.project_names(project.clone()).unwrap()[0].id.clone();
            match forget {
                true => forget_group(&vault, &project, &anna).unwrap(),
                false => (vault.rename_name(project, anna, "BUYER".into())).unwrap(),
            }
            let (session, view) = reopened(&vault, &id);
            session.add_candidates(Vec::new()).unwrap();
            assert_eq!(states(&session), [proposed(ANNA), proposed(ANNA)].concat());
            (session.replace(at(&view.text, ANNA, 0), Scope::This)).unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
            assert!(vault.text_for_ai(id.clone()).is_err(), "{by:?} {forget}");
            session.replace_all().unwrap();
            session.save_pending_into_vault(vault.clone()).unwrap();
            let text = vault.text_for_ai(id).unwrap();
            assert!(!text.contains(ANNA), "{by:?} {forget}: {text}");
        }
    }
}
