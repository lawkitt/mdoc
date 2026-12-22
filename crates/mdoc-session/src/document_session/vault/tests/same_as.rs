//! Same as, and New alias, on one replaced mention (#1971): the name it
//! goes to holds its words first, and a refusal changes nothing; and an
//! action after a name changed through another handle.
use super::{forgotten::id_of, *};

fn nth_mention<'a>(
    view: &'a ReviewSnapshot,
    wording: &str,
) -> &'a crate::document_session::snapshot::Mention {
    view.mentions
        .iter()
        .find(|m| m.original == wording)
        .unwrap()
}

/// The first "Ann" is Lee's: his identity and his alias.
fn is_lee_s(view: &ReviewSnapshot) {
    let (ann, lee) = (nth_mention(view, "Ann"), nth_mention(view, "Lee"));
    assert_eq!(
        (ann.identity.clone(), &ann.alias),
        (lee.identity.clone(), &lee.alias),
        "{view:?}"
    );
}

/// It saves, and opens again with the first "Ann" Lee's and its own
/// wording "Ann".
fn saves_as_lee_s(vault: &Arc<Vault>, session: &DocumentSession) {
    let saved = session.save_into_vault(vault.clone()).expect("the save");
    let (_, view) = reopened(vault, &saved.id);
    is_lee_s(&view);
}

/// #1971: Ann, found as `category`, and Lee replaced in a Project's
/// document, then Same as Lee on Ann's first mention only.
fn ann_made_lee(
    category: Category,
    text: &str,
) -> (Scratch, Arc<Vault>, String, Arc<DocumentSession>) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap();
    let session = session(text, "Letter");
    session
        .join_project(vault.clone(), project.id.clone())
        .unwrap();
    propose(&session, &["Lee"]);
    let ann = Candidate {
        range: at(text, "Ann", 0),
        category,
        score: 0.9,
    };
    session.add_candidates(vec![ann]).unwrap();
    let view = session.replace_all().unwrap();
    let same = ReviewAction::SameAs {
        mention: nth(&view, "Ann", 0).0,
        scope: crate::document_session::review::Scope::This,
        target: nth(&view, "Lee", 0).1,
    };
    session.review(same).unwrap();
    is_lee_s(&session.snapshot().unwrap());
    (scratch, vault, project.id, session)
}

#[test]
fn same_as_on_one_replaced_mention_saves() {
    for (category, text) in [
        (Category::Person, "Ann met Lee."),
        (Category::Person, "Ann met Lee. Ann left."),
        (Category::Organization, "Ann met Lee."),
        (Category::Organization, "Ann met Lee. Ann left."),
    ] {
        let (_scratch, vault, _, session) = ann_made_lee(category, text);
        saves_as_lee_s(&vault, &session);
        // A reply restores each alias to its group's primary wording
        // (names-replies.md): Lee's group holds "Ann" too now, and "Lee"
        // is as full and numbered first.
        let reply = session.table_reads(session.copy_for_ai().unwrap()).unwrap();
        let replaced = text.replacen("Ann", "Lee", 1);
        assert!(
            reply.text.ends_with(&format!("\n\n{replaced}")),
            "{reply:?}"
        );
        if text.ends_with("left.") {
            let view = session.snapshot().unwrap();
            let left = view
                .mentions
                .iter()
                .filter(|m| m.original == "Ann")
                .nth(1)
                .unwrap();
            assert_ne!(left.identity, nth_mention(&view, "Lee").identity);
        }
    }
}

