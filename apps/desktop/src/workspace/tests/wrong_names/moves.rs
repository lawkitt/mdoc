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

/// A Project forgot a name; a document then moves in with that same name,
/// under the same id (#1569, property test seed 1772). The move adds the
/// name it brings (#1527 Decision 21): the Project restores the alias the
/// document shows.
#[gpui::test]
fn a_name_its_project_forgot_arrives_with_a_move_and_restores(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let clara = [("Clara Moss", Person)];
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Clara Moss signed.",
        &clara,
    );
    let first = new_project(&tabs, cx, letter);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    // A second member takes Clara's id there, then leaves for a Project of
    // its own, which forgets her.
    let note = open_applied(
        &tabs,
        cx,
        dir.path(),
        "note.md",
        "Clara Moss wrote.",
        &clara,
    );
    move_tab(&tabs, cx, note, Some(&first));
    settle(cx);
    let second = new_project(&tabs, cx, note);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let forgotten = (vault(&tabs, cx)
        .project(&second)
        .unwrap()
        .mapping
        .identities
        .iter())
    .find(|i| i.originals.iter().any(|o| o == "Clara Moss"))
    .expect("the second Project holds Clara")
    .id
    .clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&second, &forgotten, cx)
    });
    settle(cx);
    move_tab(&tabs, cx, letter, Some(&second));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, letter), Some(second.clone()));
    let shown = text(&tabs, cx, letter);
    let alias = shown
        .strip_suffix(" signed.")
        .expect("an alias")
        .to_string();
    let mapping = vault(&tabs, cx).project(&second).unwrap().mapping;
    let restores = (mapping.identities.iter())
        .find(|i| i.alias == alias)
        .map(|i| i.originals.clone());
    assert_eq!(restores, Some(vec!["Clara Moss".to_string()]), "{shown}");
    // It came under a new id, and keeps it: a move on still knows her, with
    // the wording she was written with (review finding 4).
    let third = new_project(&tabs, cx, letter);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let shown = text(&tabs, cx, letter);
    let alias = shown
        .strip_suffix(" signed.")
        .expect("an alias")
        .to_string();
    let mapping = vault(&tabs, cx).project(&third).unwrap().mapping;
    let restores = (mapping.identities.iter())
        .find(|i| i.alias == alias)
        .map(|i| i.originals.clone());
    assert_eq!(
        restores,
        Some(vec!["Clara Moss".to_string()]),
        "{shown} after a second move"
    );
}

/// Review of #1576 (Gemini, finding 5B): a name renamed in the moving
/// document, whose id the Project it joins forgot, arrives under a new id
/// without the alias it had: that is the forgotten name's there.
#[gpui::test]
fn a_renamed_name_its_project_forgot_arrives_without_its_old_alias(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let clara = [("Clara Moss", Person)];
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Clara Moss signed.",
        &clara,
    );
    let first = new_project(&tabs, cx, letter);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let note = open_applied(
        &tabs,
        cx,
        dir.path(),
        "note.md",
        "Clara Moss wrote.",
        &clara,
    );
    move_tab(&tabs, cx, note, Some(&first));
    settle(cx);
    let second = new_project(&tabs, cx, note);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let forgotten = (vault(&tabs, cx)
        .project(&second)
        .unwrap()
        .mapping
        .identities
        .iter())
    .find(|i| i.originals.iter().any(|o| o == "Clara Moss"))
    .expect("the second Project holds Clara")
    .clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&second, &forgotten.id, cx)
    });
    settle(cx);
    let view = cx.update(|_, cx| {
        tabs.read(cx)
            .tabs
            .get(letter)
            .unwrap()
            .view()
            .unwrap()
            .clone()
    });
    view.update(cx, |view, cx| {
        let id = view
            .pii
            .review()
            .identity_by_alias(&forgotten.alias)
            .unwrap();
        view.rename_identity(id, "CLARA", cx).unwrap();
    });
    settle(cx);
    move_tab(&tabs, cx, letter, Some(&second));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, letter), Some(second.clone()));
    let mapping = vault(&tabs, cx).project(&second).unwrap().mapping;
    let mut aliases = std::collections::HashSet::new();
    for identity in &mapping.identities {
        for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
            assert!(
                aliases.insert(alias.clone()),
                "{alias} twice in {mapping:?}"
            );
        }
    }
    let exported = view.read_with(cx, |view, _| view.pii.review().export_identities());
    assert!(
        !(exported.iter()).any(|e| e.previous.contains(&forgotten.alias)),
        "{exported:?}"
    );
}

