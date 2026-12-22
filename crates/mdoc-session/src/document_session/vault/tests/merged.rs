//! A merge decides who each wording of its two names is, until it goes
//! (#1980, #1985, #1988).
use super::*;
use crate::document_session::Category;
use crate::document_session::review::Scope;
use crate::document_session::snapshot::Mention;
use mdoc_pii::names::Names;

fn in_order(view: &ReviewSnapshot) -> Vec<Mention> {
    let mut mentions = view.mentions.clone();
    mentions.sort_by_key(|m| m.range.start);
    mentions
}

fn names(vault: &Vault, project: &str) -> Arc<dyn Names> {
    (vault.store())
        .names(&mdoc_vault::Owner::Project(project.into()))
        .unwrap()
}

/// The id of the name of the Project's table holding `wording`.
fn holder(vault: &Vault, project: &str, wording: &str) -> String {
    (names(vault, project).names().into_iter())
        .find(|n| n.wordings.iter().any(|(_, w)| &**w == wording))
        .unwrap()
        .id
}

/// A document in a new Project, `found` proposed as a scan finds them.
fn proposed(text: &str, found: &[&str]) -> (Scratch, Arc<Vault>, String, Arc<DocumentSession>) {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let session = session(text, "Letter");
    session
        .join_project(vault.clone(), project.clone())
        .unwrap();
    propose(&session, found);
    (scratch, vault, project, session)
}

#[derive(Clone, Copy, Debug)]
enum Merged {
    /// Penrow linked into Bob Cox here.
    Here,
    /// Bob Cox linked into Penrow here: the form is the group's root.
    HereIntoTheForm,
    /// Penrow linked into Bob Cox in the names list (#1988).
    InTheList,
}

/// "Penrow" is put with Bob Cox, here or in the names list, then the full
/// name "Ann Penrow" is marked or found by a scan. Penrow stays Bob Cox's,
/// in the text for the AI too, and no wording of it goes to Ann Penrow's
/// name.
#[test]
fn a_short_name_merged_with_another_stays_merged_when_a_full_name_is_found() {
    let text = "Bob Cox came. Penrow left Rome. Ann Penrow paid.";
    for merged in [Merged::Here, Merged::HereIntoTheForm, Merged::InTheList] {
        for marked in [true, false] {
            let case = format!("{merged:?}, marked {marked}");
            let (_scratch, vault, project, session) = proposed(text, &["Bob Cox", "Penrow"]);
            let view = session.snapshot().unwrap();
            let [bob, penrow] = [0, 1].map(|at| in_order(&view)[at].identity.clone().unwrap());
            match merged {
                Merged::Here => {
                    let link = ReviewAction::Link {
                        from: penrow,
                        into: bob,
                    };
                    session.review(link).unwrap();
                }
                Merged::HereIntoTheForm => {
                    let link = ReviewAction::Link {
                        from: bob,
                        into: penrow,
                    };
                    session.review(link).unwrap();
                }
                Merged::InTheList => {
                    let [bob, penrow] = ["Bob Cox", "Penrow"].map(|w| holder(&vault, &project, w));
                    (vault.merge_name(project.clone(), penrow, bob)).unwrap();
                    session.follow_names().unwrap();
                }
            }
            if marked {
                let mark = ReviewAction::Mark {
                    range: at(text, "Ann Penrow", 0),
                    category: Some(Category::Person),
                };
                session.review(mark).unwrap();
            } else {
                propose(&session, &["Ann Penrow"]);
            }
            let view = session.replace_all().unwrap();
            let m = in_order(&view);
            assert_eq!(m[0].alias, m[1].alias, "{case}: {}", view.text);
            assert_ne!(m[1].alias, m[2].alias, "{case}: {}", view.text);
            let ann = holder(&vault, &project, "Ann Penrow");
            let held = names(&vault, &project).name(&ann).unwrap().wordings;
            assert!(
                held.iter().all(|(_, w)| &**w != "Penrow"),
                "{case}: {held:?}"
            );
            session.save_into_vault(vault.clone()).expect(&case);
        }
    }
}