/// The lent word is the longer one, so a reply shows whose it is.
#[test]
fn same_as_on_one_replaced_mention_saves_after_undo_and_redo() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let text = "Annabel met Lee. Annabel left.";
    let session = saved(&vault, Some(&project), text, &["Annabel", "Lee"], "Letter").0;
    let people = session.snapshot().unwrap();
    let same = ReviewAction::SameAs {
        mention: nth(&people, "Annabel", 0).0,
        scope: crate::document_session::review::Scope::This,
        target: nth(&people, "Lee", 0).1,
    };
    let made = session.review(same).unwrap();
    let reads = |wanted: &str| {
        session.save_into_vault(vault.clone()).expect("the save");
        let text = session.snapshot().unwrap().text;
        assert_eq!(session.table_reads(text).unwrap().text, wanted);
    };
    reads("Lee met Lee. Annabel left.");
    assert_eq!(session.undo().unwrap().text, people.text);
    reads(text);
    assert_eq!(session.redo().unwrap().text, made.text);
    reads("Lee met Lee. Annabel left.");
    let opened = reopened(&vault, &vault.documents()[0].id).1;
    let shown = |view: &ReviewSnapshot| {
        let mut shown: Vec<_> = (view.mentions.iter())
            .map(|m| (m.range.start, m.original.clone(), m.alias.clone()))
            .collect();
        shown.sort();
        shown
    };
    assert_eq!(shown(&opened), shown(&made));
}

#[test]
fn same_as_on_one_replaced_mention_follows_merges_elsewhere() {
    let (_scratch, vault, project, session) =
        ann_made_lee(Category::Person, "Ann met Lee. Ann left.");
    session.save_into_vault(vault.clone()).unwrap();
    let name = |wording: &str| {
        (vault.project_names(project.clone()).unwrap().into_iter())
            .find(|n| n.wordings.first().is_some_and(|w| w == wording))
            .unwrap()
            .id
    };
    let (ann, lee) = (name("Ann"), name("Lee"));
    for (from, into) in [(&ann, &lee), (&lee, &ann)] {
        vault
            .merge_name(project.clone(), from.clone(), into.clone())
            .unwrap();
        session.follow_names().unwrap();
        is_lee_s(&session.snapshot().unwrap());
        session
            .save_pending_into_vault(vault.clone())
            .expect("the save after a merge");
        vault.unmerge_name(project.clone(), from.clone()).unwrap();
        session.follow_names().unwrap();
        let view = session.snapshot().unwrap();
        is_lee_s(&view);
        let left = view
            .mentions
            .iter()
            .filter(|m| m.original == "Ann")
            .nth(1)
            .unwrap();
        assert_ne!(left.alias, nth_mention(&view, "Lee").alias, "{view:?}");
        saves_as_lee_s(&vault, &session);
    }
}

/// #1971's review: "Ann met Lee." replaced and saved in a Project.
fn ann_and_lee_saved() -> (Scratch, Arc<Vault>, String, Arc<DocumentSession>, String) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let (session, saved) = saved(
        &vault,
        Some(&project),
        "Ann met Lee.",
        &["Ann", "Lee"],
        "Letter",
    );
    (scratch, vault, project, session, saved.id)
}

/// Ann only proposed, Lee replaced and forgotten since through another
/// handle: Same as Lee is refused, and nothing changes, in the table too.
#[test]
fn same_as_a_name_forgotten_elsewhere_is_refused_on_a_proposal() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Ann met Lee.", "Letter");
    letter.join_project(vault.clone(), project.clone()).unwrap();
    propose(&letter, &["Lee"]);
    letter.replace_all().unwrap();
    propose(&letter, &["Ann"]);
    letter.save_into_vault(vault.clone()).unwrap();
    let names = || vault.project_names(project.clone()).unwrap();
    forget_group(&vault, &project, &id_of(&vault, &project, "Lee")).unwrap();
    let before = names();
    same_as_lee_refused(&vault, &letter, Some("This name was forgotten."));
    assert_eq!(names(), before);
}

