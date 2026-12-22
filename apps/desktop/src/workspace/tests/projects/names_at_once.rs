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
    /// The first member's tab.
    first_tab: u64,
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
    let first_tab = first;
    let first = view_of(&tabs, cx, first);
    let second = view_of(&tabs, cx, second);
    let mut members = Members {
        tabs,
        cx,
        project,
        first,
        second,
        first_tab,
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
        let vault = vault(&self.tabs, self.cx);
        (table_names(&vault, mdoc_vault::Owner::Project(self.project.clone())).into_iter())
            .map(|identity| {
                // A group's members may hold the same wording: a matched
                // name arrives linked to its holder (names-moves.md).
                let mut originals: Vec<String> = Vec::new();
                for wording in &identity.originals {
                    if !originals.iter().any(|o| **o == **wording) {
                        originals.push(wording.to_string());
                    }
                }
                (identity.alias, originals)
            })
            .collect()
    }

    /// Paste AI Reply in `view`; the saved reply's id.
    fn paste(&mut self, view: &Entity<DocumentView>, reply: &str) -> String {
        self.cx
            .write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
        copy_text(view, self.cx);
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
    // A proposal leaves its words in the text: no exit carried PERSON_2
    // (#1955 decision 10).
    assert_eq!(m.restored(&reply), "PERSON_2 agrees.");
    assert_eq!(m.text(&first), "Anna Petrova signed.", "nothing replaced");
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
        let review = view.pii.review();
        let id = |wording: &str| {
            let known = crate::names::held(review);
            let name = (known.iter()).find(|e| e.originals.iter().any(|o| &**o == wording));
            crate::names::called(review, &name.unwrap().alias).unwrap()
        };
        let (from, into) = (id("B. Ivanov"), id("Boris Ivanov"));
        view.pii.review_mut().merge_identity(from, into).unwrap();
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
    // A proposal leaves its words in the text: no exit carried PERSON_1
    // (#1955 decision 10).
    assert_eq!(m.restored(&reply), "PERSON_1 agrees.");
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

/// Review of the last step of #1542, finding 1: two members merge one name
/// into two different others before either is folded. The first fold
/// wins; the second merge is not made, nothing joins the two others, and
/// both members show the name in the group the Project holds it in.
#[gpui::test]
fn two_merges_of_one_name_into_different_names_settle_on_the_first(cx: &mut TestAppContext) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
        ("Oak Hill Inc", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, Elm Row LLP and Oak Hill Inc paid.",
            "Oak Hill Inc, Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    assert_eq!(m.text(&first), "ORG_1, ORG_2 and ORG_3 paid.");
    assert_eq!(m.text(&second), "ORG_3, ORG_2 and ORG_1 met.");
    // Each is chosen before either is made.
    let chosen = [(&first, "ORG_2"), (&second, "ORG_3")].map(|(view, into)| {
        let called = |alias| {
            view.read_with(m.cx, |view, _| {
                crate::names::called(view.pii.review(), alias).unwrap()
            })
        };
        (view, called("ORG_1"), called(into))
    });
    for (view, from, into) in chosen {
        view.update(m.cx, |view, cx| view.merge_identities(from, into, cx));
    }
    m.settle();
    let names = m.names();
    assert_eq!(names.len(), 2, "{names:?}");
    let holder = |wording: &str| {
        (names.iter())
            .find(|(_, originals)| originals.iter().any(|o| o == wording))
            .map(|(alias, _)| alias.clone())
            .unwrap()
    };
    let northwind = holder("Northwind Ltd");
    assert_ne!(holder("Elm Row LLP"), holder("Oak Hill Inc"), "{names:?}");
    assert_eq!(
        m.text(&first),
        format!("{northwind}, ORG_2 and ORG_3 paid.")
    );
    assert_eq!(
        m.text(&second),
        format!("ORG_3, ORG_2 and {northwind} met.")
    );
}

/// Review of the last step of #1542, finding 3, under the hub's rule: a
/// member moved to Unfiled merges a name while another merges the same name
/// into a third. Moved back, the member's merge comes apart and each name
/// follows the Project: nothing joins the other two.
#[gpui::test]
fn a_merge_made_unfiled_follows_the_project_that_merged_the_name_elsewhere(
    cx: &mut TestAppContext,
) {
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
        ("Oak Hill Inc", Organization),
    ];
    let mut m = members(
        cx,
        [
            "Northwind Ltd, Elm Row LLP and Oak Hill Inc paid.",
            "Oak Hill Inc, Elm Row LLP and Northwind Ltd met.",
        ],
        &names,
    );
    let (tab, project_id, second) = (m.first_tab, m.project.clone(), m.second.clone());
    move_tab(&m.tabs, m.cx, tab, None);
    m.settle();
    second.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "ORG_1").unwrap();
        let into = crate::names::called(review, "ORG_3").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    let first = view_of(&m.tabs, m.cx, tab);
    assert_eq!(m.text(&first), "ORG_1, ORG_2 and ORG_3 paid.");
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "ORG_1").unwrap();
        let into = crate::names::called(review, "ORG_2").unwrap();
        view.merge_identities(from, into, cx);
    });
    move_tab(&m.tabs, m.cx, tab, Some(&project_id));
    m.settle();
    let first = view_of(&m.tabs, m.cx, tab);
    let texts = (m.text(&first), m.text(&second));
    let mut names = m.names();
    names.sort();
    assert_eq!(
        names,
        [
            pair("ORG_2", &["Elm Row LLP"]),
            pair("ORG_3", &["Northwind Ltd", "Oak Hill Inc"]),
        ],
        "{texts:?}"
    );
    assert_eq!(texts.0, "ORG_3, ORG_2 and ORG_3 paid.");
    assert_eq!(texts.1, "ORG_3, ORG_2 and ORG_3 met.");
}

