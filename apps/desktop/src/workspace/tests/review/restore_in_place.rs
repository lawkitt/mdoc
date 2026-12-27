//! Restoring a pasted reply: it is saved to the Vault, a move keeps who it
//! names, and a restored copy is marked.
use crate::workspace::{PasteAiResponse, tests::*};

/// The reply still names the same people after a move, its Undo and a
/// second move (#1453).
#[gpui::test]
fn a_move_that_reloads_the_review_keeps_the_reply(cx: &mut TestAppContext) {
    use mdoc_pii::Category::{Date, Organization, Person};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Anna Petrova and Boris Ivanov wrote to Northwind Ltd and Elm Row LLP on 14 March 1988.",
        &[
            ("Anna Petrova", Person),
            ("Boris Ivanov", Person),
            ("Northwind Ltd", Organization),
            ("Elm Row LLP", Organization),
            ("14 March 1988", Date),
        ],
    );
    let view = active(&tabs, cx);
    let reply = "PERSON_2 signs by DATE_5, then writes to ORG_3 and ORG_4.";
    let restored =
        "Boris Ivanov signs by 14 March 1988, then writes to Northwind Ltd and Elm Row LLP.";
    copy_text(&view, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    let store = vault(&tabs, cx);
    let id = store.replies()[0].id.clone();
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    let check = |step: &str, project: Option<&str>, cx: &mut VisualTestContext| {
        assert_eq!(project_of_tab(&tabs, cx, tab).as_deref(), project, "{step}");
        let (saved, read) = crate::workspace::replies::read(&store, &id).unwrap();
        assert_eq!(saved.markdown, reply, "{step}");
        assert_eq!(read.text, restored, "{step}");
    };
    let project = new_project(&tabs, cx, tab);
    check("the move", Some(&project), cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    cx.run_until_parked();
    check("its Undo", None, cx);
    let project = new_project(&tabs, cx, tab);
    check("a second move", Some(&project), cx);
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    cx.run_until_parked();
    check("its Project's delete", None, cx);
}

#[gpui::test]
fn ai_reply_round_trip_saves_the_reply_and_shows_it_restored(cx: &mut TestAppContext) {
    use mdoc_pii::Category;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contract.md");
    let source = "Anna Petrova met Northwind Traders Ltd.";
    std::fs::write(&path, source).unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path], window, cx)
    });
    cx.run_until_parked();
    let first = active(&tabs, cx);
    let first_id = cx.update(|_, cx| tabs.read(cx).tabs.active());
    first.update_in(cx, |view, window, cx| {
        let names = [
            ("Anna Petrova", Category::Person),
            ("Northwind Traders Ltd", Category::Organization),
        ];
        view.scan_names(&names, cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(view.editor.read(cx).text(), "PERSON_1 met ORG_2.");
    });
    cx.run_until_parked();
    copy_text(&first, cx);

    let reply = "**PERSON_1** owes ORG_2; person 1 and PERSON_7 disagree.";
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    more(cx, "more-paste-reply");
    cx.run_until_parked();
    let restored =
        "**Anna Petrova** owes Northwind Traders Ltd; Anna Petrova and PERSON_7 disagree.";
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert_eq!(w.tabs.active(), first_id, "no tab is opened");
        let page = w.reply_page.as_ref().expect("the Reply page shows");
        assert_eq!(page.restored().text, restored);
        assert_eq!(page.restored().unresolved.len(), 1);
        assert_eq!(
            first.read(cx).editor.read(cx).text(),
            "PERSON_1 met ORG_2.",
            "the source tab is untouched"
        );
    });
    // Saved as received, aliases and all.
    let saved = vault(&tabs, cx).replies();
    assert_eq!(saved.len(), 1);
    assert_eq!(
        vault(&tabs, cx).reply(&saved[0].id).unwrap().markdown,
        reply
    );
    // Copy reply copies the restored text, marked as restored.
    click_toolbar(cx, "reply-page-copy");
    cx.update(|_, cx| {
        let item = cx.read_from_clipboard().unwrap();
        assert_eq!(item.text().unwrap(), restored);
        assert!(crate::review::restored_clipboard::is_restored(&item));
    });
    // Its page leads back to the document it answers.
    click_toolbar(cx, "reply-page-document");
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert!(w.reply_page.is_none() && w.tabs.active() == first_id);
    });
}