/// Two people who share a surname: the lone "Penrow" is put with
/// Carl Penrow, Carl's only full mention is kept or deleted, and the text
/// scanned again, after a reopen or not. The lone Penrow stays Carl's.
#[test]
fn a_surname_put_with_one_of_two_people_stays_with_them_when_scanned_again() {
    let text = "Ann Penrow and Carl Penrow came. Penrow left Rome. Dee paid.";
    for reopen in [false, true] {
        let (_scratch, vault, project, session) =
            proposed(text, &["Ann Penrow", "Carl Penrow", "Penrow", "Dee"]);
        let view = session.snapshot().unwrap();
        let lone = |view: &ReviewSnapshot| {
            (in_order(view).into_iter())
                .find(|m| m.original == "Penrow")
                .unwrap()
        };
        let carl = nth(&view, "Carl Penrow", 0);
        let link = ReviewAction::Link {
            from: lone(&view).identity.unwrap(),
            into: carl.1,
        };
        session.review(link).unwrap();
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        let session = match reopen {
            true => {
                let (session, _) = reopened(&vault, &id);
                session
                    .type_text(at(text, " and Carl Penrow", 0), String::new())
                    .unwrap();
                session
            }
            false => {
                let keep = ReviewAction::Keep {
                    mention: carl.0,
                    scope: Scope::This,
                };
                session.review(keep).unwrap();
                session
            }
        };
        propose(&session, &["Dee"]);
        let view = session.replace_all().unwrap();
        let carl = names(&vault, &project)
            .shown(&holder(&vault, &project, "Carl Penrow"))
            .unwrap()
            .alias;
        assert_eq!(
            lone(&view).alias,
            Some(carl),
            "reopen {reopen}: {}",
            view.text
        );
        session.save_into_vault(vault.clone()).unwrap();
    }
}

/// The second Cy is Ann's (Same as, this mention); Ann is merged into
/// Cy here, then unmerged in the names list, and the document replaces
/// before it follows. The second Cy stays Ann's once it follows.
#[test]
fn a_pin_replaced_before_an_unmerge_is_followed_stays_its_name_s() {
    for all in [false, true] {
        let text = "Ann met Bob. Cy saw Ann. Bob saw Dee. Cy left.";
        let (_scratch, vault, project, session) = proposed(text, &["Ann", "Bob", "Cy", "Dee"]);
        let ann = holder(&vault, &project, "Ann");
        let m = in_order(&session.snapshot().unwrap());
        let same = ReviewAction::SameAs {
            mention: m[6].id,
            scope: Scope::This,
            target: m[0].identity.clone().unwrap(),
        };
        session.review(same).unwrap();
        session.save_into_vault(vault.clone()).unwrap();
        let m = in_order(&session.snapshot().unwrap());
        let link = ReviewAction::Link {
            from: m[0].identity.clone().unwrap(),
            into: m[2].identity.clone().unwrap(),
        };
        session.review(link).unwrap();
        vault.unmerge_name(project.clone(), ann.clone()).unwrap();
        if all {
            session.replace_all().unwrap();
        } else {
            let m = in_order(&session.snapshot().unwrap());
            let replace = ReviewAction::Replace {
                mention: m[2].id,
                scope: Scope::All,
            };
            session.review(replace).unwrap();
        }
        session.follow_names().unwrap();
        let text = session.replace_all().unwrap().text;
        let alias = names(&vault, &project).name(&ann).unwrap().alias;
        assert!(
            text.ends_with(&format!("{alias} left.")),
            "all {all}: {text}"
        );
        session.save_into_vault(vault.clone()).unwrap();
    }
}

/// The alias the name holding `wording` shows in `project`'s table.
fn shown_alias(vault: &Vault, project: &str, wording: &str) -> String {
    let names = names(vault, project);
    names.shown(&holder(vault, project, wording)).unwrap().alias
}

/// "Bennett", a form mdoc attached to Maya Bennett, is decided by the merge
/// of her name with Roe's, here or in the names list: it stays hers when
/// Daniel Bennett is found, also after a reopen, and the merge stays.
#[test]
fn a_form_a_merge_decided_stays_when_another_person_is_found() {
    let text = "Maya Bennett met Roe. Bennett paid. Daniel Bennett left.";
    for (here, marked, reopen) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
        (true, true, true),
    ] {
        {
            let case = format!("here {here}, marked {marked}, reopen {reopen}");
            let (_scratch, vault, project, session) = proposed(text, &["Maya Bennett", "Roe"]);
            if here {
                let m = in_order(&session.snapshot().unwrap());
                let link = ReviewAction::Link {
                    from: m[1].identity.clone().unwrap(),
                    into: m[0].identity.clone().unwrap(),
                };
                session.review(link).unwrap();
            } else {
                let [maya, roe] = ["Maya Bennett", "Roe"].map(|w| holder(&vault, &project, w));
                vault.merge_name(project.clone(), roe, maya).unwrap();
                session.follow_names().unwrap();
            }
            let id = session.save_into_vault(vault.clone()).unwrap().id;
            // Reopened, the form's automatic mark is gone.
            let session = if reopen {
                reopened(&vault, &id).0
            } else {
                session
            };
            if marked {
                let mark = ReviewAction::Mark {
                    range: at(text, "Daniel Bennett", 0),
                    category: Some(Category::Person),
                };
                session.review(mark).unwrap();
            } else {
                propose(&session, &["Daniel Bennett"]);
            }
            let view = session.replace_all().unwrap();
            let m = in_order(&view);
            let [maya, roe, lone, daniel] = [0, 1, 2, 3].map(|at| m[at].alias.clone().unwrap());
            assert_eq!(roe, maya, "{case}: {}", view.text);
            assert_eq!(lone, maya, "{case}: {}", view.text);
            assert_ne!(daniel, maya, "{case}: {}", view.text);
            session.save_into_vault(vault.clone()).expect(&case);
            assert_eq!(shown_alias(&vault, &project, "Roe"), maya, "{case}");
            assert_eq!(
                shown_alias(&vault, &project, "Daniel Bennett"),
                daniel,
                "{case}"
            );
            let daniel_holds = names(&vault, &project)
                .name(&holder(&vault, &project, "Daniel Bennett"))
                .unwrap()
                .wordings;
            assert!(
                daniel_holds.iter().all(|(_, w)| &**w != "Bennett"),
                "{case}"
            );
            assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
        }
    }
}

