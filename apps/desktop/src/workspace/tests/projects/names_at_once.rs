//! Two open members of a Project that find names before either is folded
//! into it (#1505): the Project tells them apart by id, so no two people
//! become one.
use super::*;
use mdoc_pii::Category::{Organization, Person};
use std::collections::HashSet;

struct Members<'a> {
    tabs: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    project: String,
    first: Entity<DocumentView>,
    second: Entity<DocumentView>,
    _dir: tempfile::TempDir,
}

/// Two open members, each with `names` replaced, and both settled.
fn members<'a>(
    cx: &'a mut TestAppContext,
    [first, second]: [&str; 2],
    names: &[(&str, mdoc_pii::Category)],
) -> Members<'a> {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(&tabs, cx, dir.path(), "first.md", first, names);
    let project = new_project(&tabs, cx, first);
    let second = open_applied(&tabs, cx, dir.path(), "second.md", second, names);
    move_tab(&tabs, cx, second, Some(&project));
    let first = view_of(&tabs, cx, first);
    let second = view_of(&tabs, cx, second);
    let mut members = Members {
        tabs,
        cx,
        project,
        first,
        second,
        _dir: dir,
    };
    members.settle();
    members
}

impl Members<'_> {
    /// Both members' names are folded and written.
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx
                .executor()
                .advance_clock(std::time::Duration::from_millis(800));
            self.cx.run_until_parked();
        }
    }

    /// Mark `words` by hand in `view`, as Replace on a selection does.
    fn mark(&mut self, view: &Entity<DocumentView>, words: &str) {
        view.update_in(self.cx, |view, window, cx| {
            let start = view.editor.read(cx).text().find(words).unwrap();
            view.editor.update(cx, |editor, cx| {
                editor.set_selection(start..start + words.len(), cx)
            });
            view.add_manual_candidate(Some(Person), window, cx);
        });
        self.cx.run_until_parked();
    }

    fn apply(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.apply_all_pii(&PiiApplyAll, window, cx)
        });
        self.cx.run_until_parked();
    }

    fn undo(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.editor
                .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
        });
        self.cx.run_until_parked();
    }

    fn text(&mut self, view: &Entity<DocumentView>) -> String {
        view.read_with(self.cx, |view, cx| view.editor.read(cx).text().to_owned())
    }

    /// The Project's names: each alias with its wordings.
    fn names(&mut self) -> Vec<(String, Vec<String>)> {
        (project(&self.tabs, self.cx, &self.project)
            .mapping
            .exported())
        .into_iter()
        .map(|identity| {
            let originals = identity.originals.iter().map(|o| o.to_string()).collect();
            (identity.alias, originals)
        })
        .collect()
    }

    /// Paste AI Reply in `view`; the saved reply's id.
    fn paste(&mut self, view: &Entity<DocumentView>, reply: &str) -> String {
        self.cx
            .write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
        view.update_in(self.cx, |view, window, cx| {
            view.paste_ai_response(&PasteAiResponse, window, cx)
        });
        self.cx.run_until_parked();
        let saved = vault(&self.tabs, self.cx).replies();
        (saved.into_iter())
            .find(|saved| {
                let stored = vault(&self.tabs, self.cx).reply(&saved.id).unwrap();
                stored.markdown == reply
            })
            .expect("the reply is saved")
            .id
    }

    /// The window's notice, if any.
    fn notice(&mut self) -> Option<String> {
        let tabs = self.tabs.clone();
        (self.cx).update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned))
    }

    /// The notice says the names stay merged (#1527 Decision 19).
    fn stays_merged_notice(&mut self) -> bool {
        (self.notice()).is_some_and(|notice| notice.starts_with("These names stay merged"))
    }

    fn restored(&mut self, reply: &str) -> String {
        vault(&self.tabs, self.cx)
            .restore_reply(reply)
            .unwrap()
            .text
    }
}

fn pair(alias: &str, originals: &[&str]) -> (String, Vec<String>) {
    (
        alias.to_string(),
        originals.iter().map(|o| o.to_string()).collect(),
    )
}

