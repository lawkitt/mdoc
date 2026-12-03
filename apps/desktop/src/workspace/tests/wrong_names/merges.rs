//! Merges across two members, by hand: what the search reaches seldom.
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

fn text(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
}

fn merge(view: &Entity<DocumentView>, cx: &mut VisualTestContext, from: &str, into: &str) {
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias(from).unwrap();
        let into = review.identity_by_alias(into).unwrap();
        view.merge_identities(from, into, cx);
    });
    settle(cx);
}

fn undo(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
}

/// A merge made in one member reaches the Project, so its Undo there
/// leaves it standing in both (#1527 Decision 19), and so does an Undo of
/// that member's next step.
#[gpui::test]
fn an_undo_in_one_member_leaves_the_others_merge(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let orgs = [
        ("Northwind Ltd", Organization),
        ("Elm Row LLP", Organization),
    ];
    let a = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd and Elm Row LLP met Clara Moss.",
        &orgs,
    );
    let project = new_project(&tabs, cx, a);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let b = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Elm Row LLP paid Northwind Ltd.",
        &orgs,
    );
    move_tab(&tabs, cx, b, Some(&project));
    settle(cx);
    let (a, b) = (view_of(&tabs, cx, a), view_of(&tabs, cx, b));
    assert_eq!(text(&a, cx), "ORG_1 and ORG_2 met Clara Moss.");
    assert_eq!(text(&b, cx), "ORG_2 paid ORG_1.");
    merge(&a, cx, "ORG_2", "ORG_1");
    assert_eq!(text(&b, cx), "ORG_1 paid ORG_1.", "A's merge reached B");
    undo(&a, cx);
    assert_eq!(text(&a, cx), "ORG_1 and ORG_1 met Clara Moss.", "it stays");
    assert_eq!(text(&b, cx), "ORG_1 paid ORG_1.", "A's Undo left B");
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    assert!(
        notice.is_some_and(|n| n.contains("merged")),
        "the notice says so"
    );
    // A's next step, and its Undo.
    a.update_in(cx, |view, window, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("Clara Moss").unwrap();
        view.pii.set_reviewing(true);
        (view.pii.review_mut())
            .add_manual(&source, start..start + "Clara Moss".len(), Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    settle(cx);
    assert_eq!(text(&a, cx), "ORG_1 and ORG_1 met PERSON_1.");
    undo(&a, cx);
    assert_eq!(
        text(&a, cx),
        "ORG_1 and ORG_1 met Clara Moss.",
        "the merge stands in A"
    );
    assert_eq!(text(&b, cx), "ORG_1 paid ORG_1.", "the merge stands in B");
    let elm = (project_of(&tabs, cx, &project)
        .mapping
        .identities
        .into_iter())
    .find(|identity| identity.originals.iter().any(|o| o == "Elm Row LLP"))
    .unwrap();
    assert!(elm.merged_into.is_some(), "the Project keeps the merge");
}

/// Two members mark one new name before either folds: the second joins
/// the first's, so the Project holds it once and both show one alias, and
/// no notice calls it a merge (#1568, #1527 Decision 3).
#[gpui::test]
fn two_members_marking_one_new_name_save_it_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let org = |name| [(name, Organization)];
    let a = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd met Clara Moss.",
        &org("Northwind Ltd"),
    );
    let project = new_project(&tabs, cx, a);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let b = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Elm Row LLP paid Clara Moss.",
        &org("Elm Row LLP"),
    );
    move_tab(&tabs, cx, b, Some(&project));
    settle(cx);
    tabs.update(cx, |tabs, _| tabs.notices.dismiss());
    let (a, b) = (view_of(&tabs, cx, a), view_of(&tabs, cx, b));
    // Both marks before either fold.
    for view in [&a, &b] {
        view.update_in(cx, |view, window, cx| {
            let source = view.editor.read(cx).text().to_owned();
            let start = source.find("Clara Moss").unwrap();
            view.pii.set_reviewing(true);
            (view.pii.review_mut())
                .add_manual(&source, start..start + "Clara Moss".len(), Person)
                .unwrap();
            view.apply_all_pii(&PiiApplyAll, window, cx);
        });
    }
    settle(cx);
    let claras: Vec<_> = (project_of(&tabs, cx, &project)
        .mapping
        .identities
        .into_iter())
    .filter(|identity| identity.originals.iter().any(|o| o == "Clara Moss"))
    .collect();
    assert_eq!(claras.len(), 1, "one Clara: {claras:?}");
    let alias = &claras[0].alias;
    assert_eq!(text(&a, cx), format!("ORG_1 met {alias}."));
    assert_eq!(text(&b, cx), format!("ORG_2 paid {alias}."));
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    assert!(notice.is_none(), "no notice: {notice:?}");
}

fn project_of(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) -> mdoc_vault::Project {
    project(tabs, cx, id)
}
