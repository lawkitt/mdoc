//! The Undo offered after a move, once names changed since (#1527
//! Decision 20): moving back then could give one alias two names.
use crate::workspace::tests::*;
use mdoc_pii::Category::Person;

/// A name forgotten in the Project a document moved into: its Undo is
/// refused with one plain notice, and the document stays where it is.
#[gpui::test]
fn a_move_is_not_undone_once_its_projects_names_changed(cx: &mut TestAppContext) {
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
    let anna = (vault(&tabs, cx).project(&project).unwrap().mapping)
        .identity_named("PERSON_1")
        .unwrap()
        .id
        .clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &anna, cx)
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    cx.run_until_parked();
    assert_eq!(project_of_tab(&tabs, cx, second), Some(project.clone()));
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert_eq!(stored.project.as_deref(), Some(project.as_str()));
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    let refused = "\u{201c}receipt\u{201d} was not moved back: names changed since the move.";
    assert_eq!(notice.as_deref(), Some(refused));
}

/// Let pending writes run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

/// A merge made while Unfiled travels into the Project with the move back
/// (#1542's last review, finding 3). Undoing that move never takes the link
/// out: a merge that reached the Project stays (#1527 Decision 19). With
/// the other member open and following the link, the names changed since
/// the move, so the Undo is refused (Decision 20).
#[gpui::test]
fn undoing_a_move_that_brought_a_merge_leaves_the_link(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd, also Elm Row LLP, paid.",
        &names,
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Elm Row LLP and Northwind Ltd met.",
        &names,
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, first, None);
    settle(cx);
    let view = |cx: &mut VisualTestContext, tab| {
        cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
    };
    let text = |cx: &mut VisualTestContext, tab| {
        let view = view(cx, tab);
        cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
    };
    view(cx, first).update(cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_1").unwrap();
        let into = review.identity_by_alias("ORG_2").unwrap();
        view.merge_identities(from, into, cx);
    });
    settle(cx);
    move_tab(&tabs, cx, first, Some(&project));
    settle(cx);
    let linked = |cx: &mut VisualTestContext| {
        let mapping = vault(&tabs, cx).project(&project).unwrap().mapping;
        (mapping.identities.iter()).any(|i| i.merged_into.is_some() || !i.folded.is_empty())
    };
    assert!(linked(cx), "the merge reached the Project");
    assert_eq!(text(cx, second), "ORG_2 and ORG_2 met.");
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    let refused = notice.is_some_and(|n| n.ends_with("names changed since the move."));
    assert!(refused, "refused with its notice");
    assert_eq!(project_of_tab(&tabs, cx, first), Some(project.clone()));
    assert!(linked(cx), "the Project keeps the link");
    assert_eq!(
        text(cx, second),
        "ORG_2 and ORG_2 met.",
        "the other member stays merged"
    );
}

/// A merge made while Unfiled travels into the Project with the move back
/// (#1542's last review, finding 3). Undoing that move never takes the link
/// out: with no other member open, the Undo takes the document back
/// Unfiled, still merged, and the Project keeps the link, which the other
/// member follows once opened.
#[gpui::test]
fn undoing_a_move_that_brought_a_merge_alone_leaves_the_link(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd, also Elm Row LLP, paid.",
        &names,
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Elm Row LLP and Northwind Ltd met.",
        &names,
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, first, None);
    settle(cx);
    let view = |cx: &mut VisualTestContext, tab| {
        cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
    };
    let text = |cx: &mut VisualTestContext, tab| {
        let view = view(cx, tab);
        cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
    };
    view(cx, first).update(cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias("ORG_1").unwrap();
        let into = review.identity_by_alias("ORG_2").unwrap();
        view.merge_identities(from, into, cx);
    });
    settle(cx);
    let doc_b = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(second, window, cx));
    settle(cx);
    move_tab(&tabs, cx, first, Some(&project));
    settle(cx);
    let linked = |cx: &mut VisualTestContext| {
        let mapping = vault(&tabs, cx).project(&project).unwrap().mapping;
        (mapping.identities.iter()).any(|i| i.merged_into.is_some() || !i.folded.is_empty())
    };
    assert!(linked(cx), "the merge reached the Project");
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, first), None, "moved back");
    assert_eq!(text(cx, first), "ORG_2, also ORG_2, paid.", "still merged");
    assert!(linked(cx), "the Project keeps the link");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(doc_b.clone(), window, cx)
    });
    settle(cx);
    let reopened = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_eq!(
        text(cx, reopened),
        "ORG_2 and ORG_2 met.",
        "it follows the link"
    );
}
