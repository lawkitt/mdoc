//! The pseudonymization review through the window: Copy for AI before a
//! scan here, and edited text, hand copies and restore in place in their
//! own files.
pub(super) mod edited_text;
pub(super) mod hand_copies;
mod moved_text;
pub(super) mod restore_in_place;
mod same_as;
mod shared_answers;
pub(super) mod source_aliases;
pub(super) mod source_copies;
use super::*;

/// #1209: a document never scanned is refused with its step, not a dead
/// row: ⋯ › Copy for AI copies nothing and the notice offers "Find names".
#[gpui::test]
fn copy_for_ai_before_a_scan_offers_find_names(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = active(&tabs, cx);
    cx.simulate_input("Maya Bennett signed.");
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).copy_step(cx),
            Some(crate::review::refusal::Step::FindNames)
        );
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("kept".into()));
    more(cx, "more-copy-for-ai");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("kept")
        );
        let refusal = view.read(cx).copy_refusal.clone().expect("refused");
        assert_eq!(
            refusal.step(),
            Some(crate::review::refusal::Step::FindNames)
        );
    });
}

/// #2233: where the Project's known names already show, the header's Find
/// names searches all the same: without a model it offers one.
#[gpui::test]
fn find_names_searches_a_document_with_known_names(cx: &mut TestAppContext) {
    if !mdoc_detect::SUPPORTED {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let anna = [("Anna Petrova", mdoc_pii::Category::Person)];
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Anna Petrova left.", &anna);
    let project = new_project(&tabs, cx, first);
    let path = dir.path().join("b.md");
    std::fs::write(&path, "Anna Petrova wrote to Clara Moss.").unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let second = cx.update(|_, cx| tabs.read(cx).tabs.active());
    move_tab(&tabs, cx, second, Some(&project));
    // The second click is with Review open, which lists Anna.
    for _ in 0..2 {
        click_toolbar(cx, "Pseudonymize");
        draw(cx);
        assert!(cx.debug_bounds("pii-setup-card").is_some());
    }
}

/// Said before Replace, "Not the same" is kept for the Project once both have a
/// number, also where each is replaced by itself.
#[gpui::test]
fn not_the_same_before_replace_is_kept(cx: &mut TestAppContext) {
    not_the_same_before_replace(cx, false);
}

#[gpui::test]
fn not_the_same_is_kept_after_an_undo(cx: &mut TestAppContext) {
    not_the_same_before_replace(cx, true);
}

fn not_the_same_before_replace(cx: &mut TestAppContext, undone: bool) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Hartley Heating met Hartley-Heating.";
    let first = open_applied(&tabs, cx, dir.path(), "a.md", text, &[]);
    let project = new_project(&tabs, cx, first);
    let view = active(&tabs, cx);
    let names = [
        ("Hartley Heating", Organization),
        ("Hartley-Heating", Organization),
    ];
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&names, cx);
        view.inspector = crate::document::Inspector::Review;
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
    });
    wait(cx, 500);
    let asked = view.read_with(cx, |view, _| view.asked_names()[0]);
    for (open, press) in [
        (format!("may-be-compare-{asked}"), "direct-not-the-same"),
        (String::new(), "direct-apply"),
    ] {
        if !open.is_empty() {
            click_toolbar(cx, open.leak());
        }
        wait(cx, 600);
        draw(cx);
        let at = cx.debug_bounds(press).unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
    }
    let read = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
    };
    assert_eq!(read(cx).matches("ORG_").count(), 1);
    if undone {
        view.update_in(cx, |view, window, cx| {
            let undo = &mdoc_editor::Undo;
            (view.editor).update(cx, |editor, cx| editor.undo(undo, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(read(cx), text);
    }
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    let text = read(cx);
    let numbers: Vec<u64> = (text.split(|c: char| !c.is_ascii_digit()))
        .filter_map(|number| number.parse().ok())
        .collect();
    let (a, b) = (numbers[0].min(numbers[1]), numbers[0].max(numbers[1]));
    let apart = vault(&tabs, cx).project(&project).unwrap().dismissed;
    let kept = |pair: &(u64, u64)| (pair.0.min(pair.1), pair.0.max(pair.1)) == (a, b);
    assert!(a != b && apart.iter().any(kept), "{text} {apart:?}");
}

/// Same organization changes only the names: its toast takes back the answer, not the
/// step before it, also with Replies beside the text.
#[gpui::test]
fn the_toast_of_an_answer_separates_the_two_again(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [
        ("Hartley Heating", Organization),
        ("Hartley-Heating", Organization),
    ];
    let text = "Hartley Heating met Hartley-Heating.";
    let first = open_applied(&tabs, cx, dir.path(), "a.md", text, &names);
    let same = |cx: &mut VisualTestContext| {
        let view = active(&tabs, cx);
        view.update_in(cx, |view, window, cx| {
            view.inspector = crate::document::Inspector::Review;
            if !view.replacements_open() {
                view.toggle_replacements_panel(window, cx);
            }
        });
        wait(cx, 500);
        let asked = view.read_with(cx, |view, _| view.asked_names()[0]);
        click_toolbar(cx, format!("may-be-compare-{asked}").leak());
        draw(cx);
        let answer = cx.debug_bounds("direct-same-0").unwrap().center();
        tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
        cx.simulate_click(answer, Default::default());
        cx.run_until_parked();
        view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
        draw(cx);
    };
    let view = active(&tabs, cx);
    let read = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
    };
    same(cx);
    assert_eq!(read(cx), "ORG_1 met ORG_1.");
    click_toolbar(cx, "move-toast-undo");
    assert_eq!(read(cx), "ORG_1 met ORG_2.");
    draw(cx);
    assert!(cx.debug_bounds("move-toast-undo").is_none());

    // Filed, the document has the Project's names: they are not taken back.
    same(cx);
    let project = new_project(&tabs, cx, first);
    draw(cx);
    let toasts = tabs.read_with(cx, |tabs, _| tabs.toasts.texts());
    assert!(!toasts.iter().any(|toast| toast.contains("is now")));
    let vault = vault(&tabs, cx);
    let owner = mdoc_vault::Owner::Project(project.clone());
    let apart = |names: &mut mdoc_pii::rules::Project<'_>| names.separate(2);
    vault.act_on_names(&owner, None, apart).unwrap();
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&project, cx));

    // Also where both still wait, and no text changes.
    let text = "Hartley Heating wrote to Hartley-Heating.";
    let second = open_applied(&tabs, cx, dir.path(), "b.md", text, &[]);
    move_tab(&tabs, cx, second, Some(&project));
    active(&tabs, cx).update(cx, |view, cx| view.scan_names(&names, cx));
    cx.run_until_parked();
    same(cx);
    assert_eq!(read(cx), "ORG_1 met ORG_1.");
    click_toolbar(cx, "move-toast-undo");
    assert_eq!(read(cx), "ORG_1 met ORG_2.");
    draw(cx);
    assert!(cx.debug_bounds("move-toast-undo").is_none());

    // Nor does it take back what another window made of the name since, also
    // with the pointer on it.
    same(cx);
    let toast = cx.debug_bounds("move-toast").unwrap().center();
    cx.simulate_mouse_move(toast, None, Default::default());
    let nora = add_name(&vault, &project, Organization, "Blum Heating");
    let moved = |names: &mut mdoc_pii::rules::Project<'_>| {
        names.separate(2)?;
        names.combine(2, nora)?;
        names.combine(1, nora)
    };
    vault.act_on_names(&owner, None, moved).unwrap();
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&project, cx));
    draw(cx);
    assert!(cx.debug_bounds("move-toast-undo").is_none());
}