/// Review of #1576 (Gemini, finding 5A): a forgotten alias a move rewrites
/// never takes the alias of a cancelled mark the document keeps: marked
/// again, that name would show the forgotten one's alias.
#[gpui::test]
fn a_rewritten_forgotten_alias_never_takes_a_cancelled_marks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna Petrova met Boris Ivanov.",
        &[("Anna Petrova", Person)],
    );
    let first = new_project(&tabs, cx, letter);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let view = cx.update(|_, cx| {
        tabs.read(cx)
            .tabs
            .get(letter)
            .unwrap()
            .view()
            .unwrap()
            .clone()
    });
    let mark = |cx: &mut VisualTestContext| {
        let shown = text(&tabs, cx, letter);
        let at = shown.find("Boris Ivanov").unwrap();
        view.update_in(cx, |view, window, cx| {
            view.pii.set_reviewing(true);
            view.editor
                .update(cx, |editor, cx| editor.set_selection(at..at + 12, cx));
            view.add_manual_candidate(Some(Person), window, cx);
        });
        cx.run_until_parked();
    };
    mark(cx);
    draw(cx);
    let button = cx
        .debug_bounds("direct-cancel-addition")
        .expect("Cancel offered");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    settle(cx);
    assert_eq!(text(&tabs, cx, letter), "PERSON_1 met Boris Ivanov.");
    let anna = (vault(&tabs, cx)
        .project(&first)
        .unwrap()
        .mapping
        .identities
        .iter())
    .find(|i| i.originals.iter().any(|o| o == "Anna Petrova"))
    .unwrap()
    .id
    .clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&first, &anna, cx)
    });
    settle(cx);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Clara Moss wrote.",
        &[("Clara Moss", Person)],
    );
    let second = new_project(&tabs, cx, memo);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    move_tab(&tabs, cx, letter, Some(&second));
    settle(cx);
    let moved = text(&tabs, cx, letter);
    mark(cx);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx)
    });
    settle(cx);
    let marked = text(&tabs, cx, letter);
    let words: Vec<&str> = marked.trim_end_matches('.').split(" met ").collect();
    assert_ne!(words[0], words[1], "{moved:?}, then {marked:?}");
}

/// Every name Project `id` holds: id, alias, wordings and link.
fn names(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) -> Vec<(String, String, Vec<String>, Option<String>)> {
    let mapping = vault(tabs, cx).project(id).unwrap().mapping;
    (mapping.identities.into_iter())
        .map(|i| (i.id, i.alias, i.originals, i.merged_into))
        .collect()
}

/// The move rule (#1527 Decision 21): every name `before` held is held
/// still, as it was.
fn unchanged(
    before: &[(String, String, Vec<String>, Option<String>)],
    after: &[(String, String, Vec<String>, Option<String>)],
) {
    for name in before {
        assert!(after.contains(name), "{name:?} changed: {after:?}");
    }
}

/// A document learns a Project's merged group (Northwind into Elm Row)
/// for a name it marked itself (#1551, property test seeds 2098 and 1947).
/// It keeps the merged name's id, so a move into a Project holding the two
/// apart takes them apart there and gives Elm Row no wording of Northwind.
#[gpui::test]
fn a_learned_merge_moved_on_changes_no_name_held_there(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd, also Elm Row LLP, paid.",
        &ORGS,
    );
    let first = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let deed = open_applied(
        &tabs,
        cx,
        dir.path(),
        "deed.md",
        "Northwind Ltd and Elm Row LLP signed.",
        &ORGS,
    );
    move_tab(&tabs, cx, deed, Some(&first));
    settle(cx);
    let second = new_project(&tabs, cx, deed);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    merge(&tabs, cx, deed, "ORG_1", "ORG_2");
    let linked = held(&tabs, cx, &second, &WORDINGS);
    assert!(linked.iter().all(|(_, l)| *l), "merged: {linked:?}");
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Elm Row LLP and Northwind Ltd met.",
        &ORGS[1..],
    );
    move_tab(&tabs, cx, memo, Some(&second));
    settle(cx);
    let before = names(&tabs, cx, &first);
    move_tab(&tabs, cx, memo, Some(&first));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), Some(first.clone()));
    unchanged(&before, &names(&tabs, cx, &first));
}