/// Property test seed 819: an Unfiled document marks a name and cancels the
/// mark, moves into a Project whose name holds the alias the mark had, and
/// copies for AI; then Undo. No alias of its review names two ids.
#[gpui::test]
fn an_undo_after_a_move_gives_no_alias_two_ids(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let person = mdoc_pii::Category::Person;
    let text = "Anna Petrova signed.";
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "first.md",
        text,
        &[("Anna Petrova", person)],
    );
    let project = new_project(&tabs, cx, first);
    let text = "Clara Moss met Anna Petrova.";
    let second = open_applied(&tabs, cx, dir.path(), "second.md", text, &[]);
    let view = view_of(&tabs, cx, second);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        view.editor
            .update(cx, |editor, cx| editor.set_selection(0..10, cx));
        view.add_manual_candidate(Some(person), window, cx);
    });
    draw(cx);
    click_toolbar(cx, "direct-cancel-addition");
    let settle = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(800));
            cx.run_until_parked();
        }
    };
    settle(cx);
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let view = view_of(&tabs, cx, second);
    let unique = |cx: &mut VisualTestContext, view: &Entity<DocumentView>| {
        let exported = view.read_with(cx, |view, _| crate::names::held(view.pii.review()));
        let mut seen: Vec<(String, String)> = Vec::new();
        for e in exported.iter().filter(|e| !e.id.is_empty()) {
            for alias in std::iter::once(&e.alias).chain(&e.previous) {
                let other = seen.iter().find(|(a, id)| a == alias && *id != e.id);
                assert!(other.is_none(), "{alias}: {exported:?}");
                seen.push((alias.clone(), e.id.clone()));
            }
        }
    };
    // Marked again, as a scan finds it: the same identity.
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.set_selection(0..10, cx));
        view.add_manual_candidate(Some(person), window, cx);
    });
    unique(cx, &view);
    settle(cx);
    unique(cx, &view);
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    unique(cx, &view);
}