/// A short find merged with another name
/// hides no less of the whole name around it when that is found: no part
/// of it leaves written out, also after a reopen.
#[test]
fn a_whole_name_around_a_merged_short_one_is_hidden() {
    let text = "Roe came. Павловой Марине Сергеевне paid. Павлова Марина Сергеевна left.";
    for here in [false, true] {
        let case = format!("here {here}");
        let (_scratch, vault, project, session) = proposed(text, &["Roe", "Марине"]);
        if here {
            let m = in_order(&session.snapshot().unwrap());
            let link = ReviewAction::Link {
                from: m[1].identity.clone().unwrap(),
                into: m[0].identity.clone().unwrap(),
            };
            session.review(link).unwrap();
        } else {
            let [short, roe] = ["Марине", "Roe"].map(|w| holder(&vault, &project, w));
            vault.merge_name(project.clone(), short, roe).unwrap();
            session.follow_names().unwrap();
        }
        propose(&session, &["Павлова Марина Сергеевна"]);
        let view = session.replace_all().unwrap();
        for part in ["Павлов", "Марин", "Сергеевн"] {
            assert!(!view.text.contains(part), "{case}: {}", view.text);
        }
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
    }
}

/// A mention given a New
/// alias, perhaps linked back into Ann or into Bob, the document moved to
/// another Project, perhaps unmerged there: it replaces and saves, its
/// moved name holds its wording, and once unmerged it is its own name's,
/// after a reopen too.
#[test]
fn a_new_alias_merged_back_then_moved_saves() {
    for known in [false, true] {
        for into in [None, Some(0), Some(1)] {
            for unmerge in [false, true] {
                if unmerge && into.is_none() {
                    continue;
                }
                let case = format!("known {known}, into {into:?}, unmerge {unmerge}");
                let text = "Ann met Bob and Cy. Ann left.";
                let (_scratch, vault, _, session) = proposed(text, &["Ann", "Bob", "Cy"]);
                let other = vault.create_project("Other".into()).unwrap().id;
                if known {
                    saved(
                        &vault,
                        Some(&other),
                        "Zoe met Bob.",
                        &["Zoe", "Bob"],
                        "There",
                    );
                }
                let id = session.save_into_vault(vault.clone()).unwrap().id;
                let m = in_order(&session.snapshot().unwrap());
                let view = (session.review(ReviewAction::NewAlias { mention: m[3].id })).unwrap();
                let m = in_order(&view);
                let own = m[3].alias.clone().unwrap();
                if let Some(into) = into {
                    let link = ReviewAction::Link {
                        from: m[3].identity.clone().unwrap(),
                        into: m[into].identity.clone().unwrap(),
                    };
                    session.review(link).unwrap();
                }
                session.save_into_vault(vault.clone()).unwrap();
                vault
                    .move_document(id.clone(), Some(other.clone()), Vec::new())
                    .unwrap()
                    .done();
                let moved = (names(&vault, &other).names().into_iter())
                    .find(|n| n.alias == own)
                    .expect(&case);
                assert!(moved.wordings.iter().any(|(_, w)| &**w == "Ann"), "{case}");
                let (session, _) = reopened(&vault, &id);
                if unmerge {
                    let merged = (names(&vault, &other).names().into_iter())
                        .filter(|n| n.merged_into.is_some());
                    for name in merged {
                        vault.unmerge_name(other.clone(), name.id).unwrap();
                    }
                    session.follow_names().unwrap();
                }
                let view = session.replace_all().unwrap();
                assert!(!view.text.contains("Ann"), "{case}: {}", view.text);
                session.save_into_vault(vault.clone()).expect(&case);
                let last = in_order(&view)[3].alias.clone().unwrap();
                if unmerge || into.is_none() {
                    assert_eq!(last, own, "{case}: {}", view.text);
                }
                assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
            }
        }
    }
}