/// Two proposals, neither replaced, and a reply pasted in each tab while
/// both folds wait.
#[gpui::test]
fn two_proposals_and_their_replies_keep_their_people(cx: &mut TestAppContext) {
    let mut m = members(cx, ["Anna Petrova signed.", "Boris Ivanov paid."], &[]);
    let (first, second) = (m.first.clone(), m.second.clone());
    m.mark(&first, "Anna Petrova");
    m.mark(&second, "Boris Ivanov");
    let reply = m.paste(&second, "PERSON_2 agrees.");
    m.settle();
    let names = [
        pair("PERSON_1", &["Anna Petrova"]),
        pair("PERSON_2", &["Boris Ivanov"]),
    ];
    let mut folded = m.names();
    folded.sort();
    assert_eq!(folded, names);
    assert_eq!(m.restored(&reply), "Boris Ivanov agrees.");
    assert_eq!(m.text(&first), "Anna Petrova signed.", "nothing replaced");
}

/// Nothing is renumbered, so Undo goes back step by step, with a save
/// between.
#[gpui::test]
fn undo_goes_back_step_by_step_with_saves_between(cx: &mut TestAppContext) {
    let mut m = members(cx, ["Anna Petrova signed.", "Boris Ivanov paid."], &[]);
    let (first, second) = (m.first.clone(), m.second.clone());
    m.mark(&first, "Anna Petrova");
    m.apply(&first);
    m.mark(&second, "Boris Ivanov");
    m.apply(&second);
    m.settle();
    assert_eq!(m.text(&first), "PERSON_1 signed.");
    assert_eq!(m.text(&second), "PERSON_2 paid.");
    m.undo(&second);
    m.settle();
    assert_eq!(m.text(&second), "Boris Ivanov paid.");
    m.undo(&second);
    m.settle();
    let left = second.read_with(m.cx, |view, _| {
        view.pii.review().candidates().len() + view.pii.review().applied().len()
    });
    assert_eq!(left, 0, "the second Undo took the mark back");
}