/// Property test seed 692: an Unfiled document merges a name into another
/// and moves into a Project that gives the merged name's alias to someone
/// else; its review keeps no earlier alias that names that other person.
#[gpui::test]
fn a_moved_merge_keeps_no_earlier_alias_the_project_gives_another(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let person = mdoc_pii::Category::Person;
    let text = "Anna Petrova signed.";
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "first.md",
        text,
        &[("Anna Petrova", person)],
    );
    let text = "Boris Ivanov met Carl Diaz.";
    let names = [("Boris Ivanov", person), ("Carl Diaz", person)];
    let second = open_applied(&tabs, cx, dir.path(), "second.md", text, &names);
    let project = new_project(&tabs, cx, first);
    let view = view_of(&tabs, cx, second);
    let text = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(text(cx), "PERSON_2 met PERSON_3.");
    rename(&tabs, cx, first, "PERSON_1", "CLIENT");
    rename(&tabs, cx, second, "PERSON_2", "CLIENT");
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "CLIENT").unwrap();
        let into = crate::names::called(review, "PERSON_3").unwrap();
        view.merge_identities(from, into, cx);
    });
    cx.run_until_parked();
    move_tab(&tabs, cx, second, Some(&project));
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
    let view = view_of(&tabs, cx, second);
    let exported = view.read_with(cx, |view, _| crate::names::held(view.pii.review()));
    let anna = (project_rows(&tabs, cx, &project).into_iter())
        .find(|i| i.alias == "CLIENT")
        .unwrap()
        .id;
    for e in &exported {
        let names = std::iter::once(&e.alias).chain(&e.previous);
        assert!(
            !names.into_iter().any(|a| a == "CLIENT") || e.id == anna,
            "{exported:?}"
        );
    }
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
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
}

/// The case review round 2 found: A is `PERSON_1`, renamed `WITNESS`,
/// merged into B and saved, then Undo. The Undo unmerges it in both
/// members and the Project (#1527 Decision 39): each alias A ever had
/// names A's id, B's names B's, and a reply with any of them restores its
/// own person.
#[gpui::test]
fn a_renamed_name_merged_and_saved_comes_apart_on_undo(cx: &mut TestAppContext) {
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
    // Copied while Anna was `PERSON_1`.
    copy_text(&first, m.cx);
    first.update(m.cx, |view, cx| {
        let anna = crate::names::called(view.pii.review(), "PERSON_1").unwrap();
        view.rename_identity(anna, "WITNESS", cx).unwrap();
        view.review_changed(cx);
    });
    m.settle();
    assert_eq!(m.text(&second), "PERSON_2 saw WITNESS.");
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "WITNESS").unwrap();
        let into = crate::names::called(review, "PERSON_2").unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    assert_eq!(m.text(&second), "PERSON_2 saw PERSON_2.");
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&first), "WITNESS met PERSON_2.");
    assert_eq!(m.text(&second), "PERSON_2 saw WITNESS.");
    let mapping = project_rows(&m.tabs, m.cx, &m.project);
    // The group a name shows in: its links followed to their end.
    let root = |id: &str| {
        let mut id = id.to_string();
        while let Some(next) = (mapping.iter())
            .find(|i| i.id == id)
            .and_then(|i| i.merged_into.clone())
        {
            id = next;
        }
        id
    };
    let ids: Vec<HashSet<String>> = ["PERSON_1", "WITNESS", "PERSON_2"]
        .iter()
        .map(|alias| {
            (mapping.iter())
                .filter(|i| i.alias == *alias || i.previous.iter().any(|p| p == alias))
                .map(|i| root(&i.id))
                .collect()
        })
        .collect();
    assert!(ids.iter().all(|id| id.len() == 1), "{mapping:?}");
    assert_eq!(ids[0], ids[1], "{ids:?}");
    assert_ne!(ids[1], ids[2], "{ids:?}");
    let boris = m.paste(&first, "PERSON_2 signed.");
    assert_eq!(m.restored(&boris), "Boris Ivanov signed.");
    for view in [&first, &second] {
        let reply = m.paste(view, "WITNESS signed.");
        assert_eq!(m.restored(&reply), "Anna Petrova signed.");
    }
    // `PERSON_1`, an alias a rename gave up, the Project restores.
    let saved = vault(&m.tabs, m.cx)
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Project(m.project.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1 signed.".into(),
        })
        .unwrap();
    assert_eq!(m.restored(&saved.id), "Anna Petrova signed.");
}