/// Local headers can identify people. The excerpts beside them must not.
#[gpui::test]
fn review_excerpts_for_ai_never_announce_originals(cx: &mut TestAppContext) {
    use mdoc_pii::Category::{Organization, Person};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(950.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "contract.md",
        "![Anna Petrova](anna-petrova.png) met Northwind Ltd.\nMaya Bennett signed. Ms Bennett met Daniel Bennett at Acme Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    cx.simulate_accessibility_activation();
    active(&tabs, cx).update_in(cx, |view, window, cx| {
        view.scan_names(&[("Maya Bennett", Person), ("Acme Ltd", Organization)], cx);
        view.keep_shown("Acme Ltd", cx);
        view.show_for_ai(true, window, cx);
        view.go_to_names(window, cx);
        view.set_all_identities_expanded(true, cx);
    });
    cx.run_until_parked();
    draw(cx);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().unwrap());
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let excerpts: Vec<_> = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|node| node["aria"]["label"].as_str())
        .filter(|label| {
            label.contains(" met ") || label.contains(" signed.") || label.contains(" at ")
        })
        .collect();
    for context in [" met ", " signed.", " at "] {
        assert!(
            excerpts.iter().any(|e| e.contains(context)),
            "missing {context:?} in {excerpts:?}"
        );
    }
    for original in [
        "Maya",
        "Bennett",
        "Daniel",
        "Acme",
        "Petrova",
        "petrova",
        "Northwind",
    ] {
        assert!(
            excerpts.iter().all(|e| !e.contains(original)),
            "{excerpts:?}"
        );
    }
}

/// #2267: the sidebar doesn't call a document pseudonymized that its page
/// says needs review.
#[gpui::test]
fn the_sidebar_says_what_the_page_says(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| crate::bind_app_keys(cx));
    let names = [("Anna Petrova", mdoc_pii::Category::Person)];
    let text = "Anna Petrova wrote.";
    open_applied(&tabs, cx, dir.path(), "letter.md", text, &names);
    wait(cx, 800);
    let says = |cx: &mut VisualTestContext| {
        draw(cx);
        let vault = vault(&tabs, cx);
        let summary = &vault.documents()[0];
        let review = tabs.read_with(cx, |tabs, cx| tabs.member_needs_review(summary, cx));
        (review, cx.debug_bounds("tree-pseudonymized").is_some())
    };
    assert_eq!(says(cx), (false, true));
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let end = view.editor.read(cx).text().len();
        view.editor.update(cx, |e, cx| e.set_cursor(end, cx));
        window.focus(&view.editor.read(cx).focus_handle(cx), cx);
    });
    draw(cx);
    cx.simulate_input(" Anna Petrova left.");
    wait(cx, 800);
    assert_eq!(says(cx), (true, false));
}
