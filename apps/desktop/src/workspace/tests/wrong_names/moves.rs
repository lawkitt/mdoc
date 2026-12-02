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

/// The names of Project `id` that hold `wordings`: each one's alias and
/// whether a link joins it to another.
fn held(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    wordings: &[&str],
) -> Vec<(String, bool)> {
    let mapping = vault(tabs, cx).project(id).unwrap().mapping;
    (mapping.identities.iter())
        .filter(|i| i.originals.iter().any(|o| wordings.contains(&o.as_str())))
        .map(|i| {
            // A merge's link; `folded` is one name met in two documents.
            let linked = i.merged_into.is_some()
                || (mapping.identities.iter()).any(|j| j.merged_into.as_ref() == Some(&i.id));
            (i.alias.clone(), linked)
        })
        .collect()
}

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

fn text(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> String {
    let view = view_of(tabs, cx, tab);
    cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
}

fn merge(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64, from: &str, into: &str) {
    view_of(tabs, cx, tab).update(cx, |view, cx| {
        let review = view.pii.review();
        let from = review.identity_by_alias(from).unwrap();
        let into = review.identity_by_alias(into).unwrap();
        view.merge_identities(from, into, cx);
    });
    settle(cx);
}

const ORGS: [(&str, mdoc_pii::Category); 2] = [
    ("Northwind Ltd", mdoc_pii::Category::Organization),
    ("Elm Row LLP", mdoc_pii::Category::Organization),
];
const WORDINGS: [&str; 2] = ["Northwind Ltd", "Elm Row LLP"];

/// A merge made Unfiled arrives whole in a Project that holds none of its
/// names, link and all (the move rule). Undoing that move never leaves the
/// two names apart there: they go with the document, or stay linked.
#[gpui::test]
fn undoing_a_move_that_brought_a_whole_merge_never_splits_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Clara Moss met them.",
        &[("Clara Moss", mdoc_pii::Category::Person)],
    );
    let project = new_project(&tabs, cx, other);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd, also Elm Row LLP, paid.",
        &ORGS,
    );
    merge(&tabs, cx, tab, "ORG_1", "ORG_2");
    assert_eq!(text(&tabs, cx, tab), "ORG_2, also ORG_2, paid.");
    move_tab(&tabs, cx, tab, Some(&project));
    settle(cx);
    let arrived = held(&tabs, cx, &project, &WORDINGS);
    assert_eq!(arrived.len(), 2, "both arrived: {arrived:?}");
    assert!(
        arrived.iter().all(|(_, linked)| *linked),
        "with their link: {arrived:?}"
    );
    let shown = text(&tabs, cx, tab);
    assert!(
        shown.starts_with("ORG_") && shown.contains(", also "),
        "{shown}"
    );
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    let after = held(&tabs, cx, &project, &WORDINGS);
    assert!(
        after.is_empty() || after.iter().all(|(_, linked)| *linked),
        "never apart in the Project: {after:?}"
    );
    if project_of_tab(&tabs, cx, tab).is_none() {
        assert_eq!(
            text(&tabs, cx, tab),
            "ORG_2, also ORG_2, paid.",
            "still merged"
        );
    }
}

/// A merge made Unfiled meets a Project holding its names apart: the move
/// takes the group apart there and says so, and its Undo moves the document
/// back with nothing linked in the Project.
#[gpui::test]
fn undoing_a_move_that_took_a_merge_apart_links_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Northwind Ltd, also Elm Row LLP, paid.",
        &ORGS,
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Elm Row LLP and Northwind Ltd met.",
        &ORGS,
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, first, None);
    settle(cx);
    merge(&tabs, cx, first, "ORG_1", "ORG_2");
    assert_eq!(text(&tabs, cx, first), "ORG_2, also ORG_2, paid.");
    move_tab(&tabs, cx, first, Some(&project));
    settle(cx);
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    assert!(
        notice.is_some_and(|n| n.contains("are apart here")),
        "the notice"
    );
    assert_eq!(
        text(&tabs, cx, first),
        "ORG_1, also ORG_2, paid.",
        "apart here"
    );
    assert_eq!(text(&tabs, cx, second), "ORG_2 and ORG_1 met.");
    let apart = [("ORG_1".to_string(), false), ("ORG_2".to_string(), false)];
    assert_eq!(held(&tabs, cx, &project, &WORDINGS), apart);
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, first), None, "moved back");
    assert_eq!(
        held(&tabs, cx, &project, &WORDINGS),
        apart,
        "nothing linked"
    );
    assert_eq!(text(&tabs, cx, second), "ORG_2 and ORG_1 met.");
}
