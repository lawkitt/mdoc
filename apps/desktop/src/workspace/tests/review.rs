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
