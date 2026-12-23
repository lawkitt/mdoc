//! #1983: a reopen changes nothing by itself: a Keep stays kept, and
//! stays its person's. A move into a Project asks it again there.
use super::*;
use crate::document_session::review::Scope;
use crate::document_session::snapshot::MentionState;

/// Each mention in text order: its wording, its state and the alias of
/// the person it belongs to.
fn people(view: &ReviewSnapshot) -> Vec<(String, MentionState, Option<String>)> {
    let mut mentions = view.mentions.clone();
    mentions.sort_by_key(|m| m.range.start);
    let alias = |id: Option<String>| {
        let rows = view.identities.iter().chain(&view.kept_identities);
        id.and_then(|id| {
            rows.clone()
                .find(|row| row.id == id)
                .map(|row| row.alias.clone())
        })
    };
    (mentions.into_iter())
        .map(|m| (m.original.clone(), m.state, alias(m.identity)))
        .collect()
}

fn mention(view: &ReviewSnapshot, at: usize) -> u64 {
    let mut mentions = view.mentions.clone();
    mentions.sort_by_key(|m| m.range.start);
    mentions[at].id
}

/// "Ann met Bob. Cy saw Bob.": two people called Bob, the second given a
/// New alias, the first kept, saved in a Project or Unfiled.
fn two_bobs(vault: &Arc<Vault>, project: Option<&str>) -> (Arc<DocumentSession>, String) {
    let session = session("Ann met Bob. Cy saw Bob.", "Letter");
    if let Some(project) = project {
        session.join_project(vault.clone(), project.into()).unwrap();
    }
    let view = propose(&session, &["Ann", "Bob", "Cy"]);
    let second = ReviewAction::NewAlias {
        mention: mention(&view, 3),
    };
    let view = session.review(second).unwrap();
    let keep = ReviewAction::Keep {
        mention: mention(&view, 1),
        scope: Scope::This,
    };
    session.review(keep).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    (session, id)
}

/// The issue: after a reopen the first Bob is still kept, as himself, and
/// Replace all leaves him written out, in a Project and Unfiled. The
/// reopen changes nothing, the readiness for the AI included.
#[test]
fn a_keep_of_a_wording_two_names_hold_survives_a_reopen() {
    for filed in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let (session, id) = two_bobs(&vault, filed.then_some(project.as_str()));
        let before = session.snapshot().unwrap();
        let ready = vault.readiness(id.clone()).unwrap();
        let (session, after) = reopened(&vault, &id);
        assert_eq!(after.text, before.text, "filed {filed}");
        assert_eq!(people(&after), people(&before), "filed {filed}");
        session.save_into_vault(vault.clone()).unwrap();
        assert_eq!(vault.readiness(id.clone()).unwrap(), ready, "filed {filed}");
        let view = session.replace_all().unwrap();
        assert_eq!(
            view.text, "PERSON_1 met Bob. PERSON_3 saw PERSON_4.",
            "filed {filed}"
        );
    }
}

/// A replaced Bob moved to Cy, then Keep all on
/// Cy. After a reopen that Bob is still kept, as Cy.
#[test]
fn a_mention_moved_then_kept_stays_kept_as_its_person_after_a_reopen() {
    for filed in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let session = session("Ann met Bob. Cy saw Ann. Bob saw Dee. Cy left.", "Letter");
        if filed {
            session.join_project(vault.clone(), project).unwrap();
        }
        propose(&session, &["Ann", "Bob", "Cy", "Dee"]);
        let view = session.replace_all().unwrap();
        let same = ReviewAction::SameAs {
            mention: mention(&view, 4),
            scope: Scope::This,
            target: nth(&view, "Cy", 0).1,
        };
        let view = session.review(same).unwrap();
        let keep = ReviewAction::Keep {
            mention: mention(&view, 2),
            scope: Scope::All,
        };
        let before = session.review(keep).unwrap();
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        let ready = vault.readiness(id.clone()).unwrap();
        let (session, after) = reopened(&vault, &id);
        assert_eq!(after.text, before.text, "filed {filed}");
        assert_eq!(people(&after), people(&before), "filed {filed}");
        session.save_into_vault(vault.clone()).unwrap();
        assert_eq!(vault.readiness(id).unwrap(), ready, "filed {filed}");
    }
}