/// A rename that waits for its fold survives a name found meanwhile.
#[gpui::test]
fn a_pending_rename_survives(cx: &mut TestAppContext) {
    let mut m = members(
        cx,
        [
            "Anna Petrova wrote to Northwind Ltd.",
            "Boris Ivanov left Northwind Ltd.",
        ],
        &[("Northwind Ltd", Organization)],
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    second.update(m.cx, |view, cx| {
        let org = view.pii.review().identity_by_alias("ORG_1").unwrap();
        view.retag_identities(&[(org, "CLIENT".into(), Organization, true)], cx)
            .unwrap();
        view.review_changed(cx);
    });
    m.mark(&second, "Boris Ivanov");
    m.mark(&first, "Anna Petrova");
    m.settle();
    assert!(m.names().contains(&pair("CLIENT", &["Northwind Ltd"])));
    assert_eq!(m.text(&first), "Anna Petrova wrote to CLIENT.");
    assert_eq!(m.text(&second), "Boris Ivanov left CLIENT.");
}

/// A name merged by hand into another before its fold leaves its alias as an
/// earlier one: never another member's, whose reply still restores.
#[gpui::test]
fn a_merge_before_the_fold_takes_nothing_of_another_member(cx: &mut TestAppContext) {
    let mut m = members(
        cx,
        ["Alice Ray signed.", "Boris Ivanov, also B. Ivanov, paid."],
        &[],
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    m.mark(&first, "Alice Ray");
    m.mark(&second, "Boris Ivanov");
    m.mark(&second, "B. Ivanov");
    let reply = m.paste(&first, "PERSON_1 agrees.");
    second.update(m.cx, |view, cx| {
        let identities = view.pii.review().export_identities_with_ids();
        if let [(into, _), (from, _), ..] = &identities[..] {
            view.pii.review_mut().merge_identity(*from, *into).unwrap();
        }
        view.review_changed(cx);
    });
    m.settle();
    let names = m.names();
    assert!(
        names.contains(&pair("PERSON_1", &["Alice Ray"])),
        "{names:?}"
    );
    let boris = (names.iter()).find(|(_, o)| o.contains(&"Boris Ivanov".to_string()));
    assert_ne!(boris.unwrap().0, "PERSON_1");
    assert_eq!(m.restored(&reply), "Alice Ray agrees.");
}

/// A surname two people share joins neither to the other.
#[gpui::test]
fn a_shared_surname_merges_no_one(cx: &mut TestAppContext) {
    let mut m = members(
        cx,
        [
            "J. L. Penrow signed. Penrow left.",
            "M. K. Penrow paid. Penrow stayed.",
        ],
        &[],
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    m.mark(&first, "J. L. Penrow");
    m.mark(&second, "M. K. Penrow");
    m.apply(&first);
    m.apply(&second);
    m.settle();
    let names = m.names();
    let holder = |full: &str| {
        let holders: Vec<_> = (names.iter())
            .filter(|(_, originals)| originals.iter().any(|o| o == full))
            .collect();
        assert_eq!(holders.len(), 1, "{full}: {names:?}");
        holders[0].0.clone()
    };
    assert_ne!(holder("J. L. Penrow"), holder("M. K. Penrow"), "{names:?}");
    let (first_text, second_text) = (m.text(&first), m.text(&second));
    assert!(
        first_text.starts_with(&holder("J. L. Penrow")),
        "{first_text}"
    );
    assert!(
        second_text.starts_with(&holder("M. K. Penrow")),
        "{second_text}"
    );
}

/// #1527 Decision 19: a merge in one member reaches the other, replaced
/// mentions and all, and once it is in the Project an Undo where it was made
/// leaves it merged everywhere, with a notice saying so.
#[gpui::test]
fn a_saved_merge_stays_merged_after_its_undo(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, also Elm Row LLP, paid.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    assert_eq!(m.text(&first), "ORG_1, also ORG_2, paid.");
    assert_eq!(m.text(&second), "ORG_2 and ORG_1 met.");
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
    assert_eq!(m.text(&second), "ORG_1 and ORG_1 met.");
    assert_eq!(m.names().len(), 1);
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
    assert_eq!(m.text(&second), "ORG_1 and ORG_1 met.");
    assert_eq!(
        m.names(),
        [pair("ORG_1", &["Northwind Ltd", "Elm Row LLP"])]
    );
    assert!(m.stays_merged_notice(), "{:?}", m.notice());
}

/// A merge the Project does not have yet is the member's own: its Undo
/// takes it back, and the Project never merges the names.
#[gpui::test]
fn a_merge_undone_before_its_fold_never_reaches_the_project(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, also Elm Row LLP, paid.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_2, paid.");
    assert_eq!(m.text(&second), "ORG_2 and ORG_1 met.");
    let mut names = m.names();
    names.sort();
    assert_eq!(
        names,
        [
            pair("ORG_1", &["Northwind Ltd"]),
            pair("ORG_2", &["Elm Row LLP"])
        ]
    );
    assert!(!m.stays_merged_notice(), "{:?}", m.notice());
}

/// #1527 Decision 19, the case review round 2 found: A is `PERSON_1`,
/// renamed `WITNESS`, merged into B and saved, then Undo. The merge stands
/// in both members and the Project, each alias A or B ever had names one
/// id, and a reply with any of them restores the group's name.
#[gpui::test]
fn a_renamed_name_merged_and_saved_stays_merged_after_undo(cx: &mut TestAppContext) {
    let names = [("Anna Petrova", Person), ("Boris Ivanov", Person)];
    let mut m = members(
        cx,
        [
            "Anna Petrova met Boris Ivanov.",
            "Boris Ivanov saw Anna Petrova.",
        ],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    assert_eq!(m.text(&first), "PERSON_1 met PERSON_2.");
    first.update(m.cx, |view, cx| {
        let anna = view.pii.review().identity_by_alias("PERSON_1").unwrap();
        view.retag_identities(&[(anna, "WITNESS".into(), Person, true)], cx)
            .unwrap();
        view.review_changed(cx);
    });
    m.settle();
    assert_eq!(m.text(&second), "PERSON_2 saw WITNESS.");
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("WITNESS").unwrap();
        let into = review.identity_by_alias("PERSON_2").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&first), "PERSON_2 met PERSON_2.");
    assert_eq!(m.text(&second), "PERSON_2 saw PERSON_2.");
    let mapping = project(&m.tabs, m.cx, &m.project).mapping;
    let ids: Vec<HashSet<String>> = ["PERSON_1", "WITNESS", "PERSON_2"]
        .iter()
        .map(|alias| {
            (mapping.identities.iter())
                .filter(|identity| identity.names(alias))
                .filter_map(|identity| mapping.bound(&identity.id))
                .map(|root| root.id.clone())
                .collect()
        })
        .collect();
    assert_eq!(ids[0].len(), 1, "{mapping:?}");
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    let group = m.paste(&first, "PERSON_2 signed.");
    let group = m.restored(&group);
    assert_eq!(group, "Boris Ivanov signed.");
    // The reply box knows the aliases the review shows; `PERSON_1`, an
    // alias a rename gave up, the Project restores.
    for (view, alias) in [(&first, "WITNESS"), (&second, "WITNESS")] {
        let reply = m.paste(view, &format!("{alias} signed."));
        assert_eq!(m.restored(&reply), group, "{alias}");
    }
    let saved = vault(&m.tabs, m.cx)
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Project(m.project.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1 signed.".into(),
        })
        .unwrap();
    assert_eq!(m.restored(&saved.id), group);
    assert!(m.stays_merged_notice(), "{:?}", m.notice());
}

/// Review of #1528, round 2, finding 7: Undo in a member that only followed
/// a merge takes back its own step, not the merge: the Project keeps it,
/// and that member follows it again on its save.
#[gpui::test]
fn undo_in_a_member_that_followed_a_merge_splits_nothing(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, also Elm Row LLP, paid.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    assert_eq!(m.text(&second), "ORG_1 and ORG_1 met.");
    m.undo(&second);
    m.settle();
    assert_eq!(m.names().len(), 1, "the merge stands");
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
    assert_eq!(m.text(&second), "ORG_1 and ORG_1 met.");
}

/// Review of #1542, round 3, finding 3, answered by #1527 Decision 19: a
/// merge into an identity another member lacks stays there after its Undo
/// where it was made.
#[gpui::test]
fn a_merge_into_a_name_another_member_lacks_stays_after_its_undo(cx: &mut TestAppContext) {
    let names = [("Northwind Ltd", Organization)];
    let mut m = members(
        cx,
        ["Northwind Ltd paid Acme Corp.", "Northwind Ltd met."],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    assert_eq!(m.text(&second), "ORG_1 met.");
    m.mark(&first, "Acme Corp");
    m.apply(&first);
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_1").unwrap();
        let into = (review.export_identities_with_ids().into_iter())
            .find(|(_, e)| e.originals.iter().any(|o| &**o == "Acme Corp"))
            .unwrap()
            .0;
        view.merge_identities(from, into, cx);
    });
    m.settle();
    let merged = m.text(&second);
    assert_ne!(merged, "ORG_1 met.", "the second member follows the merge");
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&second), merged);
    assert_eq!(m.names().len(), 1);
}