/// Review of #1542, round 3, finding 3: a merge into an identity another
/// member lacks reaches it, and its Undo where it was made unmerges it
/// there too (#1527 Decision 39).
#[gpui::test]
fn a_merge_into_a_name_another_member_lacks_comes_apart_on_undo(cx: &mut TestAppContext) {
    // One category: the door links no two (names.md, The door).
    let names = [("Anna Petrova", Person)];
    let mut m = members(
        cx,
        ["Anna Petrova paid Boris Ivanov.", "Anna Petrova met."],
        &names,
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    assert_eq!(m.text(&second), "PERSON_1 met.");
    m.mark(&first, "Boris Ivanov");
    m.apply(&first);
    // The table never gives an alias again, so the new name's number is
    // the table's next, whatever the join used before.
    let boris = m
        .text(&first)
        .split(' ')
        .nth(2)
        .unwrap()
        .trim_end_matches('.')
        .to_string();
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "PERSON_1").unwrap();
        let into = crate::names::called(review, &boris).unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    assert_eq!(
        m.text(&second),
        format!("{boris} met."),
        "it follows the merge"
    );
    m.undo(&first);
    m.settle();
    assert_eq!(m.text(&second), "PERSON_1 met.");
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
        view.merge_identities(from, into, cx);
        view.key_of("ORG_1")
    });
    m.settle();
    let id = m.project.clone();
    m.tabs
        .update(m.cx, |tabs, cx| tabs.forget_project_group(&id, &into, cx));
    m.settle();
    m.undo(&first);
    m.settle();
    let stored = project_rows(&m.tabs, m.cx, &m.project);
    let known: Vec<String> = (stored.iter()).flat_map(|i| i.originals.clone()).collect();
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
    let acme = m
        .text(&first)
        .split(' ')
        .nth(4)
        .unwrap()
        .trim_end_matches('.')
        .to_string();
    let elm = first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, &acme).unwrap();
        let elm = review.identity(from).unwrap().key.clone();
        view.merge_identities(from, into, cx);
        elm
    });
    let id = m.project.clone();
    m.tabs
        .update(m.cx, |tabs, cx| tabs.forget_project_group(&id, &elm, cx));
    let aliases = |m: &mut Members| live_aliases(m, &id);
    m.settle();
    let settled = aliases(&mut m);
    for _ in 0..3 {
        m.settle();
        assert_eq!(aliases(&mut m), settled, "each fold renumbers again");
    }
    let reserved = reserved(&mut m, &id);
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
            .update(m.cx, |tabs, cx| tabs.forget_project_group(&id, key, cx));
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
        view.merge_identities(from, into, cx);
    });
    let aliases = |m: &mut Members| live_aliases(m, &id);
    m.settle();
    let settled = aliases(&mut m);
    for _ in 0..4 {
        m.cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        m.cx.run_until_parked();
        assert_eq!(aliases(&mut m), settled, "each fold numbers it again");
    }
    let reserved = reserved(&mut m, &id);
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
    let boris = second.read_with(m.cx, |view, _| crate::names::held(view.pii.review()));
    let boris = (boris.iter()).find(|b| b.originals.iter().any(|o| &**o == "Boris Ivanov"));
    assert_ne!(boris.unwrap().alias, marked.1, "{boris:?}");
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

/// The aliases Project `id`'s forgotten names keep for good.
/// The Project's live names' aliases, each with its earlier ones, sorted.
fn live_aliases(m: &mut Members<'_>, id: &str) -> Vec<(String, Vec<String>)> {
    let owner = mdoc_vault::Owner::Project(id.to_string());
    let table = vault(&m.tabs, m.cx).names(&owner).unwrap().table();
    let mut aliases: Vec<_> = (table.names.iter())
        .filter(|name| !name.forgotten)
        .map(|name| (name.alias.clone(), name.earlier.clone()))
        .collect();
    aliases.sort();
    aliases
}