/// The aliases of the mentions spelled `wording`, in text order.
fn aliases_of(view: &ReviewSnapshot, wording: &str) -> Vec<String> {
    (in_order(view).into_iter())
        .filter(|m| m.original == wording)
        .map(|m| m.alias.unwrap_or_default())
        .collect()
}

/// "Penrow left" found, its words narrowed to
/// "Penrow" before or after Bob Cox and Penrow are merged, either way
/// round, the document reopened or not: once Ann Penrow is found, every
/// Penrow stays the group's, and Ann Penrow is her own.
#[test]
fn a_short_name_merged_stays_with_its_group_whatever_its_words() {
    let text = "Bob Cox came. Penrow left Rome. Penrow paid. Ann Penrow signed.";
    for fix_first in [true, false] {
        for into_bob in [true, false] {
            for reopen in [false, true] {
                let case = format!("fixed first {fix_first}, into Bob {into_bob}, reopen {reopen}");
                let (_scratch, vault, project, session) =
                    proposed(text, &["Bob Cox", "Penrow left"]);
                let narrow = |session: &DocumentSession| {
                    let m = in_order(&session.snapshot().unwrap())[1].id;
                    let draft = session.fix_words_draft(m).unwrap();
                    let words = TextRange {
                        start: draft.wording.start,
                        end: draft.wording.start + 6,
                    };
                    let action = ReviewAction::FixWords { mention: m, words };
                    session.review(action).unwrap();
                };
                if fix_first {
                    narrow(&session);
                }
                let id = session.save_into_vault(vault.clone()).unwrap().id;
                let view = session.snapshot().unwrap();
                let [bob, penrow] = [0, 1].map(|at| in_order(&view)[at].identity.clone().unwrap());
                let (from, into) = if into_bob {
                    (penrow, bob)
                } else {
                    (bob, penrow)
                };
                session.review(ReviewAction::Link { from, into }).unwrap();
                if !fix_first {
                    narrow(&session);
                }
                session.save_into_vault(vault.clone()).unwrap();
                let session = if reopen {
                    reopened(&vault, &id).0
                } else {
                    session
                };
                propose(&session, &["Ann Penrow"]);
                let view = session.replace_all().unwrap();
                let group = shown_alias(&vault, &project, "Bob Cox");
                assert_eq!(
                    aliases_of(&view, "Penrow"),
                    [group.clone(), group.clone()],
                    "{case}: {}",
                    view.text
                );
                assert_ne!(
                    aliases_of(&view, "Ann Penrow"),
                    std::slice::from_ref(&group),
                    "{case}: {}",
                    view.text
                );
                session.save_into_vault(vault.clone()).expect(&case);
                assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
            }
        }
    }
}

/// Ann and Carl Penrow share a surname, so
/// the lone surname, in two spellings, is a name of its own. The user
/// merges it with Carl Penrow here, either way round; Carl's mention is
/// then cut or kept, the document reopened or not, and scanned again.
/// Both spellings stay the group's.
#[test]
fn both_spellings_of_a_surname_merged_with_one_person_stay_theirs() {
    for (text, forms) in [
        (
            "Ann Penrow and Carl Penrow came. Penrow left Rome. PENROW paid. Dee paid.",
            ["Penrow", "PENROW"],
        ),
        (
            "Ann Penrow and Carl Penrow came. PENROW left Rome. Penrow paid. Dee paid.",
            ["PENROW", "Penrow"],
        ),
    ] {
        for into_carl in [true, false] {
            for reopen in [false, true] {
                for cut in [true, false] {
                    let case = format!(
                        "{}, into Carl {into_carl}, reopen {reopen}, cut {cut}",
                        forms[0]
                    );
                    let found = ["Ann Penrow", "Carl Penrow", "Dee"];
                    let (_scratch, vault, project, session) = proposed(text, &found);
                    let id = session.save_into_vault(vault.clone()).unwrap().id;
                    let view = session.snapshot().unwrap();
                    let of = |w: &str| {
                        (in_order(&view).into_iter())
                            .find(|m| m.original == w)
                            .and_then(|m| m.identity)
                            .unwrap()
                    };
                    let (carl, form) = (of("Carl Penrow"), of(forms[0]));
                    let (from, into) = if into_carl {
                        (form, carl)
                    } else {
                        (carl, form)
                    };
                    session.review(ReviewAction::Link { from, into }).unwrap();
                    session.save_into_vault(vault.clone()).unwrap();
                    let session = if reopen {
                        reopened(&vault, &id).0
                    } else {
                        session
                    };
                    if cut {
                        let range = at(text, " and Carl Penrow", 0);
                        session.type_text(range, String::new()).unwrap();
                    } else {
                        let view = session.snapshot().unwrap();
                        let carl = (in_order(&view).into_iter())
                            .find(|m| m.original == "Carl Penrow")
                            .unwrap();
                        let keep = ReviewAction::Keep {
                            mention: carl.id,
                            scope: Scope::All,
                        };
                        session.review(keep).unwrap();
                    }
                    propose(&session, &["Dee"]);
                    let view = session.snapshot().unwrap();
                    let group = shown_alias(&vault, &project, "Carl Penrow");
                    for form in forms {
                        let want = std::slice::from_ref(&group);
                        assert_eq!(aliases_of(&view, form), want, "{case}: {form}");
                    }
                }
            }
        }
    }
}