/// Review of #1528, round 2, finding 1, and #1527 Decision 16: forgetting
/// an identity forgets the one merged into it, so an Undo of the merge
/// afterwards brings no wording back.
#[gpui::test]
fn forget_takes_the_merged_name_and_undo_brings_none_back(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, also Elm Row LLP, paid.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let first = m.first.clone();
    let into = first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
        view.key_of("ORG_1")
    });
    m.settle();
    let id = m.project.clone();
    m.tabs.update(m.cx, |tabs, cx| {
        tabs.forget_project_identity(&id, &into, cx)
    });
    m.settle();
    m.undo(&first);
    m.settle();
    let stored = project(&m.tabs, m.cx, &m.project).mapping;
    let known: Vec<String> = (stored.identities.iter())
        .flat_map(|i| i.originals.clone())
        .collect();
    assert!(known.is_empty(), "{known:?}");
}

/// A name merged, before its fold, into one the Project lacks gives that one
/// its alias as an earlier one, and Forget then reserves that alias: the
/// next join takes it off, so it never names the new name in the Project.
#[gpui::test]
fn a_merge_never_gives_a_new_name_a_forgotten_alias(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd and Elm Row LLP paid Acme Corp.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let first = m.first.clone();
    assert_eq!(m.text(&first), "ORG_1 and ORG_2 paid Acme Corp.");
    first.update_in(m.cx, |view, window, cx| {
        let start = view.editor.read(cx).text().find("Acme Corp").unwrap();
        view.editor
            .update(cx, |editor, cx| editor.set_selection(start..start + 9, cx));
        view.add_manual_candidate(Some(Organization), window, cx);
    });
    m.cx.run_until_parked();
    m.apply(&first);
    let elm = first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_3").unwrap();
        let elm = review.identity(from).unwrap().key.clone();
        view.merge_identities(from, into, cx);
        elm
    });
    let id = m.project.clone();
    m.tabs
        .update(m.cx, |tabs, cx| tabs.forget_project_identity(&id, &elm, cx));
    let aliases = |m: &mut Members| {
        first.read_with(m.cx, |view, _| {
            let mut aliases: Vec<_> = (view.pii.review().export_identities())
                .into_iter()
                .map(|e| (e.alias, e.previous))
                .collect();
            aliases.sort();
            aliases
        })
    };
    m.settle();
    let settled = aliases(&mut m);
    for _ in 0..3 {
        m.settle();
        assert_eq!(aliases(&mut m), settled, "each fold renumbers again");
    }
    let reserved = project(&m.tabs, m.cx, &id).mapping.reserved_aliases();
    for (alias, previous) in &settled {
        assert!(
            !reserved.contains(alias) && !previous.iter().any(|p| reserved.contains(p)),
            "{alias} {previous:?} holds a forgotten alias: {reserved:?}"
        );
    }
}