/// A Keep made Unfiled or in another
/// Project is asked again in the Project a move takes it to, the same
/// when opened there twice, whether that Project knows its wording under
/// a name of its own or not.
#[test]
fn a_keep_moved_into_a_project_is_asked_again_there() {
    for (known, filed) in [(false, false), (true, false), (false, true), (true, true)] {
        let case = format!("known {known}, from a Project {filed}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        if known {
            saved(
                &vault,
                Some(&project),
                "Bob paid Zoe.",
                &["Bob", "Zoe"],
                "There",
            );
        }
        let session = session("Ann met Bob.", "Letter");
        if filed {
            let other = vault.create_project("Other".into()).unwrap().id;
            session.join_project(vault.clone(), other).unwrap();
        }
        let view = propose(&session, &["Ann", "Bob"]);
        let keep = ReviewAction::Keep {
            mention: mention(&view, 1),
            scope: Scope::This,
        };
        session.review(keep).unwrap();
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        vault
            .move_document(id.clone(), Some(project.clone()), vec![])
            .unwrap();
        let mut first = None;
        for open in 1..=2 {
            let (session, view) = reopened(&vault, &id);
            let shown = people(&view);
            assert_eq!(shown[1].1, MentionState::Proposed, "{case}, open {open}");
            assert_eq!(*first.get_or_insert_with(|| shown.clone()), shown, "{case}");
            session.save_into_vault(vault.clone()).unwrap();
        }
    }
}

/// The kept Bob's name merged or unmerged in the names list since: the
/// first Bob stays kept, shown as the group it is in now, and Replace all
/// leaves it written out.
#[test]
fn a_keep_stays_kept_when_its_name_is_merged_or_unmerged_elsewhere() {
    for case in [
        "into Ann",
        "into the other Bob",
        "the other Bob into it",
        "merged, unmerged",
    ] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let (_, id) = two_bobs(&vault, Some(&project));
        let names = vault.project_names(project.clone()).unwrap();
        let key = |alias: &str| names.iter().find(|n| n.alias == alias).unwrap().id.clone();
        let (first, other, ann) = (key("PERSON_2"), key("PERSON_4"), key("PERSON_1"));
        let at = || project.clone();
        match case {
            "into Ann" => vault.merge_name(at(), first, ann).unwrap(),
            "into the other Bob" => vault.merge_name(at(), first, other).unwrap(),
            "the other Bob into it" => vault.merge_name(at(), other, first).unwrap(),
            _ => {
                vault.merge_name(at(), first.clone(), ann).unwrap();
                vault.unmerge_name(at(), first).unwrap();
            }
        }
        let (session, view) = reopened(&vault, &id);
        assert_eq!(people(&view)[1].1, MentionState::Kept, "{case}");
        let view = session.replace_all().unwrap();
        assert!(
            view.text.starts_with("PERSON_1 met Bob. "),
            "{case}: {}",
            view.text
        );
    }
}

