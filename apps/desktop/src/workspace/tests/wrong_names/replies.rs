//! Replies saved bound to the wrong alias, found by review rather than by
//! the search: each restores a token as no one, where the box restored it.
use crate::workspace::{PasteAiResponse, tests::*};
use mdoc_pii::Category::Person;

/// Let the box's pause end and its save run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

/// The Reply page's restored text.
fn page_text(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
        page.restored().text.clone()
    })
}

/// A reply that names Anna by her alias before a rename restores her in the
/// box, and so on its saved page.
#[gpui::test]
fn a_reply_in_an_earlier_alias_restores_once_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    // The mapping panel's Rename rewrites every mention, so the review keeps
    // no earlier alias; one it still gives (text holding it) is set here.
    view.update(cx, |view, cx| {
        let review = view.pii.review_mut();
        let anna = review.identity_by_alias("PERSON_1").unwrap();
        review.rename_identity(anna, "WITNESS").unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 signed for ORG_1.", window, cx)
    });
    settle(cx);
    let restored = "Anna Petrova signed for Northwind Traders Ltd.";
    let (boxed, id) = view.update(cx, |view, _| {
        view.refresh_reply();
        (view.reply.restored().text.clone(), view.reply.saved_id())
    });
    assert_eq!(boxed, restored);
    let id = id.expect("the box saved its reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored);
}

/// Paste AI Reply in one member restores an alias only another member of
/// its Project uses, as the Project's names give it.
#[gpui::test]
fn a_pasted_reply_restores_another_members_alias(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Boris Ivanov paid.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let text = |cx: &mut VisualTestContext, tab| {
        cx.update(|_, cx| {
            let view = tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone();
            view.read(cx).editor.read(cx).text().to_owned()
        })
    };
    assert_eq!(text(cx, first), "PERSON_1 signed.");
    assert_eq!(text(cx, second), "PERSON_2 paid.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 was paid by PERSON_2.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova was paid by Boris Ivanov."
    );
}