/// Every
/// Bennett renamed TENANT, reopened or not, then Maya Bennett found or
/// marked. Every Bennett stays TENANT. With one Bennett renamed, the
/// other stays free; and Undo of the Rename of every mention takes the
/// choice back.
#[test]
fn a_name_renamed_everywhere_stays_its_own_when_a_full_name_is_found() {
    let text = "Bennett paid. Bennett came. Maya Bennett left.";
    for scope in [Scope::All, Scope::This] {
        for reopen in [false, true] {
            for marked in [false, true] {
                for undone in [false, true] {
                    if undone && (reopen || scope == Scope::This) {
                        continue;
                    }
                    let case =
                        format!("{scope:?}, reopen {reopen}, marked {marked}, undone {undone}");
                    let (_scratch, vault, _project, session) = proposed(text, &["Bennett"]);
                    let first = in_order(&session.snapshot().unwrap())[0].id;
                    let rename = ReviewAction::Rename {
                        mention: first,
                        scope,
                        alias: "TENANT".into(),
                    };
                    session.review(rename).unwrap();
                    if undone {
                        session.review(ReviewAction::Undo).unwrap();
                    }
                    let id = session.save_into_vault(vault.clone()).unwrap().id;
                    let session = if reopen {
                        reopened(&vault, &id).0
                    } else {
                        session
                    };
                    if marked {
                        let mark = ReviewAction::Mark {
                            range: at(text, "Maya Bennett", 0),
                            category: Some(Category::Person),
                        };
                        session.review(mark).unwrap();
                    } else {
                        propose(&session, &["Maya Bennett"]);
                    }
                    let view = session.replace_all().unwrap();
                    let maya = in_order(&view).last().unwrap().alias.clone().unwrap();
                    let bennetts = aliases_of(&view, "Bennett");
                    match (scope, undone) {
                        (_, true) => assert_eq!(bennetts, [maya.clone(), maya.clone()], "{case}"),
                        (Scope::All, false) => assert_eq!(bennetts, ["TENANT", "TENANT"], "{case}"),
                        // The other is free: Maya Bennett's, or its own
                        // after a reopen, as before.
                        (Scope::This, false) => {
                            assert_eq!(bennetts[0], "TENANT", "{case}");
                            assert_ne!(bennetts[1], "TENANT", "{case}");
                        }
                    }
                    session.save_into_vault(vault.clone()).expect(&case);
                    assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
                }
            }
        }
    }
}

/// Undo of a merge made here takes the choice back with it: found then,
/// Ann Penrow takes every Penrow as hers.
#[test]
fn undo_of_a_merge_takes_its_choice_back() {
    let text = "Bob Cox came. Penrow left Rome. Penrow paid. Ann Penrow signed.";
    for into_bob in [true, false] {
        let case = format!("into Bob {into_bob}");
        let (_scratch, vault, project, session) = proposed(text, &["Bob Cox", "Penrow"]);
        let view = session.snapshot().unwrap();
        let [bob, penrow] = [0, 1].map(|at| in_order(&view)[at].identity.clone().unwrap());
        let (from, into) = if into_bob {
            (penrow, bob)
        } else {
            (bob, penrow)
        };
        session.review(ReviewAction::Link { from, into }).unwrap();
        session.review(ReviewAction::Undo).unwrap();
        propose(&session, &["Ann Penrow"]);
        let view = session.replace_all().unwrap();
        let ann = shown_alias(&vault, &project, "Ann Penrow");
        assert_eq!(
            aliases_of(&view, "Penrow"),
            [ann.clone(), ann.clone()],
            "{case}: {}",
            view.text
        );
        assert_ne!(shown_alias(&vault, &project, "Bob Cox"), ann, "{case}");
    }
}