/// A Project holds one wording on two records (#1568's state). A merge made
/// Unfiled with that name moves in: the name is held there, apart, so the
/// group comes apart, and the Project never holds it merged and apart
/// (#1551, property test seeds 3087 and 3379).
#[gpui::test]
fn a_merge_whose_name_a_project_holds_twice_comes_apart(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &ORGS[..1],
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    // The same wording again, under its own id.
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&project, |project| {
            let mut twin = project.mapping.identities[0].clone();
            twin.id = "0123456789abcdef0123456789abcdef".into();
            twin.alias = "ORG_7".into();
            project.mapping.identities.push(twin);
            Some(())
        });
        tabs.write_project(&project, cx);
    });
    settle(cx);
    let deed = open_applied(
        &tabs,
        cx,
        dir.path(),
        "deed.md",
        "Northwind Ltd, also Elm Row LLP, signed.",
        &ORGS,
    );
    merge(&tabs, cx, deed, "ORG_1", "ORG_2");
    let before = names(&tabs, cx, &project);
    move_tab(&tabs, cx, deed, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, deed), Some(project.clone()));
    let after = names(&tabs, cx, &project);
    unchanged(&before, &after);
    let northwind = held(&tabs, cx, &project, &WORDINGS[..1]);
    assert!(
        northwind.iter().all(|(_, linked)| !linked),
        "never merged and apart: {northwind:?}"
    );
}

/// A document merges Anna into Clara Unfiled; its Project holds Anna merged
/// into Dmitry and Clara apart. Moved in, the group comes apart; moved back
/// by Undo, Anna's group joins Clara's there, which the document holds
/// already: one id stays one identity, so moving in again changes no name
/// the Project holds (#1551, property test seed 3853).
#[gpui::test]
fn a_merge_moved_in_out_and_in_again_changes_no_name_held_there(cx: &mut TestAppContext) {
    const PEOPLE: [(&str, mdoc_pii::Category); 3] = [
        ("Anna Petrova", Person),
        ("Clara Moss", Person),
        ("Dmitry Orlov", Person),
    ];
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova, Clara Moss and Dmitry Orlov signed.",
        &PEOPLE,
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Anna Petrova met Clara Moss.",
        &PEOPLE[..2],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, memo, None);
    settle(cx);
    merge(&tabs, cx, lease, "PERSON_1", "PERSON_3");
    merge(&tabs, cx, memo, "PERSON_1", "PERSON_2");
    assert_eq!(text(&tabs, cx, memo), "PERSON_2 met PERSON_2.");
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), None, "moved back");
    let before = names(&tabs, cx, &project);
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), Some(project.clone()));
    unchanged(&before, &names(&tabs, cx, &project));
}

/// Review of #1587, finding 2: a Project merged Anna into Clara, forgot
/// Anna, and marked her again under a new id. A document that took Anna's
/// old id before, and merged her into Dmitry Unfiled, moves back in: the
/// old id is no one's there now, so Clara takes none of Anna's wordings.
#[gpui::test]
fn a_forgotten_member_moved_back_in_gives_its_group_no_wording(cx: &mut TestAppContext) {
    const PEOPLE: [(&str, mdoc_pii::Category); 3] = [
        ("Anna Petrova", Person),
        ("Clara Moss", Person),
        ("Dmitry Orlov", Person),
    ];
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova, Clara Moss and Dmitry Orlov signed.",
        &PEOPLE,
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Anna Petrova met Dmitry Orlov.",
        &[PEOPLE[0], PEOPLE[2]],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, memo, None);
    settle(cx);
    let shown = text(&tabs, cx, memo);
    let (anna, rest) = shown.split_once(" met ").expect("two aliases");
    let dmitry = rest.trim_end_matches('.');
    let (anna, dmitry) = (anna.to_string(), dmitry.to_string());
    merge(&tabs, cx, memo, &anna, &dmitry);
    let shown = text(&tabs, cx, lease);
    let aliases: Vec<String> = (shown.trim_end_matches(" signed."))
        .split([',', ' '])
        .filter(|w| w.contains('_'))
        .map(str::to_string)
        .collect();
    merge(&tabs, cx, lease, &aliases[0], &aliases[1]);
    let old = (names(&tabs, cx, &project).into_iter())
        .find(|(_, _, wordings, _)| wordings.iter().any(|w| w == "Anna Petrova"))
        .expect("the Project holds Anna")
        .0;
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &old, cx)
    });
    settle(cx);
    // The lease leaves first: it still shows the merge, and its saves would
    // write it back.
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(lease, window, cx));
    settle(cx);
    // Anna marked again there, under a new id, apart; her group keeps none
    // of her wordings (written as the Project holds it once #1552 lands:
    // today a Forget right after a merge leaves the wording on Clara).
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&project, |project| {
            let mapping = &mut project.mapping;
            for identity in &mut mapping.identities {
                if identity.merged_into.is_none() {
                    identity.originals.retain(|o| o != "Anna Petrova");
                }
            }
            let mut again = (mapping.identities.iter())
                .find(|i| i.originals.iter().any(|o| o == "Dmitry Orlov"))
                .unwrap()
                .clone();
            again.id = "0123456789abcdef0123456789abcdef".into();
            again.alias = "PERSON_9".into();
            again.originals = vec!["Anna Petrova".into()];
            again.folded.clear();
            again.previous.clear();
            mapping.identities.push(again);
            Some(())
        });
        tabs.write_project(&project, cx);
    });
    settle(cx);
    let before = names(&tabs, cx, &project);
    assert!(
        (before.iter()).any(|(id, _, w, _)| *id != old && w.iter().any(|w| w == "Anna Petrova")),
        "Anna is held again under a new id: {before:?}"
    );
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), Some(project.clone()));
    unchanged(&before, &names(&tabs, cx, &project));
}

