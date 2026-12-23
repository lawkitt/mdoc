//! #1980 and #1972: a merge made in a document is one record, its table's.
//! What the user decides while two names are merged reaches every mention
//! of the group, and stays with each mention's own name, so an Unmerge in
//! the names list gives each mention its own person back.
use super::*;
use crate::document_session::Category;
use crate::document_session::review::Scope;
use crate::document_session::snapshot::{Mention, MentionState};
use crate::{
    App,
    review::{Applying, MappingAction, stage},
};

const TEXT: &str = "Ann met Bob and Cy. Ann left.";

/// What is decided on the first Ann while she is merged into Bob.
#[derive(Clone, Copy, Debug, PartialEq)]
enum While {
    Nothing,
    KeepAll,
    KeepThis,
    NotAName,
    Rename,
    Category,
    NewAlias,
    SameAsCy,
}

const EACH: [While; 8] = [
    While::Nothing,
    While::KeepAll,
    While::KeepThis,
    While::NotAName,
    While::Rename,
    While::Category,
    While::NewAlias,
    While::SameAsCy,
];

/// Its mentions in text order: Ann, Bob, Cy, Ann.
fn in_order(view: &ReviewSnapshot) -> Vec<Mention> {
    let mut mentions = view.mentions.clone();
    mentions.sort_by_key(|m| m.range.start);
    mentions
}

/// The id of the name of the Project's table holding `wording`.
fn name_id(vault: &Vault, project: &str, wording: &str) -> String {
    (vault.project_names(project.into()).unwrap().into_iter())
        .find(|n| n.wordings.iter().any(|w| w == wording))
        .unwrap()
        .id
}

fn alias_of(vault: &Vault, project: &str, id: &str) -> String {
    (vault.project_names(project.into()).unwrap().into_iter())
        .find(|n| n.id == id)
        .unwrap()
        .alias
}

/// `made` on the first Ann, which shows as Bob; what it reaches while
/// merged: every mention of the group for All, that one for This.
fn decide(session: &DocumentSession, made: While) {
    let view = session.snapshot().unwrap();
    let m = in_order(&view);
    let (ann, cy) = (m[0].id, m[2].identity.clone().unwrap());
    let action = match made {
        While::Nothing => return,
        While::KeepAll => ReviewAction::Keep {
            mention: ann,
            scope: Scope::All,
        },
        While::KeepThis => ReviewAction::Keep {
            mention: ann,
            scope: Scope::This,
        },
        While::NotAName => ReviewAction::NotAName {
            mention: ann,
            scope: Scope::All,
        },
        While::Rename => ReviewAction::Rename {
            mention: ann,
            scope: Scope::All,
            alias: "CLIENT".into(),
        },
        While::Category => ReviewAction::SetCategory {
            mention: ann,
            scope: Scope::All,
            category: Category::Organization,
        },
        While::NewAlias => ReviewAction::NewAlias { mention: ann },
        While::SameAsCy => ReviewAction::SameAs {
            mention: ann,
            scope: Scope::This,
            target: cy,
        },
    };
    let view = session.review(action).unwrap();
    let m = in_order(&view);
    let group = [0, 1, 3];
    match made {
        While::KeepAll => {
            assert!(
                group.iter().all(|at| m[*at].state == MentionState::Kept),
                "{m:?}"
            );
        }
        While::NotAName => {
            let left: Vec<_> = m.iter().map(|m| m.original.as_str()).collect();
            assert_eq!(left, ["Cy"]);
        }
        While::Rename => {
            assert!(
                group
                    .iter()
                    .all(|at| m[*at].alias.as_deref() == Some("CLIENT")),
                "{m:?}"
            );
        }
        While::Category => {
            let organization = |at: &usize| m[*at].category == Category::Organization;
            assert!(group.iter().all(organization), "{m:?}");
        }
        _ => {}
    }
}

