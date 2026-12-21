//! Decision history at the window boundary.
use crate::workspace::tests::*;
use mdoc_pii::decisions::EntryState;

fn lines(view: &DocumentView, cx: &gpui::App) -> Vec<(String, EntryState)> {
    view.pii
        .decisions()
        .rows(&view.editor.read(cx).history_path())
        .map(|(entry, state)| (entry.line(), state))
        .collect()
}

#[gpui::test]
fn decision_history_restore_from_home_and_session_snapshot_stays_private(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let source = active(&tabs, cx);
    source.update(cx, |view, _| view.pii.set_decision_clock(|| "14:02".into()));
    view_keep_one(&source, cx);
    source.read_with(cx, |view, cx| {
        assert_eq!(
            lines(view, cx).last().unwrap().0,
            "Kept “Anna Petrova” · 14:02"
        );
    });
    // Return to Apply so both identities are part of the exported restore map.
    // The undone entries still contain the original and its fixed time.
    source.update_in(cx, |view, window, cx| {
        view.travel_to_decision(0, window, cx);
        view.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
    });
    cx.run_until_parked();
    copy_text(&source, cx);
    click_toolbar(cx, "sidebar-home");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 owes ORG_1.".into(),
    ));
    click_toolbar(cx, "home-add");
    click_toolbar(cx, "home-restore");
    // The reply is saved and shown restored on its page.
    tabs.read_with(cx, |tabs, _| {
        let page = tabs.reply_page.as_ref().expect("the Reply page");
        assert_eq!(
            page.restored().text,
            "Anna Petrova owes Northwind Traders Ltd."
        );
    });
    tabs.read_with(cx, |tabs, cx| {
        let json = serde_json::to_string(&tabs.snapshot(cx)).unwrap();
        for secret in [
            "Anna Petrova",
            "Northwind Traders",
            "Kept",
            "Restored",
            "Applied",
            "14:02",
            "decisions",
        ] {
            assert!(!json.contains(secret), "session contains {secret}: {json}");
        }
    });
}

fn view_keep_one(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        let id = view.pii.review().applied()[0].id;
        view.activate_annotation(crate::review::APPLIED_ID | id, window, cx);
    });
    draw(cx);
    cx.dispatch_action(crate::review::KeepThis);
    draw(cx);
    cx.dispatch_action(crate::review::KeepThis);
    draw(cx);
}

#[gpui::test]
fn chrome_history_targets_the_active_tab_and_leaves_home_and_settings_alone(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    cx.update(|_, cx| bind_app_keys(cx));
    let first = active(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    cx.run_until_parked();
    let second = active(&tabs, cx);
    second.update(cx, |view, cx| {
        view.editor
            .update(cx, |editor, cx| editor.replace_range(0..0, "second", cx));
    });
    cx.run_until_parked();
    // The sidebar's toggle is outside DocumentView's dispatch subtree.
    click_toolbar(cx, "sidebar-toggle");
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    key(cx, undo);
    cx.update(|_, cx| {
        assert_eq!(second.read(cx).editor.read(cx).text(), "");
        assert_eq!(first.read(cx).editor.read(cx).text(), "PERSON_1 met ORG_1.");
    });
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-shift-z"
        } else {
            "ctrl-shift-z"
        },
    );
    click_toolbar(cx, "sidebar-toggle");
    click_toolbar(cx, "sidebar-home");
    key(cx, undo);
    cx.update(|_, cx| assert_eq!(second.read(cx).editor.read(cx).text(), "second"));
    tabs.update_in(cx, |tabs, window, cx| {
        let id = tabs
            .tabs
            .iter()
            .find(|tab| tab.view() == Some(&second))
            .unwrap()
            .id();
        tabs.activate(id, window, cx);
        tabs.show_settings(window, cx);
    });
    cx.run_until_parked();
    key(cx, undo);
    cx.update(|_, cx| assert_eq!(second.read(cx).editor.read(cx).text(), "second"));
}