/// Same as Lee on the first replaced mention, refused, with `message`
/// where given: nothing changes, and it still saves.
fn same_as_lee_refused(vault: &Arc<Vault>, session: &DocumentSession, message: Option<&str>) {
    let view = session.snapshot().unwrap();
    let at = |last: bool| {
        let mut mentions = view.mentions.iter().collect::<Vec<_>>();
        mentions.sort_by_key(|m| m.range.start);
        *(if last {
            mentions.last()
        } else {
            mentions.first()
        })
        .unwrap()
    };
    let same = ReviewAction::SameAs {
        mention: at(false).id,
        scope: crate::document_session::review::Scope::This,
        target: at(true).identity.clone().unwrap(),
    };
    let refused = session.review(same).unwrap_err();
    if let Some(message) = message {
        assert_eq!(refused.to_string(), message);
    }
    let after = session.snapshot().unwrap();
    assert_eq!((&after.text, &after.mentions), (&view.text, &view.mentions));
    assert_eq!(after.undo_step, view.undo_step);
    session.save_into_vault(vault.clone()).expect("the save");
}

/// A forgotten name's replaced mention is not moved by Same as: its
/// wording would come back into the name it moves to (Decision 16).
#[test]
fn same_as_on_a_forgotten_name_s_mention_is_refused() {
    for (follow, reopen) in [(true, false), (false, false), (true, true)] {
        let (_scratch, vault, project, session, id) = ann_and_lee_saved();
        let ann = id_of(&vault, &project, "Ann");
        forget_group(&vault, &project, &ann).unwrap();
        if follow {
            session.follow_names().unwrap();
        }
        let session = if reopen {
            reopened(&vault, &id).0
        } else {
            session
        };
        same_as_lee_refused(&vault, &session, Some("This name was forgotten."));
        // Its wording, and no alias as one, comes back into no name.
        let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        let back = |(_, w): &(String, String)| w.contains("Ann") || w.contains("PERSON_");
        assert!(!held.iter().any(back), "{held:?}");
    }
}

/// A move to a name forgotten since, before the document followed, is
/// refused before anything is written.
#[test]
fn same_as_to_a_name_forgotten_since_changes_nothing() {
    let (_scratch, vault, project, session, _) = ann_and_lee_saved();
    forget_group(&vault, &project, &id_of(&vault, &project, "Lee")).unwrap();
    same_as_lee_refused(&vault, &session, None);
    let held = table(&vault, mdoc_vault::Owner::Project(project));
    assert!(held.iter().all(|(_, w)| w != "Lee|Ann"), "{held:?}");
}

/// After Fix the words elsewhere narrowed "Mr Ann Lee" to "Ann Lee", Same
/// as Bob gives Bob the wording shown, never the erased one.
#[test]
fn same_as_after_words_narrowed_elsewhere_moves_the_wording_shown() {
    for reopen in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let (letter, _) = saved(
            &vault,
            Some(&project),
            "Mr Ann Lee signed.",
            &["Mr Ann Lee"],
            "Letter",
        );
        let (claim, claim_id) = saved(
            &vault,
            Some(&project),
            "Mr Ann Lee paid Bob.",
            &["Mr Ann Lee", "Bob"],
            "Claim",
        );
        let mention = letter.snapshot().unwrap().mentions[0].id;
        let narrow = ReviewAction::FixWords {
            mention,
            words: TextRange { start: 3, end: 10 },
        };
        letter.review(narrow).unwrap();
        letter.save_into_vault(vault.clone()).unwrap();
        claim.follow_names().unwrap();
        let claim = if reopen {
            reopened(&vault, &claim_id.id).0
        } else {
            claim
        };
        let view = claim.snapshot().unwrap();
        let alias = |alias: &str| {
            let m = view
                .mentions
                .iter()
                .find(|m| m.alias.as_deref() == Some(alias))
                .unwrap();
            (m.id, m.identity.clone().unwrap())
        };
        let (ann, bob) = (alias("PERSON_1"), alias("PERSON_2"));
        let same = ReviewAction::SameAs {
            mention: ann.0,
            scope: crate::document_session::review::Scope::This,
            target: bob.1,
        };
        claim.review(same).unwrap();
        claim.save_into_vault(vault.clone()).expect("the save");
        let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        assert!(
            held.iter().all(|(_, w)| !w.contains("Mr Ann Lee")),
            "{held:?}"
        );
        assert!(
            held.iter()
                .any(|(_, w)| w.split('|').eq(["Bob", "Ann Lee"])),
            "{held:?}"
        );
    }
}

