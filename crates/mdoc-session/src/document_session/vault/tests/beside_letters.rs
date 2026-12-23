//! A known name right beside another script's letters, or its own where no
//! space is written between words (#2082): held back in every document, and
//! cleared by the user.
use super::restored::{ANNA, WAYS, answered, made, sent};
use super::*;
use crate::document_session::ReviewAction;
use crate::{Scope, vault::Readiness};

/// A document of a Project that knows `name` from another one, scanned with
/// nothing found: its session and id.
fn knowing(
    vault: &Arc<Vault>,
    name: &str,
    category: Category,
    text: &str,
) -> (Arc<DocumentSession>, String) {
    let project = vault.create_project("Lease".into()).unwrap().id;
    let known = format!("{name} signed.");
    let first = session(&known, "First");
    first.join_project(vault.clone(), project.clone()).unwrap();
    let found = Candidate {
        range: at(&known, name, 0),
        category,
        score: 0.9,
    };
    first.add_candidates(vec![found]).unwrap();
    first.replace_all().unwrap();
    first.save_into_vault(vault.clone()).unwrap();
    let second = session(text, "Second");
    second.join_project(vault.clone(), project).unwrap();
    second.add_candidates(Vec::new()).unwrap();
    let id = second.save_into_vault(vault.clone()).unwrap().id;
    (second, id)
}

#[test]
fn a_known_name_beside_another_script_waits_for_the_user() {
    use Category::{Email, Person, Phone, Url};
    for (name, category, text) in [
        (ANNA, Person, "契約Anna Petrovaと締結。"),
        ("Tanaka", Person, "замTanakaу передали."),
        ("田中太郎", Person, "マネージャー田中太郎は契約した。"),
        ("王小明", Person, "由王小明签署。"),
        ("김철수", Person, "김철수은 서명했다."),
        ("สมชาย", Person, "ที่ดีสมชายลงนาม"),
        ("03-1234-5678", Phone, "電話03-1234-5678まで。"),
        (
            "a.petrova@example.com",
            Email,
            "連絡a.petrova@example.comまで。",
        ),
        (
            "https://a.example/x",
            Url,
            "詳細はhttps://a.example/xを参照。",
        ),
    ] {
        for clear in [None, Some(Scope::This), Some(Scope::All)] {
            let case = format!("{text} {clear:?}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let (session, id) = knowing(&vault, name, category, text);
            assert!(vault.text_for_ai(id.clone()).is_err(), "{case}");
            let mentions = session.snapshot().unwrap().mentions;
            let [mention] = &mentions[..] else {
                panic!("{case}: {mentions:?}");
            };
            assert_eq!(mention.range, at(text, name, 0), "{case}");
            match clear {
                None => {
                    session.replace(mention.range, Scope::All).unwrap();
                }
                Some(scope) => {
                    let mention = mention.id;
                    let action = ReviewAction::NotAName { mention, scope };
                    session.review(action).unwrap();
                }
            }
            session.save_pending_into_vault(vault.clone()).unwrap();
            assert_eq!(vault.readiness(id.clone()).unwrap(), Readiness::Ready);
            let left = vault.text_for_ai(id).unwrap();
            assert_eq!(left.contains(name), clear.is_some(), "{case}");
        }
    }
}

/// The way round promotion: a reply restored on its page, pasted as a new
/// document of the Project. Its names are asked about, and none leaves.
#[test]
fn a_restored_reply_pasted_as_a_document_is_held_back() {
    for (name, reply) in [
        (ANNA, "契約PERSON_1と締結。"),
        ("田中太郎", "PERSON_1は同意した。"),
        ("Tanaka", "замPERSON_1 подписал."),
    ] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let made = made(&vault, name, reply, WAYS[0]);
        let pasted = answered(&vault, &made.letter, reply);
        assert_eq!(pasted, reply.replace("PERSON_1", name));
        let paste = session(&pasted, "Pasted");
        paste
            .join_project(vault.clone(), made.project.unwrap())
            .unwrap();
        paste.add_candidates(Vec::new()).unwrap();
        let id = paste.save_into_vault(vault.clone()).unwrap().id;
        assert!(vault.text_for_ai(id.clone()).is_err(), "{reply}");
        assert!(sent(&vault, &id).ends_with(reply), "{reply}");
    }
}
