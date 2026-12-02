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