/// Review of #1587, round 2, finding 1: the Project holds a forgotten name
/// inside a group (merged into Clara), with Anna's old id folded into it,
/// and Dmitry apart. A document brings Anna under that old id, merged into
/// Dmitry. The id is forgotten there (#1527 Decision 28): Anna arrives under
/// a new id linked into Dmitry, so her wording is kept, and no name held
/// there changes.
#[gpui::test]
fn a_forgotten_folded_id_arriving_linked_keeps_its_wording(cx: &mut TestAppContext) {
    const PEOPLE: [(&str, mdoc_pii::Category); 3] = [
        ("Anna Petrova", Person),
        ("Clara Moss", Person),
        ("Dmitry Orlov", Person),
    ];
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Clara Moss and Dmitry Orlov signed.",
        &PEOPLE[1..],
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(lease, window, cx));
    settle(cx);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Anna Petrova met Dmitry Orlov.",
        &[PEOPLE[0], PEOPLE[2]],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, memo, None);
    settle(cx);
    let shown = text(&tabs, cx, memo);
    let (anna, rest) = shown.split_once(" met ").expect("two aliases");
    let (anna, dmitry) = (anna.to_string(), rest.trim_end_matches('.').to_string());
    // A reply of the memo's, bound to Anna (review of #1587's redo, round
    // 1, finding 1): it restores the same name after the move.
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(memo, cx).unwrap());
    let vault = vault(&tabs, cx);
    let reply = vault
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Document(document.as_str().into()),
            title: "Reply".into(),
            source_app: None,
            markdown: format!("{anna} agreed."),
        })
        .unwrap();
    assert_eq!(
        vault.restore_reply(&reply.id).unwrap().text,
        "Anna Petrova agreed."
    );
    merge(&tabs, cx, memo, &anna, &dmitry);
    // Anna's record there gives way to a forgotten name merged into Clara,
    // which holds her id folded in.
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&project, |project| {
            let mapping = &mut project.mapping;
            let at = (mapping.identities.iter())
                .position(|i| i.originals.iter().any(|o| o == "Anna Petrova"))
                .unwrap();
            let old = mapping.identities.remove(at);
            let clara = (mapping.identities.iter())
                .find(|i| i.originals.iter().any(|o| o == "Clara Moss"))
                .unwrap()
                .id
                .clone();
            let mut stub = old.clone();
            stub.id = "0123456789abcdef0123456789abcdef".into();
            stub.alias = "PERSON_8".into();
            stub.originals.clear();
            stub.previous.clear();
            stub.merged_into = Some(clara);
            stub.folded = vec![old.id];
            mapping.identities.push(stub);
            Some(())
        });
        tabs.write_project(&project, cx);
    });
    settle(cx);
    let before = names(&tabs, cx, &project);
    let restored = vault.restore_reply(&reply.id).unwrap().text;
    // Its Reply page stays open through the move (review of #1587's redo,
    // round 2, finding 1).
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_reply(&reply.id, window, cx)
    });
    settle(cx);
    let page_text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
            page.restored().text.clone()
        })
    };
    assert_eq!(page_text(cx), restored);
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), Some(project.clone()));
    let after = names(&tabs, cx, &project);
    unchanged(&before, &after);
    assert!(
        (after.iter()).any(|(_, _, w, _)| w.iter().any(|w| w == "Anna Petrova")),
        "Anna's wording arrives: {after:?}"
    );
    assert_eq!(vault.restore_reply(&reply.id).unwrap().text, restored);
    assert!(!restored.contains("Clara"), "{restored}");
    assert_eq!(page_text(cx), restored, "the open Reply page shows");
    tabs.update(cx, |tabs, cx| tabs.copy_saved_reply(cx));
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(
        copied.as_deref(),
        Some(restored.as_str()),
        "Copy reply copies"
    );
    // And back, by the move's Undo.
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), None, "moved back");
    assert_eq!(vault.restore_reply(&reply.id).unwrap().text, restored);
}

