//! Two open members of a Project that find names before either is folded
//! into it (#1505): the Project tells them apart by id, so no two people
//! become one.
use super::*;
use mdoc_pii::Category::{Organization, Person};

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

/// A merge in one member reaches the other, replaced mentions and all. An
/// Undo where it was made splits it again, in the Project and in the other
/// member.
#[gpui::test]
fn a_merge_and_its_undo_reach_every_member(cx: &mut TestAppContext) {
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

/// Review of #1528, round 2, finding 5: a merge into an identity another
/// member lacks keeps the merged identity's own place there, so the Undo
/// splits it there too.
#[gpui::test]
fn a_merge_into_a_name_another_member_lacks_undoes_there_too(cx: &mut TestAppContext) {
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
    assert_eq!(m.text(&second), "ORG_1 met.");
    assert_eq!(m.names().len(), 2);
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

/// #1527 Decision 15: a merge and its Undo are sent once, by the member
/// that made them. An Undo split there long ago is not sent again when that
/// member later steps back from the same merge another member made since.
#[gpui::test]
fn an_undo_sent_once_never_splits_a_later_merge(cx: &mut TestAppContext) {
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
    let merge = |view: &mut DocumentView, cx: &mut Context<DocumentView>| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_2").unwrap();
        let into = review.identity_by_alias("ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    };
    first.update(m.cx, merge);
    m.settle();
    m.undo(&first);
    m.settle();
    assert_eq!(m.names().len(), 2);
    second.update(m.cx, merge);
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
    // The first member takes back the step that followed the second's merge.
    m.undo(&first);
    m.settle();
    assert_eq!(m.names().len(), 1, "the second member's merge stands");
    assert_eq!(m.text(&second), "ORG_1 and ORG_1 met.");
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
}