/// Fix the words on the only "Ann" sets the old
/// wording aside, which the user never kept. Typed again after a reopen,
/// "Ann" is proposed as its person once the document is reopened, and
/// Replace all hides it; in a Project or Unfiled, replaced first or not.
#[test]
fn a_wording_set_aside_by_fix_the_words_is_proposed_again_after_a_reopen() {
    for filed in [false, true] {
        for replaced in [false, true] {
            let case = format!("filed {filed}, replaced {replaced}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let session = session("Ann Smith met Lee.", "Letter");
            if filed {
                let project = vault.create_project("Lease".into()).unwrap().id;
                session.join_project(vault.clone(), project).unwrap();
            }
            propose(&session, &["Ann", "Lee"]);
            if replaced {
                session.replace_all().unwrap();
            }
            let id = session.save_into_vault(vault.clone()).unwrap().id;
            let first = mention(&session.snapshot().unwrap(), 0);
            let draft = session.fix_words_draft(first).unwrap();
            let words = TextRange {
                start: draft.wording.start,
                end: draft.wording.end + 6,
            };
            (session.review(ReviewAction::FixWords {
                mention: first,
                words,
            }))
            .unwrap();
            let person = people(&session.snapshot().unwrap())[0].2.clone();
            session.save_into_vault(vault.clone()).unwrap();
            let (session, _) = reopened(&vault, &id);
            let end = session.snapshot().unwrap().text.len() as u64;
            let typed = " Then Ann paid.".to_string();
            (session.type_text(TextRange { start: end, end }, typed)).unwrap();
            session.save_into_vault(vault.clone()).unwrap();
            let (session, view) = reopened(&vault, &id);
            let last = people(&view).last().cloned();
            let want = ("Ann".to_string(), MentionState::Proposed, person.clone());
            assert_eq!(last, Some(want), "{case}: {}", view.text);
            let view = session.replace_all().unwrap();
            let alias = person.unwrap();
            assert!(
                view.text.ends_with(&format!("Then {alias} paid.")),
                "{case}: {}",
                view.text
            );
        }
    }
}

/// #1998: a move brings no name along for a Keep. Asked again in the Project
/// it comes to, the kept one is still what it was found as, and who it was
/// where that Project knows it, its name forgotten since or not.
#[test]
fn a_keep_asked_again_is_found_as_what_it_was_kept_as() {
    const HERE: Option<&str> = Some("Lease");
    const OTHER: Option<&str> = Some("Other");
    for (word, category, alias) in [
        ("Ann Lee", Category::Person, "PERSON_"),
        ("Leeds", Category::Address, "ADDRESS_"),
    ] {
        for (path, forgotten) in [
            (&[HERE, None, HERE][..], false),
            (&[None, HERE], false),
            (&[HERE, OTHER], false),
            (&[HERE, None, OTHER], false),
            (&[HERE, OTHER], true),
            (&[HERE, None, OTHER], true),
        ] {
            let case = format!("{word}, {path:?}, forgotten {forgotten}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let lease = vault.create_project("Lease".into()).unwrap().id;
            let other = vault.create_project("Other".into()).unwrap().id;
            let place = |name: Option<&str>| {
                name.map(|name| if name == "Lease" { &lease } else { &other }.clone())
            };
            let text = format!("{word} wrote. Bob left.");
            let session = session(&text, "Letter");
            if let Some(project) = place(path[0]) {
                session.join_project(vault.clone(), project).unwrap();
            }
            let found = Candidate {
                range: at(&text, word, 0),
                category,
                score: 0.9,
            };
            session.add_candidates(vec![found]).unwrap();
            session.keep(at(&text, word, 0), Scope::This).unwrap();
            let id = session.save_into_vault(vault.clone()).unwrap().id;
            if forgotten {
                let names = vault.project_names(lease.clone()).unwrap();
                forget_group(&vault, &lease, &names[0].id).unwrap();
            }
            for stop in &path[1..] {
                // Opened and saved on the way, it loses nothing either.
                let (session, view) = reopened(&vault, &id);
                assert_eq!(view.mentions[0].category, category, "{case}");
                session.save_into_vault(vault.clone()).unwrap();
                (vault.move_document(id.clone(), place(*stop), vec![])).unwrap();
            }
            let (session, _) = reopened(&vault, &id);
            let view = session.replace_all().unwrap();
            let known = path.first() == path.last();
            let shown = view.text.strip_suffix(" wrote. Bob left.").unwrap();
            assert!(shown.starts_with(alias), "{case}: {shown}");
            assert!(!known || shown == format!("{alias}1"), "{case}: {shown}");
        }
    }
}

/// Fix the words on a Keep left with no name by a move keeps what it was
/// kept as: filed, "Ann Lee" is a person and not a redacted word.
#[test]
fn a_keep_with_no_name_is_what_it_was_after_fix_the_words() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let lease = vault.create_project("Lease".into()).unwrap().id;
    let other = vault.create_project("Other".into()).unwrap().id;
    let text = "Ms Ann Lee wrote. Bob left.";
    let session = session(text, "Letter");
    (session.join_project(vault.clone(), lease)).unwrap();
    propose(&session, &["Ms Ann Lee"]);
    (session.keep(at(text, "Ms Ann Lee", 0), Scope::This)).unwrap();
    let id = session.save_into_vault(vault.clone()).unwrap().id;
    vault.move_document(id.clone(), None, vec![]).unwrap();

    let (session, view) = reopened(&vault, &id);
    let fix = ReviewAction::FixWords {
        mention: mention(&view, 0),
        words: at(text, "Ann Lee", 0),
    };
    let view = session.review(fix).unwrap();
    assert_eq!(view.mentions[0].original, "Ann Lee");
    assert_eq!(view.mentions[0].state, MentionState::Kept);
    assert_eq!(view.mentions[0].category, Category::Person);
    session.save_into_vault(vault.clone()).unwrap();
    vault
        .move_document(id.clone(), Some(other), vec![])
        .unwrap();
    let (session, _) = reopened(&vault, &id);
    let view = session.replace_all().unwrap();
    assert!(view.text.starts_with("Ms PERSON_"), "{}", view.text);
}