fn reserved(m: &mut Members<'_>, id: &str) -> Vec<String> {
    let owner = mdoc_vault::Owner::Project(id.to_string());
    let table = vault(&m.tabs, m.cx).names(&owner).unwrap().table();
    (table.names.iter())
        .filter(|name| name.forgotten)
        .flat_map(|name| std::iter::once(name.alias.clone()).chain(name.earlier.clone()))
        .collect()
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
    copy_text(&second, m.cx);
    second.update_in(m.cx, |view, window, cx| view.fill_reply(&reply, window, cx));
    m.settle();
    let vault = vault(&m.tabs, m.cx);
    let saved = (vault.replies().into_iter())
        .map(|summary| vault.reply(&summary.id).unwrap())
        .find(|stored| stored.markdown == reply)
        .expect("the box's reply is saved");
    let [token] = &saved.tokens[..] else {
        panic!("{:?}", saved.tokens);
    };
    assert_eq!(token.name.as_deref(), Some(key.as_str()));
    assert_eq!(&saved.markdown[token.start..token.end], alias);
    assert_eq!(m.restored(&saved.id), "Boris Ivanov agrees.");
}

/// A group forgotten whole shows each name as itself in an open member at
/// once, the one merged in with its own alias (#1743 item 8).
#[gpui::test]
fn a_group_forgotten_whole_shows_each_name_as_itself_at_once(cx: &mut TestAppContext) {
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
        view.merge_identities(from, into, cx);
        view.key_of("ORG_1")
    });
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_1, paid.");
    let id = m.project.clone();
    m.tabs
        .update(m.cx, |tabs, cx| tabs.forget_project_group(&id, &into, cx));
    m.settle();
    assert_eq!(m.text(&first), "ORG_1, also ORG_2, paid.");
}

