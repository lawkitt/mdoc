//! The pseudonymization review through the window: Copy for AI before a
//! scan here, and edited text, hand copies and restore in place in their
//! own files.
pub(super) mod edited_text;
pub(super) mod hand_copies;
mod moved_text;
pub(super) mod restore_in_place;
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

/// #2233: in a document where the Project's known names already show, the
/// header's Find names searches, and stays until it has. The keyboard works
/// after the click, with the panel open or not, and before the model is there.
#[gpui::test]
fn find_names_searches_a_document_with_known_names(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    if !mdoc_detect::SUPPORTED {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    let anna = [("Anna Petrova", Person)];
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Anna Petrova left.", &anna);
    let project = new_project(&tabs, cx, first);
    let path = dir.path().join("b.md");
    std::fs::write(&path, "Anna Petrova wrote to Clara Moss.").unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let second = cx.update(|_, cx| tabs.read(cx).tabs.active());
    move_tab(&tabs, cx, second, Some(&project));
    let view = active(&tabs, cx);
    let asked = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.pii.shown().asked());
    assert_eq!(asked(cx), 1, "Anna is known");
    let find = |cx: &mut VisualTestContext| {
        draw(cx);
        let at = cx
            .debug_bounds("Pseudonymize")
            .expect("Find names")
            .center();
        cx.simulate_click(at, Default::default());
        draw(cx);
        cx.simulate_keystrokes("secondary-k");
        draw(cx);
        assert!(cx.debug_bounds("command-palette").is_some(), "the keys");
        cx.simulate_keystrokes("escape");
        draw(cx);
    };
    // No model yet: it offers one.
    for _ in 0..2 {
        find(cx);
        assert!(cx.debug_bounds("pii-setup-card").is_some());
    }
    let panel = view.read_with(cx, |view, _| view.model_panel.clone());
    panel.update(cx, |panel, _| {
        panel.statuses.fill(crate::settings::Status::Ready);
        panel.pending.fill(Default::default());
    });
    DocumentView::hold_scans(true);
    find(cx);
    let scanning = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.pii.scanning());
    assert!(scanning(cx));
    let names = [anna[0], ("Clara Moss", Person)];
    view.update(cx, |view, cx| {
        let found = crate::review::scan::finds(view.pii.open().text(), &names);
        view.scan_finding(found, cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert_eq!(asked(cx), 2);
    assert!(cx.debug_bounds("Pseudonymize").is_none());
    // An AI notification opens the same review, and searches no second time.
    view.update_in(cx, |view, window, cx| view.open_review(window, cx));
    assert!(!scanning(cx));
    DocumentView::hold_scans(false);
}

/// A merge changes only the names: Undo in its notice would take back the
/// step before it.
#[gpui::test]
fn the_notice_of_a_merge_offers_no_undo(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Maya Bennett", Person), ("Maya Benett", Person)];
    let text = "Maya Bennett met Maya Benett.";
    open_applied(&tabs, cx, dir.path(), "a.md", text, &names);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.inspector = crate::document::Inspector::Review;
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
    });
    wait(cx, 500);
    let merge = cx.debug_bounds("merge-hint-merge-2").unwrap().center();
    cx.simulate_click(merge, Default::default());
    cx.run_until_parked();
    draw(cx);
    let text = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string());
    assert_eq!(text, "PERSON_1 met PERSON_1.");
    assert!(cx.debug_bounds("replacement-notice-undo").is_none());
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
