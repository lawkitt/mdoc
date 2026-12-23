//! The pseudonymization review through the window: Copy for AI before a
//! scan here, and edited text, hand copies and restore in place in their
//! own files.
pub(super) mod edited_text;
pub(super) mod hand_copies;
mod moved_text;
pub(super) mod restore_in_place;
pub(super) mod source_aliases;
pub(super) mod source_copies;
mod wordings;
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
        assert_eq!(refusal.step, Some(crate::review::refusal::Step::FindNames));
    });
}

/// The fixture's two applied names sit in each other's context. The
/// inspector still has local identity controls, separate from the excerpts.
#[gpui::test]
fn review_excerpts_for_ai_never_announce_originals(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    cx.simulate_accessibility_activation();
    active(&tabs, cx).update_in(cx, |view, window, cx| {
        view.show_for_ai(true, window, cx);
        view.go_to_names(window, cx);
        view.set_all_identities_expanded(true, cx);
    });
    cx.run_until_parked();
    draw(cx);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().unwrap());
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let mut excerpts = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|node| node["aria"]["label"].as_str())
        .filter(|label| label.contains(" met "))
        .peekable();
    assert!(excerpts.peek().is_some(), "missing fixture context");
    for excerpt in excerpts {
        assert!(
            !excerpt.contains("Petrova") && !excerpt.contains("Northwind"),
            "{excerpt}"
        );
    }
}
