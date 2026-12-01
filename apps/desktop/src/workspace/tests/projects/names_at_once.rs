//! Two open members of a Project that find names before either is folded
//! into it (#1505): each name keeps an alias of its own, so nothing is
//! renumbered, reverted or merged afterwards.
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
            .identities)
            .into_iter()
            .map(|identity| (identity.alias, identity.originals))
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