/// Each name of the Project by itself: its alias and its own wordings.
fn own(vault: &Vault, project: &str, id: &str) -> (String, Vec<String>) {
    let names = vault
        .store()
        .names(&mdoc_vault::Owner::Project(project.into()));
    let names = Names::names(names.unwrap().as_ref());
    let name = names.into_iter().find(|n| n.id == id).unwrap();
    (
        name.alias,
        name.wordings.iter().map(|(_, w)| w.to_string()).collect(),
    )
}

/// Fix the words on `mention`: its words and the next `more` bytes.
fn widen(session: &DocumentSession, mention: u64, more: u64) -> ReviewSnapshot {
    let draft = session.fix_words_draft(mention).unwrap();
    let words = TextRange {
        start: draft.wording.start,
        end: draft.wording.end + more,
    };
    let action = ReviewAction::FixWords { mention, words };
    session.review(action).unwrap()
}

/// Words widened, another mention of them put with a
/// second person, narrowed and widened back, then one mention kept. The
/// widened words are their name's again and a reopen makes no name for
/// them; the second person's own name never takes them. Dee merged into
/// Ann in the names list beside it, or not.
#[test]
fn words_narrowed_and_widened_back_are_their_names_again() {
    for merged in [false, true] {
        let case = format!("Dee merged into Ann {merged}");
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let text = "Bob Jones met Dee. Ann paid. Bob Jones left.";
        let session = session(text, "Letter");
        (session.join_project(vault.clone(), project.clone())).unwrap();
        propose(&session, &["Bob", "Dee", "Ann"]);
        let saved = session.save_into_vault(vault.clone()).unwrap();
        let [bob, dee, ann] = ["Bob", "Dee", "Ann"].map(|w| name_of(&vault, &project, w));
        let bobs = |view: &ReviewSnapshot| {
            (in_order(view).into_iter())
                .filter(|m| m.original.starts_with("Bob"))
                .collect::<Vec<_>>()
        };
        let first = bobs(&session.snapshot().unwrap())[0].id;
        widen(&session, first, 6);
        session.save_into_vault(vault.clone()).unwrap();
        session.follow_names().unwrap();
        let bob_at = |i: usize| bobs(&session.snapshot().unwrap())[i].clone();
        let view = session.snapshot().unwrap();
        let to_dee = (view.mentions.iter())
            .find(|m| m.original == "Dee")
            .and_then(|m| m.identity.clone())
            .unwrap();
        let link = ReviewAction::Link {
            from: bob_at(1).identity.unwrap(),
            into: to_dee,
        };
        session.review(link).unwrap();
        let two = bob_at(1).id;
        let draft = session.fix_words_draft(two).unwrap();
        let narrow = TextRange {
            start: draft.wording.start,
            end: draft.wording.start + 3,
        };
        let action = ReviewAction::FixWords {
            mention: two,
            words: narrow,
        };
        session.review(action).unwrap();
        widen(&session, bob_at(1).id, 6);
        let keep = ReviewAction::Keep {
            mention: bob_at(0).id,
            scope: Scope::This,
        };
        session.review(keep).unwrap();
        if merged {
            vault
                .merge_name(project.clone(), dee.clone(), ann.clone())
                .unwrap();
        }
        session.save_into_vault(vault.clone()).expect(&case);
        session.follow_names().unwrap();
        let before = session.snapshot().unwrap();
        let (_, view) = reopened(&vault, &saved.id);
        assert_eq!(view.text, before.text, "{case}");
        assert_eq!(
            own(&vault, &project, &bob).1,
            ["Bob", "Bob Jones"],
            "{case}"
        );
        assert_eq!(own(&vault, &project, &dee).1, ["Dee"], "{case}");
        assert_eq!(own(&vault, &project, &ann).1, ["Ann"], "{case}");
        let names = vault.project_names(project.clone()).unwrap();
        assert_eq!(names.len(), 3, "{case}: no name made for the words");
    }
}