/// #1989's review, finding 1, and the read of ba9332e3: Ann forgotten
/// through another handle of the Vault, which this one has not followed.
/// Same as Lee, New alias, a Rename or a category of that mention: Same as
/// and New alias are refused, none writes into the table, "Ann" comes back
/// into no name, and the document still saves.
#[test]
fn an_action_on_a_name_forgotten_through_another_handle_writes_nothing() {
    use crate::document_session::review::Scope;
    for action in ["same as", "new alias", "rename", "category"] {
        let (scratch, handle, project, session, _) = ann_and_lee_saved();
        let other = vault(&scratch);
        forget_group(&other, &project, &id_of(&other, &project, "Ann")).unwrap();
        // As stored: a handle's names are what it last read.
        let stored = || {
            table(
                &vault(&scratch),
                mdoc_vault::Owner::Project(project.clone()),
            )
        };
        let before = stored();
        let view = session.snapshot().unwrap();
        let mut mentions = view.mentions.clone();
        mentions.sort_by_key(|m| m.range.start);
        let mention = mentions[0].id;
        let done = session.review(match action {
            "same as" => ReviewAction::SameAs {
                mention,
                scope: Scope::This,
                target: mentions[1].identity.clone().unwrap(),
            },
            "new alias" => ReviewAction::NewAlias { mention },
            "rename" => ReviewAction::Rename {
                mention,
                scope: Scope::This,
                alias: "CLIENT".into(),
            },
            _ => ReviewAction::SetCategory {
                mention,
                scope: Scope::This,
                category: Category::Organization,
            },
        });
        let done = done.map(|_| ()).map_err(|e| e.to_string());
        if action == "same as" || action == "new alias" {
            assert_eq!(
                done,
                Err("This name was forgotten.".to_string()),
                "{action}"
            );
            let after = session.snapshot().unwrap();
            assert_eq!((&after.text, after.undo_step), (&view.text, view.undo_step));
        }
        assert_eq!(stored(), before, "{action}");
        session.save_into_vault(handle.clone()).expect(action);
        let held = stored();
        assert!(
            !held.iter().any(|(_, w)| w.contains("Ann")),
            "{action}: {held:?}"
        );
    }
}

/// Names forgotten through another handle while still proposed here, then
/// replaced here: each is replaced under a new name, which a reply
/// restores, and the forgotten one stays so.
#[test]
fn a_replace_after_a_forget_elsewhere_restores() {
    for all in [false, true] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let letter = session("Ann met Lee.", "Letter");
        (letter.join_project(vault.clone(), project.clone())).unwrap();
        let view = propose(&letter, &["Ann", "Lee"]);
        letter.save_into_vault(vault.clone()).unwrap();
        let other = super::vault(&scratch);
        let ann = id_of(&other, &project, "Ann");
        forget_group(&other, &project, &ann).unwrap();
        let view = match all {
            true => letter.replace_all().unwrap(),
            false => (letter.review(ReviewAction::Replace {
                mention: nth_mention(&view, "Ann").id,
                scope: crate::document_session::review::Scope::All,
            }))
            .unwrap(),
        };
        let alias = nth_mention(&view, "Ann").alias.clone().unwrap();
        letter.save_into_vault(vault.clone()).expect("the save");
        let reply = letter.table_reads(format!("{alias} agreed.")).unwrap();
        assert_eq!(reply.text, "Ann agreed.", "all {all}");
        let names = super::vault(&scratch).project_names(project).unwrap();
        let was = names.iter().find(|name| name.id == ann).unwrap();
        assert!(was.forgotten && was.wordings.is_empty(), "{names:?}");
    }
}
