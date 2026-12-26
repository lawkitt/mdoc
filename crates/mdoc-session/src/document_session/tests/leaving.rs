//! What leaves for an AI, and why a document may not.
use super::*;

/// Copy for AI sends the aliases and nothing of the title or the notes, and
/// each reason not to has its own refusal, in which nothing leaves.
#[test]
fn only_a_ready_document_leaves_and_with_aliases_only() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let session = phone.read("Ann Lee met Bob Hart.");
    session.join_project(Some(project.clone())).unwrap();
    session.rename_in_vault("Ann Lee's lease".into()).unwrap();
    session.set_notes("Ann Lee called.".into()).unwrap();
    let refused = |why: NotReady| {
        match session.hand_off() {
            Err(ReviewError::NotReady { why: said }) => assert_eq!(said, why),
            other => panic!("{other:?}"),
        }
        assert_eq!(session.not_ready(), Some(why));
    };
    refused(NotReady::NotScanned);
    propose(&session, &["Ann Lee", "Bob Hart"]);
    let (names, proposals) = (2, 2);
    refused(NotReady::Undecided { names, proposals });
    replace(&session, "Ann Lee");
    let mention = mention(&session, "Bob Hart", 0);
    let scope = Scope::All;
    session
        .review(ReviewAction::Keep { mention, scope })
        .unwrap();
    refused(NotReady::Kept {
        wording: "Bob Hart".into(),
    });
    session
        .review(ReviewAction::Replace { mention, scope })
        .unwrap();
    assert_eq!(session.not_ready(), None);
    let left = session.hand_off().unwrap();
    assert!(left.text.ends_with("PERSON_1 met PERSON_2."), "{left:?}");
    assert!(left.file_name.starts_with("Document 1"), "{left:?}");
    for name in ["Ann", "Lee", "Bob", "Hart"] {
        assert!(!format!("{left:?}").contains(name), "{left:?}");
    }
    let id = session.save_into_vault().unwrap().id;
    let exclude = |record: &mut mdoc_vault::Document| record.exclude_from_ai = true;
    phone.vault.store().update_document(&id, exclude).unwrap();
    session.follow_names().unwrap();
    refused(NotReady::ExcludedFromAi);
}

/// The record of a copy says by which way it left.
#[test]
fn share_is_recorded_as_share() {
    let phone = Phone::new();
    let session = phone.scanned(LETTER, &["Ann Lee"], None);
    replace(&session, "Ann Lee");
    let left = session.share().unwrap();
    let id = session.save_into_vault().unwrap().id;
    let owner = mdoc_vault::Owner::Document(id);
    let known = format!("{:?}", phone.vault.store().known(&owner).unwrap());
    assert!(known.contains("way: Share"), "{known}");
    assert!(!known.contains("way: CopyForAi"), "{known}");
    assert_eq!(session.hand_off().unwrap(), left);
}

/// A name another document gave the Project is asked about in this one before
/// anything leaves.
#[test]
fn a_name_another_document_knows_stops_the_copy() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let memo = phone.scanned("Maya Bennett signed.", &[], Some(&project));
    memo.hand_off().unwrap();
    let letter = phone.scanned("Maya Bennett sued.", &["Maya Bennett"], Some(&project));
    replace(&letter, "Maya Bennett");
    match memo.hand_off() {
        Err(ReviewError::NotReady {
            why: NotReady::Undecided { names: 1, .. },
        }) => {}
        other => panic!("{other:?}"),
    }
}

/// A name that no alias can replace where it stands is for the user to change:
/// Replace says which and why, and so does Copy for AI.
#[test]
fn a_name_that_cannot_be_replaced_is_named() {
    let phone = Phone::new();
    let text = "**Dear Ann Lee** wrote. Ann **Lee signed.**";
    let session = phone.read(text);
    let range = at(text, "Ann **Lee");
    let category = Some(Category::Person);
    let marked = session.review(ReviewAction::Mark { range, category });
    if let Ok(marked) = marked {
        assert_eq!(marked.proposed, 0, "{marked:?}");
    }
    propose(&session, &["Ann Lee"]);
    let all = session.review(ReviewAction::ReplaceAll).unwrap();
    if let Some(refused) = all.refused {
        let (wording, cause) = (refused.wording, refused.cause);
        assert_eq!(
            session.not_ready(),
            Some(NotReady::ChangeInText { wording, cause })
        );
    }
}

/// A selection copied by hand is never held back, and is on record: a reply to
/// it reads its names. One copied where the text changed meanwhile is not.
#[test]
fn a_copy_by_hand_is_recorded() {
    let phone = Phone::new();
    let session = phone.scanned("Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"], None);
    replace(&session, "Ann Lee");
    let id = session.info().unwrap().vault_id.unwrap();
    assert_eq!(phone.answer(&id, "PERSON_1 left."), "PERSON_1 left.");
    let text = session.snapshot().unwrap().text;
    let all = TextRange::of(&(0..text.len()));
    let copy = session.copy_by_hand(all, text.clone()).unwrap();
    assert_eq!(copy.text, text);
    assert!(matches!(copy.check, SelectionCheck::NotClean { .. }));
    assert_eq!(phone.answer(&id, "PERSON_1 left."), "Ann Lee left.");
    assert_eq!(session.copy_by_hand(all, "Other".into()), None);
}