/// #1985: Ann Penrow, replaced or only proposed, merged into Bob Cox here
/// or in the names list, the document reopened or not; then "Penrow" is
/// typed and found. It hides as the group while merged, and it is Ann
/// Penrow's wording: her name holds it, Bob Cox's never does, so after
/// an Unmerge it shows as Ann Penrow. With Tom Penrow found too, the form
/// is no one's of the two (the second read of #1980, e).
#[test]
fn a_form_found_while_merged_is_the_name_it_was_matched_to() {
    let text = "Bob Cox came. Ann Penrow paid. Dee saw her.";
    for replaced in [true, false] {
        for in_list in [false, true] {
            for reopen in [false, true] {
                for rival in [false, true] {
                    let case = format!(
                        "replaced {replaced}, in the list {in_list}, reopen {reopen}, Tom {rival}"
                    );
                    let found = ["Bob Cox", "Ann Penrow", "Dee"];
                    let (_scratch, vault, project, session) = proposed(text, &found);
                    if replaced {
                        session.replace_all().unwrap();
                    }
                    let [bob, ann, dee] = found.map(|w| holder(&vault, &project, w));
                    if in_list {
                        (vault.merge_name(project.clone(), ann.clone(), bob.clone())).unwrap();
                        session.follow_names().unwrap();
                    } else {
                        let m = in_order(&session.snapshot().unwrap());
                        let link = ReviewAction::Link {
                            from: m[1].identity.clone().unwrap(),
                            into: m[0].identity.clone().unwrap(),
                        };
                        session.review(link).unwrap();
                    }
                    let id = session.save_into_vault(vault.clone()).unwrap().id;
                    let session = if reopen {
                        reopened(&vault, &id).0
                    } else {
                        session
                    };
                    let end = session.snapshot().unwrap().text.len() as u64;
                    let typed = match rival {
                        true => " Then Penrow left Rome. Tom Penrow came.",
                        false => " Then Penrow left Rome.",
                    };
                    let range = TextRange { start: end, end };
                    session.type_text(range, typed.into()).unwrap();
                    let now = session.snapshot().unwrap().text;
                    let mut words =
                        vec![("Penrow", now.matches("Penrow").count() - 1 - rival as usize)];
                    if rival {
                        words.push(("Tom Penrow", 0));
                    }
                    let candidates = (words.iter())
                        .map(|(w, nth)| Candidate {
                            range: at(&now, w, *nth),
                            category: Category::Person,
                            score: 0.9,
                        })
                        .collect();
                    session.add_candidates(candidates).unwrap();
                    let view = session.replace_all().unwrap();
                    assert!(!view.text.contains("Penrow"), "{case}: {}", view.text);
                    let group = shown_alias(&vault, &project, "Bob Cox");
                    let lone = (in_order(&view).into_iter())
                        .find(|m| m.original == "Penrow")
                        .and_then(|m| m.alias)
                        .unwrap();
                    session.save_into_vault(vault.clone()).expect(&case);
                    let holds = |id: &str| -> Vec<String> {
                        let name = names(&vault, &project).name(id).unwrap();
                        name.wordings.iter().map(|(_, w)| w.to_string()).collect()
                    };
                    assert_eq!(holds(&bob), ["Bob Cox"], "{case}");
                    assert_eq!(holds(&dee), ["Dee"], "{case}");
                    if rival {
                        let tom = holder(&vault, &project, "Tom Penrow");
                        assert_eq!(holds(&tom), ["Tom Penrow"], "{case}");
                        let tom = shown_alias(&vault, &project, "Tom Penrow");
                        assert!(lone != group && lone != tom, "{case}: {}", view.text);
                    } else {
                        assert_eq!(lone, group, "{case}: {}", view.text);
                        assert_eq!(holds(&ann), ["Ann Penrow", "Penrow"], "{case}");
                    }
                    assert_eq!(reopened(&vault, &id).1.text, view.text, "{case}");
                    // Unmerged, the form shows as the name it was matched to.
                    vault.unmerge_name(project.clone(), ann.clone()).unwrap();
                    session.follow_names().unwrap();
                    let view = session.snapshot().unwrap();
                    let lone = (in_order(&view).into_iter())
                        .find(|m| m.original == "Penrow")
                        .and_then(|m| m.alias)
                        .unwrap();
                    let own = shown_alias(&vault, &project, "Ann Penrow");
                    assert!(
                        view.text.starts_with(&format!("{group} came. {own} paid.")),
                        "{case}: {}",
                        view.text
                    );
                    assert_eq!(lone == own, !rival, "{case}: {}", view.text);
                    assert_ne!(lone, group, "{case}: {}", view.text);
                    assert_eq!(holds(&bob), ["Bob Cox"], "{case}");
                }
            }
        }
    }
}