/// Review of #1587, round 2, finding 2: a document merges Northwind into
/// Elm Row Unfiled, its review keeping Northwind's record under the id the
/// Project holds it by; the Project holds Northwind, and forgot Elm Row.
/// Moved in, the group joins that Northwind: one id stays one name in the
/// review, and no name held there changes.
#[gpui::test]
fn a_merge_joining_its_own_held_member_keeps_one_id_per_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &ORGS[..1],
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(lease, window, cx));
    settle(cx);
    let deed = open_applied(
        &tabs,
        cx,
        dir.path(),
        "deed.md",
        "Northwind Ltd signed for Elm Row LLP.",
        &ORGS,
    );
    move_tab(&tabs, cx, deed, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, deed, None);
    settle(cx);
    let elm_row = (names(&tabs, cx, &project).into_iter())
        .find(|(_, _, wordings, _)| wordings.iter().any(|w| w == "Elm Row LLP"))
        .expect("the Project learned Elm Row")
        .0;
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &elm_row, cx)
    });
    settle(cx);
    let shown = text(&tabs, cx, deed);
    let northwind = shown.split(' ').next().unwrap().to_string();
    let elm = (shown.trim_end_matches('.').rsplit(' ').next().unwrap()).to_string();
    merge(&tabs, cx, deed, &northwind, &elm);
    let before = names(&tabs, cx, &project);
    move_tab(&tabs, cx, deed, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, deed), Some(project.clone()));
    unchanged(&before, &names(&tabs, cx, &project));
    let view = view_of(&tabs, cx, deed);
    let ids: Vec<String> = cx.update(|_, cx| {
        let groups = view.read(cx).pii.review().export_identities();
        (groups.into_iter())
            .flat_map(|group| std::iter::once(group.id).chain(group.absorbed))
            .collect()
    });
    let mut once = ids.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), ids.len(), "one id, one name: {ids:?}");
}

/// Review of #1587's redo, round 1, finding 2: a document merges Anna into
/// Boris Unfiled and moves into a Project that forgot Anna and holds no
/// Boris. The group arrives whole: Anna, under a new id, keeps her own
/// record linked into Boris, and Boris takes none of her wording.
#[gpui::test]
fn a_whole_merge_whose_member_was_forgotten_keeps_its_link(cx: &mut TestAppContext) {
    const PEOPLE: [(&str, mdoc_pii::Category); 2] =
        [("Anna Petrova", Person), ("Boris Ivanov", Person)];
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &PEOPLE[..1],
    );
    let project = new_project(&tabs, cx, lease);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(lease, window, cx));
    settle(cx);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Anna Petrova met Boris Ivanov.",
        &PEOPLE,
    );
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    move_tab(&tabs, cx, memo, None);
    settle(cx);
    // The Project holds no Boris, and forgets Anna.
    tabs.update(cx, |tabs, cx| {
        tabs.projects.edit(&project, |project| {
            let mapping = &mut project.mapping;
            (mapping.identities).retain(|i| !i.originals.iter().any(|o| o == "Boris Ivanov"));
            Some(())
        });
        tabs.write_project(&project, cx);
    });
    settle(cx);
    let anna = (names(&tabs, cx, &project).into_iter())
        .find(|(_, _, wordings, _)| wordings.iter().any(|w| w == "Anna Petrova"))
        .expect("the Project holds Anna")
        .0;
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &anna, cx)
    });
    settle(cx);
    let shown = text(&tabs, cx, memo);
    let (first, rest) = shown.split_once(" met ").expect("two aliases");
    let (first, second) = (first.to_string(), rest.trim_end_matches('.').to_string());
    merge(&tabs, cx, memo, &first, &second);
    let before = names(&tabs, cx, &project);
    move_tab(&tabs, cx, memo, Some(&project));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, memo), Some(project.clone()));
    let after = names(&tabs, cx, &project);
    unchanged(&before, &after);
    let boris = (after.iter())
        .find(|(_, _, w, _)| w.iter().any(|w| w == "Boris Ivanov"))
        .expect("Boris arrives");
    assert_eq!(boris.2, ["Boris Ivanov"], "{after:?}");
    let linked = (after.iter())
        .find(|(id, _, w, _)| *id != anna && w.iter().any(|w| w == "Anna Petrova"))
        .expect("Anna arrives under a new id");
    assert_eq!(linked.3.as_deref(), Some(boris.0.as_str()), "{after:?}");
}