/// Two members give two names one custom alias before their folds, the
/// second by "Use it anyway" (#1532), and a reply is pasted in it: the
/// alias moved to its name at once, and the saved reply names it.
#[gpui::test]
fn a_reply_keeps_its_name_when_the_fold_gives_its_alias_away(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &[("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Elm Row LLP paid.",
        &[("Elm Row LLP", Organization)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let (first, second) = (cx_view(&tabs, cx, first), cx_view(&tabs, cx, second));
    for (view, alias) in [(&second, "ORG_2"), (&first, "ORG_1")] {
        view.update(cx, |view, cx| {
            let id = view.pii.review().identity_by_alias(alias).unwrap();
            view.rename_identity_anyway(id, "CLIENT", cx).unwrap();
        });
    }
    let northwind = first.read_with(cx, |view, _| view.key_of("CLIENT"));
    first.update_in(cx, |view, window, cx| {
        view.fill_reply("CLIENT agrees.", window, cx)
    });
    settle(cx);
    let id = (first.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    // The move gave CLIENT to Northwind in the Project at once.
    let holder = (project_names(&tabs, cx, &project).into_iter())
        .find(|(alias, _)| alias == "CLIENT")
        .map(|(_, originals)| originals);
    assert_eq!(holder, Some(vec!["Northwind Ltd".to_string()]));
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    assert_eq!(saved.markdown, "CLIENT agrees.");
    let bound: Vec<_> = (saved.bindings.iter())
        .map(|b| (b.alias.as_str(), b.identity.as_str()))
        .collect();
    assert_eq!(bound, [("CLIENT", northwind.as_str())]);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), "Northwind Ltd agrees.");
}

/// A reply saved under the name that held a custom alias still restores
/// that name after "Use it anyway" moves the alias away (#1532): it binds
/// by id (#1577).
#[gpui::test]
fn a_reply_saved_before_a_move_keeps_its_name(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &[("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Elm Row LLP paid.",
        &[("Elm Row LLP", Organization)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let (first, second) = (cx_view(&tabs, cx, first), cx_view(&tabs, cx, second));
    second.update(cx, |view, cx| {
        let id = view.pii.review().identity_by_alias("ORG_2").unwrap();
        view.rename_identity(id, "CLIENT", cx).unwrap();
    });
    settle(cx);
    let elm = second.read_with(cx, |view, _| view.key_of("CLIENT"));
    second.update_in(cx, |view, window, cx| {
        view.fill_reply("CLIENT agrees.", window, cx)
    });
    settle(cx);
    let id = (second.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    first.update(cx, |view, cx| {
        let id = view.pii.review().identity_by_alias("ORG_1").unwrap();
        assert!(view.rename_identity(id, "CLIENT", cx).is_err());
        view.rename_identity_anyway(id, "CLIENT", cx).unwrap();
    });
    settle(cx);
    let holder = (project_names(&tabs, cx, &project).into_iter())
        .find(|(alias, _)| alias == "CLIENT")
        .map(|(_, originals)| originals);
    assert_eq!(holder, Some(vec!["Northwind Ltd".to_string()]));
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    let bound: Vec<_> = (saved.bindings.iter())
        .map(|b| (b.alias.as_str(), b.identity.as_str()))
        .collect();
    assert_eq!(bound, [("CLIENT", elm.as_str())]);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), "Elm Row LLP agrees.");
}

/// The same through Paste AI Reply: CLIENT moved to the name the tab
/// spelt it for, and the reply, bound to that name's id, restores it.
#[gpui::test]
fn a_pasted_reply_keeps_its_name_when_the_fold_gives_its_alias_away(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &[("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Elm Row LLP paid.",
        &[("Elm Row LLP", Organization)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let (first_view, second_view) = (cx_view(&tabs, cx, first), cx_view(&tabs, cx, second));
    for (view, alias) in [(&second_view, "ORG_2"), (&first_view, "ORG_1")] {
        view.update(cx, |view, cx| {
            let id = view.pii.review().identity_by_alias(alias).unwrap();
            view.rename_identity_anyway(id, "CLIENT", cx).unwrap();
        });
    }
    let northwind = first_view.read_with(cx, |view, _| view.key_of("CLIENT"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("CLIENT agrees.".into()));
    first_view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    settle(cx);
    let holder = (project_names(&tabs, cx, &project).into_iter())
        .find(|(alias, _)| alias == "CLIENT")
        .map(|(_, originals)| originals);
    assert_eq!(holder, Some(vec!["Northwind Ltd".to_string()]), "the fold");
    let vault = vault(&tabs, cx);
    let replies = vault.replies();
    assert_eq!(replies.len(), 1);
    let saved = vault.reply(&replies[0].id).unwrap();
    let bound: Vec<_> = (saved.bindings.iter())
        .map(|b| (b.alias.as_str(), b.identity.as_str()))
        .collect();
    assert_eq!(bound, [("CLIENT", northwind.as_str())]);
    let id = replies[0].id.clone();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), "Northwind Ltd agrees.");
}

/// The view of tab `tab`.
fn cx_view(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

/// Project `id`'s names: each alias and its wordings.
fn project_names(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) -> Vec<(String, Vec<String>)> {
    (project(tabs, cx, id).mapping.identities.into_iter())
        .map(|identity| (identity.alias, identity.originals))
        .collect()
}

/// An Unfiled document's reply saved while two of its names are merged
/// keeps each token's own person: its mapping's only writer may undo the
/// merge (#1527 Decision 19), and its page then restores both, as the box
/// does.
#[gpui::test]
fn a_reply_saved_during_a_merge_restores_both_after_its_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loan.md",
        "Anna Petrova lent to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 owes PERSON_2.", window, cx)
    });
    settle(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = review.identity_by_alias("PERSON_1").unwrap();
        let boris = review.identity_by_alias("PERSON_2").unwrap();
        view.merge_identities(anna, boris, cx);
    });
    settle(cx);
    // An edit while merged: the box saves its text as it stands.
    let merged = view.read_with(cx, |view, _| view.reply.text().to_owned());
    view.update_in(cx, |view, window, cx| {
        view.fill_reply(&format!("{merged} Today."), window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    let restored = "Anna Petrova owes Boris Ivanov. Today.";
    let boxed = view.update(cx, |view, _| {
        view.refresh_reply();
        view.reply.restored().text.clone()
    });
    assert_eq!(boxed, restored, "the box");
    // Saved anew: one alias per person again, each bound to its own.
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    assert_eq!(saved.markdown, "PERSON_1 owes PERSON_2. Today.");
    assert_eq!(saved.bindings.len(), 2);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored, "the saved reply's page");
}

/// In a Project, a reply saved while its Project has two of its names
/// merged: the Undo keeps them merged (#1527 Decision 19), so the box, the
/// saved reply and its page all name the one person.
#[gpui::test]
fn a_reply_saved_during_a_projects_merge_keeps_it_after_an_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "loan.md",
        "Anna Petrova lent to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 owes PERSON_2.", window, cx)
    });
    settle(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = review.identity_by_alias("PERSON_1").unwrap();
        let boris = review.identity_by_alias("PERSON_2").unwrap();
        view.merge_identities(anna, boris, cx);
    });
    settle(cx);
    let merged = view.read_with(cx, |view, _| view.reply.text().to_owned());
    assert_eq!(merged, "PERSON_2 owes PERSON_2.");
    view.update_in(cx, |view, window, cx| {
        view.fill_reply(&format!("{merged} Today."), window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    let (text, boxed, reply) = view.update(cx, |view, cx| {
        view.refresh_reply();
        (
            view.editor.read(cx).text().to_owned(),
            view.reply.restored().text.clone(),
            view.reply.text().to_owned(),
        )
    });
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    let one = "Boris Ivanov owes Boris Ivanov. Today.";
    assert_eq!(text, "PERSON_2 lent to PERSON_2.", "the merge stays");
    assert_eq!(
        (reply.as_str(), boxed.as_str()),
        ("PERSON_2 owes PERSON_2. Today.", one)
    );
    assert!(notice.is_some_and(|n| n.starts_with("These names stay merged")));
    assert_eq!(saved.markdown, "PERSON_2 owes PERSON_2. Today.");
    // Each token keeps whom the box read it as (#1572): one alias, two ids,
    // both restoring as the one the merge left.
    assert_eq!(saved.bindings.len(), 2);
    assert_eq!(page_text(&tabs, cx), one, "the saved reply's page");
}

/// #1572: the box cleared after a save during a merge, then the merge
/// undone. The saved reply holds one alias for two people, but each token
/// keeps the id the box read it with, so its page restores each person
/// where they stood, with no box left to repair it.
#[gpui::test]
fn a_cleared_box_leaves_its_reply_naming_one_person_twice(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loan.md",
        "Anna Petrova lent to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 owes PERSON_2.", window, cx)
    });
    settle(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = review.identity_by_alias("PERSON_1").unwrap();
        let boris = review.identity_by_alias("PERSON_2").unwrap();
        view.merge_identities(anna, boris, cx);
    });
    settle(cx);
    let merged = view.read_with(cx, |view, _| view.reply.text().to_owned());
    view.update_in(cx, |view, window, cx| {
        view.fill_reply(&format!("{merged} Today."), window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    view.update_in(cx, |view, window, cx| view.fill_reply("", window, cx));
    settle(cx);
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    let page_id = id.clone();
    let saved = vault(&tabs, cx).reply(&page_id).unwrap();
    assert!(saved.markdown.contains("Today."), "the edit was saved");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova owes Boris Ivanov. Today.",
        "#1572: the saved reply restores one person twice"
    );
}