/// Ann merged into Bob here, `made` while merged, a save, perhaps a
/// reopen, then Ann unmerged in the names list and followed, and every
/// mention left replaced: each is its own person.
fn unmerged_after(replaced: bool, reopen: bool, made: While) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let session = session(TEXT, "Letter");
    session
        .join_project(vault.clone(), project.clone())
        .unwrap();
    let mut view = propose(&session, &["Ann", "Bob", "Cy"]);
    if replaced {
        view = session.replace_all().unwrap();
    }
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    let [ann, bob, cy] = ["Ann", "Bob", "Cy"].map(|w| name_id(&vault, &project, w));
    let link = ReviewAction::Link {
        from: nth(&view, "Ann", 0).1,
        into: nth(&view, "Bob", 0).1,
    };
    let view = session.review(link).unwrap();
    let bob_alias = alias_of(&vault, &project, &bob);
    let shown: Vec<_> = in_order(&view).iter().map(|m| m.alias.clone()).collect();
    assert_eq!(
        shown[0],
        Some(bob_alias.clone()),
        "{made:?}: the merge shows"
    );
    decide(&session, made);
    session.save_into_vault(vault.clone()).unwrap();
    let session = if reopen {
        reopened(&vault, &id).0
    } else {
        session
    };
    vault.unmerge_name(project.clone(), ann.clone()).unwrap();
    session.follow_names().unwrap();
    for m in in_order(&session.snapshot().unwrap()) {
        if m.state == MentionState::Kept {
            let replace = ReviewAction::Replace {
                mention: m.id,
                scope: Scope::This,
            };
            session.review(replace).unwrap();
        }
    }
    let view = session.replace_all().unwrap();
    session.save_into_vault(vault.clone()).expect("the save");
    let alias = |id: &str| alias_of(&vault, &project, id);
    let own = [alias(&ann), alias(&bob), alias(&cy), alias(&ann)];
    let m = in_order(&view);
    let case = format!(
        "{made:?}, replaced {replaced}, reopened {reopen}: {}",
        view.text
    );
    if made == While::NotAName {
        assert_eq!(m.len(), 1, "{case}");
        assert_eq!(
            &view.text[m[0].range.start as usize..m[0].range.end as usize],
            own[2]
        );
        return;
    }
    assert_eq!(m.len(), 4, "{case}");
    for (at, mention) in m.iter().enumerate() {
        assert_eq!(mention.state, MentionState::Replaced, "{case}");
        let shown = &view.text[mention.range.start as usize..mention.range.end as usize];
        match (made, at) {
            (While::SameAsCy, 0) => assert_eq!(shown, own[2], "{case}"),
            (While::NewAlias, 0) => assert!(!own.contains(&shown.to_owned()), "{case}"),
            _ => assert_eq!(shown, own[at], "{case}"),
        }
    }
    // Ann's words went into no other person's name.
    let names = vault.project_names(project.clone()).unwrap();
    let ann_held = |n: &&crate::vault::TableName| n.wordings.iter().any(|w| w == "Ann");
    let holders: Vec<_> = names
        .iter()
        .filter(ann_held)
        .map(|n| n.id.clone())
        .collect();
    assert!(!holders.contains(&bob), "{case}: {names:?}");
    assert_eq!(
        holders.contains(&cy),
        made == While::SameAsCy,
        "{case}: {names:?}"
    );
}

#[test]
fn what_is_decided_while_merged_stays_with_each_person_after_an_unmerge() {
    for made in EACH {
        for replaced in [false, true] {
            unmerged_after(replaced, false, made);
        }
    }
}

#[test]
fn what_is_decided_while_merged_stays_with_each_person_after_a_reopen() {
    for made in EACH {
        for replaced in [false, true] {
            unmerged_after(replaced, true, made);
        }
    }
}

/// Each mention of `view`, in text order, shows `own`: its alias, and for a
/// replaced one the text holds it.
fn each_shows(view: &ReviewSnapshot, own: &[String], case: &str) {
    let m = in_order(view);
    assert_eq!(m.len(), own.len(), "{case}: {view:?}");
    for (mention, own) in m.iter().zip(own) {
        assert_eq!(mention.alias.as_ref(), Some(own), "{case}: {}", view.text);
        if mention.state == MentionState::Replaced {
            let shown = &view.text[mention.range.start as usize..mention.range.end as usize];
            assert_eq!(shown, own, "{case}");
        }
    }
}