/// #1972: Ann merged into Bob here, Bob into Cy in the names list, Cy into
/// Dee here, then Cy and Ann unmerged there: each proposal shows as the
/// name it is of, through the merges that stand.
#[test]
fn merges_here_and_elsewhere_come_apart_one_by_one() {
    let found = ["Ann", "Bob", "Cy", "Dee"];
    let (_scratch, vault, project, session) = proposed("Ann met Bob and Cy and Dee.", &found);
    let [ann, bob, cy, _] = found.map(|w| holder(&vault, &project, w));
    let link = |from: usize, into: usize| {
        let m = in_order(&session.snapshot().unwrap());
        let [from, into] = [from, into].map(|at| m[at].identity.clone().unwrap());
        session.review(ReviewAction::Link { from, into }).unwrap();
    };
    let shown = || -> Vec<String> {
        session.follow_names().unwrap();
        (in_order(&session.snapshot().unwrap()).into_iter())
            .map(|m| m.alias.unwrap())
            .collect()
    };
    let own = found.map(|w| {
        names(&vault, &project)
            .name(&holder(&vault, &project, w))
            .unwrap()
            .alias
    });
    link(0, 1);
    vault.merge_name(project.clone(), bob, cy.clone()).unwrap();
    session.follow_names().unwrap();
    link(2, 3);
    assert_eq!(shown(), [3, 3, 3, 3].map(|at: usize| own[at].clone()));
    vault.unmerge_name(project.clone(), cy).unwrap();
    assert_eq!(shown(), [2, 2, 2, 3].map(|at: usize| own[at].clone()));
    vault.unmerge_name(project.clone(), ann).unwrap();
    assert_eq!(shown(), [0, 2, 2, 3].map(|at: usize| own[at].clone()));
}

/// "Penrow" is the tenant's by the user's choice, a Rename or a merge, for
/// every document of its Project. On a move the wording stays the
/// tenant's, also when Ann Penrow is found beside it, and the choice stays
/// behind: once another name there holds "Penrow" too, the next one found
/// is neither's. After the move's Undo the choice decides as before.
#[test]
fn a_choice_stays_in_its_project_when_its_document_moves() {
    for merge in [false, true] {
        let case = format!("merged {merge}");
        let text = "Bob Cox came. Penrow left Rome.";
        let (_scratch, vault, project, session) = proposed(text, &["Bob Cox", "Penrow"]);
        let lone = |view: &ReviewSnapshot| {
            let of = in_order(view).into_iter().find(|m| m.original == "Penrow");
            of.unwrap().alias.unwrap()
        };
        let m = in_order(&session.snapshot().unwrap());
        let choice = match merge {
            true => ReviewAction::Link {
                from: m[1].identity.clone().unwrap(),
                into: m[0].identity.clone().unwrap(),
            },
            false => ReviewAction::Rename {
                mention: m[1].id,
                scope: Scope::All,
                alias: "TENANT".into(),
            },
        };
        session.review(choice).unwrap();
        let tenant = lone(&session.snapshot().unwrap());
        let id = session.save_into_vault(vault.clone()).unwrap().id;
        // A second "Penrow" gets an alias of its own, then a third is found.
        let third = |project: &str| {
            let two = proposed_in(&vault, project, "Penrow paid.");
            let mention = two.snapshot().unwrap().mentions[0].id;
            two.review(ReviewAction::NewAlias { mention }).unwrap();
            two.save_into_vault(vault.clone()).unwrap();
            let second = lone(&two.snapshot().unwrap());
            let three = proposed_in(&vault, project, "Then Penrow rang.");
            [second, lone(&three.snapshot().unwrap())]
        };
        let [second, found] = third(&project);
        assert_ne!(second, tenant, "{case}");
        assert_eq!(found, tenant, "{case}");
        let other = vault.create_project("Other".into()).unwrap().id;
        let moved = vault.move_document(id.clone(), Some(other.clone()), Vec::new());
        let moved = moved.unwrap().done().unwrap();
        let (session, there) = reopened(&vault, &id);
        let its = lone(&there);
        let end = there.text.len() as u64;
        let range = TextRange { start: end, end };
        (session.type_text(range, " Ann Penrow paid.".into())).unwrap();
        propose(&session, &["Ann Penrow"]);
        assert_eq!(lone(&session.snapshot().unwrap()), its, "{case}");
        let [second, found] = third(&other);
        assert!(found != its && found != second, "{case}: {found}");
        (vault.undo_move(moved.undo, Vec::new()).unwrap())
            .done()
            .unwrap();
        assert_eq!(lone(&reopened(&vault, &id).1), tenant, "{case}");
        assert_eq!(third(&project)[1], tenant, "{case}");
    }
}

fn proposed_in(vault: &Arc<Vault>, project: &str, text: &str) -> Arc<DocumentSession> {
    let session = session(text, "Beside");
    (session.join_project(vault.clone(), project.into())).unwrap();
    propose(&session, &["Penrow"]);
    session
}