/// The property test's hang (#1533): a member closed while Forget takes two
/// of its names reopens with both in its saved review, and a merge of one
/// into the other gives the survivor, whose id the Project keeps only as
/// forgotten, a forgotten alias as an earlier one. Each fold joined again
/// and numbered the survivor anew, never dropping that alias, for ever.
/// Bounded: a few folds, and the aliases stop changing.
#[gpui::test]
fn a_merge_of_two_forgotten_names_settles(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd and Elm Row LLP paid.",
            "Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let first = m.first.clone();
    let document = first.read_with(m.cx, |view, _| match view.session.document.id() {
        Some(mdoc_store::document_id::DocumentId::Vault(id)) => id,
        _ => panic!("a Vault document"),
    });
    let keys = first.read_with(m.cx, |view, _| [view.key_of("ORG_1"), view.key_of("ORG_2")]);
    let find = |m: &mut Members| {
        let tabs = m.tabs.clone();
        (m.cx).update(|_, cx| {
            let id = mdoc_store::document_id::DocumentId::Vault(document.clone());
            tabs.read(cx).find_document(&id, None, cx)
        })
    };
    let tab = find(&mut m).unwrap();
    m.tabs
        .update_in(m.cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    m.cx.run_until_parked();
    let id = m.project.clone();
    for key in &keys {
        m.tabs
            .update(m.cx, |tabs, cx| tabs.forget_project_identity(&id, key, cx));
    }
    m.settle();
    m.tabs.update_in(m.cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    m.cx.run_until_parked();
    let tab = find(&mut m).unwrap();
    let first = view_of(&m.tabs, m.cx, tab);
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    });
    let aliases = |m: &mut Members| {
        first.read_with(m.cx, |view, _| {
            let mut aliases: Vec<_> = (view.pii.review().export_identities())
                .into_iter()
                .map(|e| (e.alias, e.previous))
                .collect();
            aliases.sort();
            aliases
        })
    };
    m.settle();
    let settled = aliases(&mut m);
    for _ in 0..4 {
        m.cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        m.cx.run_until_parked();
        assert_eq!(aliases(&mut m), settled, "each fold numbers it again");
    }
    let reserved = project(&m.tabs, m.cx, &id).mapping.reserved_aliases();
    for (_, previous) in &settled {
        assert!(
            !previous.iter().any(|p| reserved.contains(p)),
            "{settled:?}"
        );
    }
}