/// A merge in one member reaches the other, replaced mentions and all, and
/// an Undo where it was made unmerges it in the Project's table: both
/// members follow (#1527 Decision 39).
#[gpui::test]
fn a_saved_merges_undo_unmerges_it_in_both_members(cx: &mut TestAppContext) {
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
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
    assert_eq!(
        m.names(),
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
        let from = crate::names::called(review, "ORG_2").unwrap();
        let into = crate::names::called(review, "ORG_1").unwrap();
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

/// The last look at #1438: a document that follows a link made in another,
/// or that is opened again after one, has the linked name under the alias
/// its text shows alone, and apart again once the link is undone.
#[gpui::test]
fn a_linked_name_goes_by_the_alias_its_text_shows_alone(cx: &mut TestAppContext) {
    // The second document has only the short name.
    let mut m = members(
        cx,
        ["Mia, or Maya Bennett, paid.", "Mia wrote. Mia left."],
        &[("Mia", Person)],
    );
    let (first, second) = (m.first.clone(), m.second.clone());
    // Its places by alias: what the list shows a row for.
    let places = |m: &mut Members<'_>, view: &Entity<DocumentView>, alias: &str| {
        view.read_with(m.cx, |view, _| {
            let review = view.pii.review();
            crate::names::called(review, alias).map_or(0, |id| review.identity_count(id))
        })
    };
    assert_eq!(m.text(&second), "PERSON_1 wrote. PERSON_1 left.");
    m.mark(&first, "Maya Bennett");
    m.apply(&first);
    let maya = (m.text(&first).split(' ').nth(2).unwrap())
        .trim_end_matches(',')
        .to_string();
    first.update(m.cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::called(review, "PERSON_1").unwrap();
        let into = crate::names::called(review, &maya).unwrap();
        view.merge_identities(from, into, cx);
    });
    m.settle();
    assert_eq!(m.text(&second), format!("{maya} wrote. {maya} left."));
    assert_eq!(places(&mut m, &second, &maya), 2);
    assert_eq!(places(&mut m, &second, "PERSON_1"), 0);

    let id = first.read_with(m.cx, |view, _| view.session.document.id().unwrap());
    let tab = m.first_tab;
    m.tabs
        .update_in(m.cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    m.cx.run_until_parked();
    let mdoc_store::document_id::DocumentId::Vault(document) = id.clone();
    m.tabs.update_in(m.cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    m.cx.run_until_parked();
    let tabs = m.tabs.clone();
    let tab = (m.cx).update(|_, cx| tabs.read(cx).find_document(&id, None, cx).unwrap());
    let first = view_of(&tabs, m.cx, tab);
    assert_eq!(m.text(&first), format!("{maya}, or {maya}, paid."));
    assert_eq!(places(&mut m, &first, &maya), 2);
    assert_eq!(places(&mut m, &first, "PERSON_1"), 0);

    let (tabs, project) = (m.tabs.clone(), m.project.clone());
    (m.cx).update(|_, cx| {
        let table = tabs.read(cx).project_names(&project).unwrap();
        let table: &dyn crate::names::Names = &*table;
        let mia = (table.names().into_iter())
            .find(|name| name.merged_into.is_some())
            .unwrap();
        table.unmerge(&mia.id).unwrap();
    });
    tabs.update(m.cx, |tabs, cx| tabs.project_names_changed(&project, cx));
    m.settle();
    assert_eq!(m.text(&first), format!("PERSON_1, or {maya}, paid."));
    assert_eq!(places(&mut m, &first, "PERSON_1"), 1);
    assert_eq!(places(&mut m, &first, &maya), 1);
    assert_eq!(places(&mut m, &second, "PERSON_1"), 2);
}

/// "Maya Bennett met Daniel Bennett. Acme paid.", nothing replaced: Maya is
/// made an organization in the letter, then a person again elsewhere in the
/// Project, which the letter follows with no text to rewrite.
fn maya_a_person_again(cx: &mut TestAppContext) -> Members<'_> {
    let text = "Maya Bennett met Daniel Bennett. Acme paid.";
    let m = members(cx, [text, "Nothing here."], &[]);
    let first = m.first.clone();
    let found = [("Maya Bennett", Person), ("Acme", Organization)].map(|(name, category)| {
        let start = text.find(name).unwrap();
        mdoc_pii::Detection {
            range: start..start + name.len(),
            category,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        }
    });
    first.update(m.cx, |view, cx| view.scan_finding(found.to_vec(), cx));
    m.cx.run_until_parked();
    let maya = first.update(m.cx, |view, cx| {
        let (maya, key) = identity_with(view, "Maya Bennett");
        view.categorize_identity(maya, Organization, cx);
        key
    });
    m.cx.run_until_parked();
    let owner = mdoc_vault::Owner::Project(m.project.clone());
    let names = vault(&m.tabs, m.cx).names(&owner).unwrap();
    mdoc_pii::names::Names::set_category(names.as_ref(), &maya, Person).unwrap();
    let project = m.project.clone();
    m.tabs
        .update(m.cx, |tabs, cx| tabs.project_names_changed(&project, cx));
    m.cx.run_until_parked();
    m
}

/// The identity of the name holding `wording` in `view`, and that name's id.
fn identity_with(view: &DocumentView, wording: &str) -> (u64, String) {
    let review = view.pii.review();
    let name = (crate::names::held(review).into_iter())
        .find(|name| name.originals.iter().any(|o| **o == *wording))
        .unwrap();
    (
        crate::names::identity_of(review, &name.id).unwrap(),
        name.id,
    )
}

/// A letter that follows a category changed elsewhere has its proposals as
/// the table has the name, though no text changed: a lone surname that may
/// be another person's waits for its answer, and Replace all leaves it as
/// written, never under the name's alias (#2047).
#[gpui::test]
fn a_category_changed_elsewhere_leaves_a_doubtful_surname_to_decide(cx: &mut TestAppContext) {
    let mut m = maya_a_person_again(cx);
    let first = m.first.clone();
    m.apply(&first);
    assert_eq!(m.text(&first), "PERSON_1 met Daniel Bennett. ORG_1 paid.");
}

/// A merge across categories refused after that leaves the surname to
/// decide too.
#[gpui::test]
fn a_refused_merge_leaves_a_doubtful_surname_to_decide(cx: &mut TestAppContext) {
    let mut m = maya_a_person_again(cx);
    let first = m.first.clone();
    first.update(m.cx, |view, cx| {
        let maya = identity_with(view, "Maya Bennett").0;
        let acme = identity_with(view, "Acme").0;
        view.merge_identities(maya, acme, cx);
        let apart = identity_with(view, "Maya Bennett").0 != identity_with(view, "Acme").0;
        assert!(apart, "a merge across categories is refused");
        let doubtful = view.pii.review().uncertain_mentions();
        assert_eq!(doubtful.len(), 1, "{doubtful:?}");
    });
    m.apply(&first);
    let replaced = m.text(&first);
    assert!(replaced.contains("met Daniel Bennett."), "{replaced}");
}
