//! Moves between Projects that could give one alias two names: the Undo of
//! a move that took a merge apart, and names a Project forgot arriving with
//! a move.
use crate::workspace::tests::*;
use mdoc_pii::Category::Person;

/// Let pending writes run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

/// The alias each of `wordings` shows in Project `id`: the root of the
/// group of each name holding it, each once.
fn shown_as(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    wordings: &[&str],
) -> Vec<(String, String)> {
    let mapping = project_rows(tabs, cx, id);
    fn root<'a>(mapping: &'a [NameRow], mut name: &'a NameRow) -> &'a str {
        while let Some(next) =
            (name.merged_into.as_ref()).and_then(|into| mapping.iter().find(|j| &j.id == into))
        {
            name = next;
        }
        &name.alias
    }
    let mut shown = Vec::new();
    for name in &mapping {
        for wording in (name.originals.iter()).filter(|o| wordings.contains(&o.as_str())) {
            shown.push((wording.clone(), root(&mapping, name).to_string()));
        }
    }
    shown.sort();
    shown.dedup();
    shown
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
        let from = crate::names::called(review, from).unwrap();
        let into = crate::names::called(review, into).unwrap();
        view.merge_identities(from, into, cx);
    });
    settle(cx);
}

const ORGS: [(&str, mdoc_pii::Category); 2] = [
    ("Northwind Ltd", mdoc_pii::Category::Organization),
    ("Elm Row LLP", mdoc_pii::Category::Organization),
];
const WORDINGS: [&str; 2] = ["Northwind Ltd", "Elm Row LLP"];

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
    // The second document's names arrived linked to their matches
    // (Decision 63); the first's two stay apart.
    let apart = [
        ("Elm Row LLP".to_string(), "ORG_2".to_string()),
        ("Northwind Ltd".to_string(), "ORG_1".to_string()),
    ];
    assert_eq!(shown_as(&tabs, cx, &project, &WORDINGS), apart);
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, first), None, "moved back");
    assert_eq!(
        shown_as(&tabs, cx, &project, &WORDINGS),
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
    let forgotten = (project_rows(&tabs, cx, &second).iter())
        .find(|i| i.originals.iter().any(|o| o == "Clara Moss"))
        .expect("the second Project holds Clara")
        .id
        .clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_group(&second, &forgotten, cx)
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
    let mapping = project_rows(&tabs, cx, &second);
    let restores = (mapping.iter())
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
    let mapping = project_rows(&tabs, cx, &third);
    let restores = (mapping.iter())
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
    // The name the note's own Clara shows as.
    let rows = project_rows(&tabs, cx, &second);
    let clara = (rows.iter())
        .find(|i| i.originals.iter().any(|o| o == "Clara Moss"))
        .expect("the second Project holds Clara");
    let shown = clara.merged_into.as_ref().unwrap_or(&clara.id);
    let forgotten = rows.iter().find(|i| i.id == *shown).unwrap().clone();
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_group(&second, &forgotten.id, cx)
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
        let id = crate::names::called(view.pii.review(), &forgotten.alias).unwrap();
        view.rename_identity(id, "CLARA", cx).unwrap();
    });
    settle(cx);
    move_tab(&tabs, cx, letter, Some(&second));
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, letter), Some(second.clone()));
    let mapping = project_rows(&tabs, cx, &second);
    let mut aliases = std::collections::HashSet::new();
    for identity in &mapping {
        for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
            assert!(
                aliases.insert(alias.clone()),
                "{alias} twice in {mapping:?}"
            );
        }
    }
    let exported = view.read_with(cx, |view, _| crate::names::held(view.pii.review()));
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
    let anna = (project_rows(&tabs, cx, &first).iter())
        .find(|i| i.originals.iter().any(|o| o == "Anna Petrova"))
        .unwrap()
        .id
        .clone();
    tabs.update(cx, |tabs, cx| tabs.forget_project_group(&first, &anna, cx));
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

/// A name forgotten in the Project a document moved into doesn't hold its
/// Undo back: the document goes back where it was
/// (docs/specs/names-moves.md, Undo).
#[gpui::test]
fn a_move_is_undone_once_its_projects_names_changed(cx: &mut TestAppContext) {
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
    let anna = project_rows(&tabs, cx, &project)
        .into_iter()
        .find(|i| i.originals.iter().any(|o| o == "Anna Petrova"))
        .unwrap()
        .id;
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_group(&project, &anna, cx)
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    cx.run_until_parked();
    settle(cx);
    assert_eq!(project_of_tab(&tabs, cx, second), None);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert_eq!(stored.project, None);
    let notice = cx.update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
    assert_eq!(notice, None);
}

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

/// The names of Project `id` that hold `wordings`: each one's alias and
/// whether a link joins it to another.
fn held(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
    wordings: &[&str],
) -> Vec<(String, bool)> {
    let mapping = project_rows(tabs, cx, id);
    (mapping.iter())
        .filter(|i| i.originals.iter().any(|o| wordings.contains(&o.as_str())))
        .map(|i| {
            // A merge's link; `folded` is one name met in two documents.
            let linked = i.merged_into.is_some()
                || (mapping.iter()).any(|j| j.merged_into.as_ref() == Some(&i.id));
            (i.alias.clone(), linked)
        })
        .collect()
}