/// A mark undone and made again takes back its identity and alias, which
/// no other member was given meanwhile; after Not a name it is a new one.
#[gpui::test]
fn a_mark_made_again_after_undo_is_the_same_identity(cx: &mut TestAppContext) {
    let mut m = members(cx, ["Anna Petrova signed.", "Boris Ivanov paid."], &[]);
    let (first, second) = (m.first.clone(), m.second.clone());
    let identity = |m: &mut Members, view: &Entity<DocumentView>| {
        view.read_with(m.cx, |view, _| {
            let review = view.pii.review();
            let variant = (review.variants().iter())
                .find(|v| v.original.as_ref() == "Anna Petrova")
                .map(|v| v.id)?;
            let id = review.variant_identity(variant)?;
            let identity = review.identity(id)?;
            Some((identity.key.clone(), identity.alias.clone()))
        })
    };
    m.mark(&first, "Anna Petrova");
    let marked = identity(&mut m, &first).unwrap();
    m.undo(&first);
    m.mark(&second, "Boris Ivanov");
    m.settle();
    m.mark(&first, "Anna Petrova");
    assert_eq!(identity(&mut m, &first).unwrap(), marked);
    let boris = second.read_with(m.cx, |view, _| view.pii.review().export_identities());
    assert!(boris.iter().all(|b| b.alias != marked.1), "{boris:?}");
    // Not a name, then marked again: someone new.
    first.update(m.cx, |view, cx| {
        let review = view.pii.review_mut();
        let mentions: Vec<_> = (review.candidates().iter())
            .map(|c| (c.variant, c.range.clone()))
            .collect();
        review.not_a_name_mentions(mentions, &Default::default());
        view.review_changed(cx);
    });
    m.cx.run_until_parked();
    m.mark(&first, "Anna Petrova");
    let again = identity(&mut m, &first).unwrap();
    assert_ne!(again.0, marked.0);
    assert_ne!(again.1, marked.1);
}

/// An alias given to a mark undone before any save is written with the
/// Project, so no member is given it after a restart.
#[gpui::test]
fn an_alias_given_to_an_undone_mark_is_written(cx: &mut TestAppContext) {
    let mut m = members(cx, ["Anna Petrova signed.", "Boris Ivanov paid."], &[]);
    let first = m.first.clone();
    m.mark(&first, "Anna Petrova");
    m.undo(&first);
    m.settle();
    first.update(m.cx, |view, cx| view.review_changed(cx));
    m.settle();
    let stored = vault(&m.tabs, m.cx).project(&m.project).unwrap();
    assert_eq!(stored.mapping.given, [("PERSON".to_string(), 1)]);
}

/// A reply in the box is saved with what its tokens meant in the tab when
/// it was pasted, by id, not read again against the stored names.
#[gpui::test]
fn a_box_reply_is_saved_with_the_ids_it_was_read_with(cx: &mut TestAppContext) {
    let mut m = members(cx, ["Anna Petrova signed.", "Boris Ivanov paid."], &[]);
    let second = m.second.clone();
    m.mark(&second, "Boris Ivanov");
    m.apply(&second);
    let alias = m.text(&second).split(' ').next().unwrap().to_string();
    let key = second.read_with(m.cx, |view, _| view.key_of(&alias));
    let reply = format!("{alias} agrees.");
    second.update_in(m.cx, |view, window, cx| view.fill_reply(&reply, window, cx));
    m.settle();
    let vault = vault(&m.tabs, m.cx);
    let saved = (vault.replies().into_iter())
        .map(|summary| vault.reply(&summary.id).unwrap())
        .find(|stored| stored.markdown == reply)
        .expect("the box's reply is saved");
    assert_eq!(saved.bindings.len(), 1);
    assert_eq!(
        (
            saved.bindings[0].alias.as_str(),
            saved.bindings[0].identity.as_str()
        ),
        (alias.as_str(), key.as_str())
    );
    assert_eq!(m.restored(&saved.id), "Boris Ivanov agrees.");
}