/// Undo of a merge made here shows each person as before at once: text,
/// aliases and people, also after another change was followed between,
/// and the same after a save and a reopen.
#[test]
fn undo_of_a_merge_made_here_gives_each_its_person_at_once() {
    for replaced in [false, true] {
        for follow in [false, true] {
            let case = format!("replaced {replaced}, a follow between {follow}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let session = session(TEXT, "Letter");
            session
                .join_project(vault.clone(), project.clone())
                .unwrap();
            let mut view = propose(&session, &["Ann", "Bob", "Cy"]);
            if replaced {
                view = session.replace_all().unwrap();
            }
            let id = session.save_into_vault(vault.clone()).unwrap().id;
            let [ann, bob, cy] = ["Ann", "Bob", "Cy"].map(|w| name_id(&vault, &project, w));
            let link = ReviewAction::Link {
                from: nth(&view, "Ann", 0).1,
                into: nth(&view, "Bob", 0).1,
            };
            session.review(link).unwrap();
            if follow {
                vault
                    .rename_name(project.clone(), cy.clone(), "WITNESS".into())
                    .unwrap();
                session.follow_names().unwrap();
            }
            let view = session.undo().unwrap();
            let own = [&ann, &bob, &cy, &ann].map(|id| alias_of(&vault, &project, id));
            each_shows(&view, &own, &case);
            let people: Vec<_> = in_order(&view).iter().map(|m| m.identity.clone()).collect();
            assert_eq!(people[0], people[3], "{case}");
            assert_ne!(people[0], people[1], "{case}");
            session.save_into_vault(vault.clone()).unwrap();
            let (_, again) = reopened(&vault, &id);
            each_shows(&again, &own, &format!("{case}, reopened"));
        }
    }
}

/// Two names merged in the names list, and a document that knows only one
/// of them: its mention shows the group's alias while they are one, and
/// its own after the Unmerge.
#[test]
fn a_document_that_knows_one_of_two_merged_names_follows_their_unmerge() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    saved(
        &vault,
        Some(&project),
        "Ann met Bob.",
        &["Ann", "Bob"],
        "First",
    );
    let [ann, bob] = ["Ann", "Bob"].map(|w| name_id(&vault, &project, w));
    vault
        .merge_name(project.clone(), ann.clone(), bob.clone())
        .unwrap();
    let session = session("Ann left.", "Second");
    let view = session
        .join_project(vault.clone(), project.clone())
        .unwrap();
    let bob_alias = alias_of(&vault, &project, &bob);
    each_shows(
        &view,
        std::slice::from_ref(&bob_alias),
        "proposed while merged",
    );
    let view = session.replace_all().unwrap();
    each_shows(&view, &[bob_alias], "replaced while merged");
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    vault.unmerge_name(project.clone(), ann.clone()).unwrap();
    session.follow_names().unwrap();
    let own = [alias_of(&vault, &project, &ann)];
    each_shows(&session.snapshot().unwrap(), &own, "unmerged");
    session.save_into_vault(vault.clone()).unwrap();
    each_shows(&reopened(&vault, &id).1, &own, "reopened");
}

/// Ann was merged into Bob here and unmerged in the names list, and the
/// letter has not followed yet: it still shows her as Bob. Picking the
/// category he has already is a step on the phones all the same, since the
/// mention's words leave Ann's name for his; once nothing was unmerged, it is
/// none. On the desktop it is none either way (line 38 of #1963's list).
#[test]
fn a_category_picked_again_is_a_step_only_after_an_unmerge_elsewhere() {
    for unmerged in [true, false] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let letter = session("Ann met Bob. Ann left.", "Letter");
        (letter.join_project(vault.clone(), project.clone())).unwrap();
        let view = propose(&letter, &["Ann", "Bob"]);
        letter.save_into_vault(vault.clone()).unwrap();
        let (from, into) = (nth(&view, "Ann", 0).1, nth(&view, "Bob", 0).1);
        letter.review(ReviewAction::Link { from, into }).unwrap();
        letter.review(ReviewAction::ReplaceAll).unwrap();
        letter.save_into_vault(vault.clone()).unwrap();
        if unmerged {
            let ann = name_id(&vault, &project, "Ann");
            vault.unmerge_name(project, ann).unwrap();
        }
        let shown = in_order(&letter.snapshot().unwrap()).swap_remove(0);
        // The desktop's rule, on the same review.
        if let Some(document) = letter.lock_document().as_mut() {
            let shown = &mut document.review;
            let bob = shown.review.applied()[0].step.clone();
            let again = MappingAction::Category(bob.identity, bob.category);
            let nothing = &Applying::Nothing;
            let step = stage(
                App::Desktop,
                &mut shown.review,
                &shown.text,
                &again,
                nothing,
                &[],
            );
            assert!(step.unwrap().is_none(), "unmerged elsewhere: {unmerged}");
        }
        let again = ReviewAction::SetCategory {
            mention: shown.id,
            scope: Scope::All,
            category: shown.category,
        };
        let undo = letter.review(again).unwrap().undo_step.unwrap().kind;
        let step = undo == crate::document_session::StepKind::Category;
        assert_eq!(step, unmerged, "{undo:?}");
    }
}
