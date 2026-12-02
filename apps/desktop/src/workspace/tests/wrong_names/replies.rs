//! Replies saved bound to the wrong alias, found by review rather than by
//! the search: each restores a token as no one, where the box restored it.
use crate::workspace::{PasteAiResponse, tests::*};
use mdoc_pii::Category::Person;

/// Let the box's pause end and its save run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

/// The Reply page's restored text.
fn page_text(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
        page.restored().text.clone()
    })
}

/// A reply that names Anna by her alias before a rename restores her in the
/// box, and so on its saved page.
#[gpui::test]
fn a_reply_in_an_earlier_alias_restores_once_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review_mut();
        let anna = review.identity_by_alias("PERSON_1").unwrap();
        review.rename_identity(anna, "WITNESS").unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 signed for ORG_1.", window, cx)
    });
    settle(cx);
    let restored = "Anna Petrova signed for Northwind Traders Ltd.";
    let (boxed, id) = view.update(cx, |view, _| {
        view.refresh_reply();
        (view.reply.restored().text.clone(), view.reply.saved_id())
    });
    assert_eq!(boxed, restored);
    let id = id.expect("the box saved its reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored);
}

/// Paste AI Reply in one member restores an alias only another member of
/// its Project uses, as the Project's names give it.
#[gpui::test]
fn a_pasted_reply_restores_another_members_alias(cx: &mut TestAppContext) {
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
    let text = |cx: &mut VisualTestContext, tab| {
        cx.update(|_, cx| {
            let view = tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone();
            view.read(cx).editor.read(cx).text().to_owned()
        })
    };
    assert_eq!(text(cx, first), "PERSON_1 signed.");
    assert_eq!(text(cx, second), "PERSON_2 paid.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 was paid by PERSON_2.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova was paid by Boris Ivanov."
    );
}
