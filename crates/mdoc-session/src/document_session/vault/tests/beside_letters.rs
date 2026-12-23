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
        // Full-width characters, as most Japanese contracts have.
        ("田中太郎", Person, "第１条（契約）田中太郎は同意した。"),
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

/// A lone word of a longer name is proposed by no review, so the refusal
/// names it and says to mark it by hand, which clears it (#2017); before a
/// digit, where its alias would name someone else, to put a space first.
#[test]
fn a_lone_word_of_a_known_name_says_what_to_do() {
    use crate::leaving::{InTextCause, WrittenOutRemedy, written_out_remedy};
    for (name, word, text, space) in [
        (ANNA, "Petrova", "Petrova signed.", ""),
        (ANNA, "Petrova", "Petrovaは同意した。", ""),
        ("タナカ 太郎", "タナカ", "タナカ1は同意した。", " "),
    ] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let (session, id) = knowing(&vault, name, Category::Person, text);
        let said = |cause| {
            let remedy = written_out_remedy(vault.store(), &id);
            let wording = word.into();
            let expected = WrittenOutRemedy::EditText { wording, cause };
            assert_eq!(remedy, Some(expected), "{text}");
        };
        if !space.is_empty() {
            said(InTextCause::RunsOn);
            let end = word.len() as u64;
            let gap = TextRange { start: end, end };
            session.type_text(gap, space.into()).unwrap();
            session.add_candidates(Vec::new()).unwrap();
            session.save_into_vault(vault.clone()).unwrap();
        }
        said(InTextCause::Other);
        let place = at(text, word, 0);
        session
            .add_selection(place, Some(Category::Person))
            .unwrap();
        session.replace(place, Scope::All).unwrap();
        session.save_pending_into_vault(vault.clone()).unwrap();
        assert_eq!(vault.readiness(id.clone()).unwrap(), Readiness::Ready);
    }
}

/// Hide name takes the name selected, not the whole run of letters it stands
/// in. One letter beside its own script, which no review would show again,
/// is refused, never taken in silence.
#[test]
fn hide_name_takes_only_the_name_selected() {
    for (name, text, left) in [
        ("田中太郎", "田中太郎は契約した。", "PERSON_1は契約した。"),
        ("Petrova", "契約Petrovaと締結。", "契約PERSON_1と締結。"),
        ("김철수", "김철수은 서명했다.", "PERSON_1은 서명했다."),
        ("林", "林さんは同意した。", "PERSON_1さんは同意した。"),
    ] {
        let session = session(text, "Letter");
        session.add_candidates(Vec::new()).unwrap();
        let place = at(text, name, 0);
        assert_eq!(session.hide_target(place).unwrap().range, place, "{text}");
        session
            .add_selection(place, Some(Category::Person))
            .unwrap();
        session.replace_all().unwrap();
        assert_eq!(session.snapshot().unwrap().text, left);
    }
    let text = "王先生签署。";
    let session = session(text, "Letter");
    session.add_candidates(Vec::new()).unwrap();
    let mark = session.add_selection(at(text, "王", 0), Some(Category::Person));
    assert!(mark.is_err());
    session
        .add_selection(at(text, "王先生", 0), Some(Category::Person))
        .unwrap();
    session.replace_all().unwrap();
    assert_eq!(session.snapshot().unwrap().text, "PERSON_1签署。");
}

/// Hidden right after a digit, a name comes back in the answer, and an alias
/// the document's own text spells there is given to no one else.
#[test]
fn a_name_right_after_a_digit_comes_back() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "第3田中太郎は同意した。";
    let (_, id) = knowing(&vault, "田中太郎", Category::Person, text);
    assert!(sent(&vault, &id).ends_with("第3PERSON_1は同意した。"));
    assert_eq!(answered(&vault, &id, "第3PERSON_1は同意した。"), text);

    let session = session("第3PERSON_1 met Bob Hart.", "Letter");
    let bob = at("第3PERSON_1 met Bob Hart.", "Bob Hart", 0);
    session.add_selection(bob, Some(Category::Person)).unwrap();
    session.replace_all().unwrap();
    let left = session.snapshot().unwrap().text;
    assert_eq!(left, "第3PERSON_1 met PERSON_2.");
}

/// Hidden before a note mark, a name comes back in the answer.
#[test]
fn a_name_with_a_note_mark_comes_back() {
    for (name, text) in [
        ("Tanaka", "Tanaka¹ agreed."),
        ("田中太郎", "田中太郎²は同意した。"),
    ] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let (_, id) = knowing(&vault, name, Category::Person, text);
        let left = text.replace(name, "PERSON_1");
        assert!(sent(&vault, &id).ends_with(&left), "{text}");
        assert_eq!(answered(&vault, &id, &left), text);
    }
}

/// Two names with nothing between them, as a company and its director in
/// Japanese, both come back.
#[test]
fn names_side_by_side_come_back() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let names = ["株式会社エルム", "田中太郎"];
    let known = "株式会社エルム、田中太郎。";
    super::saved(&vault, Some(&project), known, &names, "People");
    let text = "株式会社エルム田中太郎は署名した。";
    let session = session(text, "Letter");
    session.join_project(vault.clone(), project).unwrap();
    session.add_candidates(Vec::new()).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    let left = "PERSON_1PERSON_2は署名した。";
    assert!(sent(&vault, &id).ends_with(left));
    assert_eq!(answered(&vault, &id, left), text);
}
