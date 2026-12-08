//! #1732: New alias splits a replaced occurrence off under a wording its
//! table holds now: a Forget since writes no wording back (names.md,
//! `forget`; Decision 16), and nor does a narrowing elsewhere (#1717).
use super::{
    forgotten::{id_of, replaced_bob, text},
    *,
};

fn mention_id(session: &DocumentSession, range: TextRange) -> u64 {
    (session.snapshot().unwrap().mentions.into_iter())
        .find(|m| m.range == range)
        .unwrap()
        .id
}

/// New alias on an occurrence of a name forgotten since is refused, as
/// every other action on a forgotten name is: the text stays, and no name
/// holds the forgotten wording.
#[test]
fn new_alias_on_a_forgotten_name_s_occurrence_writes_no_wording_back() {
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
        let before = text(&session);
        let alias = at(&before, "PERSON_2", 0);
        assert!(session.new_alias(alias).is_err(), "{when}");
        assert_eq!(text(&session), before, "{when}");
        let names = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        assert!(
            !names
                .iter()
                .any(|(_, wordings)| wordings.contains("Bob Hart")),
            "{when}: {names:?}"
        );
    }
}

/// New alias on an occurrence whose wording a narrowing in another
/// document erased: the new name holds the group's primary wording, the
/// one its menu shows, and no name holds the erased one again.
#[test]
fn new_alias_on_an_occurrence_narrowed_elsewhere_holds_the_primary() {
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
    let mention = mention_id(&second, at(&shown.text, "PERSON_1", 0));
    let draft = second.fix_words_draft(mention).unwrap();
    let words = at(&draft.snapshot.text, "Ann Lee", 0);
    let fixed = (second.review(ReviewAction::FixWords { mention, words })).unwrap();
    assert_eq!(fixed.text, "Mr PERSON_1 paid.");
    let owner = || mdoc_vault::Owner::Project(project.id.clone());
    assert_eq!(
        table(&vault, owner()),
        [("PERSON_1".into(), "Ann Lee".into())]
    );
    let alias = at(&text(&first), "PERSON_1", 0);
    first.new_alias(alias).unwrap();
    assert_eq!(text(&first), "PERSON_2 signed.");
    let names = table(&vault, owner());
    assert!(
        !names
            .iter()
            .any(|(_, wordings)| wordings.contains("Mr Ann Lee")),
        "{names:?}"
    );
    assert_eq!(
        names,
        [
            ("PERSON_1".into(), "Ann Lee".into()),
            ("PERSON_2".into(), "Ann Lee".into())
        ]
    );
    // Its replacement refers to the new name's wording: it saves, and
    // reopens as it was.
    first.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(
        vault.readiness(one.id.clone()).unwrap(),
        crate::vault::Readiness::Ready
    );
    let (_, opened) = reopened(&vault, &one.id);
    assert_eq!(opened.text, "PERSON_2 signed.");
}

/// A split by Rename or Category in This one scope (a `Scoped` split, as
/// All is when the scope is not the whole identity) of an occurrence
/// narrowed elsewhere holds the group's primary too, and saves.
#[test]
fn a_scoped_split_of_an_occurrence_narrowed_elsewhere_holds_the_primary() {
    for rename in [true, false] {
        let when = format!("rename {rename}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap();
        let wide = ["Mr Ann Lee"];
        let (_, one) = saved(
            &vault,
            Some(&project.id),
            "Mr Ann Lee signed. Mr Ann Lee left.",
            &wide,
            "One",
        );
        let (_, two) = saved(&vault, Some(&project.id), "Mr Ann Lee paid.", &wide, "Two");
        let (first, _) = reopened(&vault, &one.id);
        let (second, shown) = reopened(&vault, &two.id);
        let mention = mention_id(&second, at(&shown.text, "PERSON_1", 0));
        let draft = second.fix_words_draft(mention).unwrap();
        let words = at(&draft.snapshot.text, "Ann Lee", 0);
        second
            .review(ReviewAction::FixWords { mention, words })
            .unwrap();
        first.follow_names().unwrap();
        let mention = mention_id(&first, at(&text(&first), "PERSON_1", 0));
        let action = if rename {
            ReviewAction::Rename {
                mention,
                scope: Scope::This,
                alias: "CLIENT".into(),
            }
        } else {
            ReviewAction::SetCategory {
                mention,
                scope: Scope::This,
                category: Category::Organization,
            }
        };
        first.review(action).unwrap();
        let owner = mdoc_vault::Owner::Project(project.id.clone());
        let names = table(&vault, owner);
        assert!(
            !names
                .iter()
                .any(|(_, wordings)| wordings.contains("Mr Ann Lee")),
            "{when}: {names:?}"
        );
        first.save_pending_into_vault(vault.clone()).unwrap();
        assert_eq!(
            vault.readiness(one.id.clone()).unwrap(),
            crate::vault::Readiness::Ready,
            "{when}"
        );
    }
}
