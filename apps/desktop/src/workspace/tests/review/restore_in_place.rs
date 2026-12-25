//! Restore in place: the Share panel's reply box saves its reply to the Vault,
//! a move keeps who a reply names, and a restored copy is marked.
use crate::workspace::tests::*;

/// Open the Inspector's Share tab and draw it, so the reply box exists.
fn open_share(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
        view.inspector = crate::document::Inspector::Share;
        cx.notify();
    });
    draw(cx);
    cx.update(|_, cx| assert!(view.read(cx).reply_box().is_some()));
}

fn fill(view: &Entity<DocumentView>, text: &str, cx: &mut VisualTestContext) {
    copy_text(view, cx);
    view.update_in(cx, |view, window, cx| view.fill_reply(text, window, cx));
    cx.run_until_parked();
    draw(cx);
}

/// A reply pasted in the box is saved once it settles, as received; edits
/// while the box holds it replace it, clearing keeps it, and the session
/// holds none of its text.
#[gpui::test]
fn a_reply_in_the_box_is_saved_once_it_settles(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let view = active(&tabs, cx);
    open_share(&view, cx);
    let settle = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    };
    fill(&view, "PERSON_1 replied", cx);
    assert!(
        vault(&tabs, cx).replies().is_empty(),
        "not before it settles"
    );
    settle(cx);
    let first = vault(&tabs, cx).replies();
    assert_eq!(first.len(), 1);
    // A document in a Project gives the Project's reply.
    assert_eq!(
        first[0].owner,
        mdoc_vault::ReplyOwner::Project(project.clone())
    );
    fill(&view, "PERSON_1 replied, from the box.", cx);
    settle(cx);
    let edited = vault(&tabs, cx).replies();
    assert_eq!(edited.len(), 1, "an edit replaces the reply it saved");
    // In place: a document promoted from it still finds it.
    assert_eq!(edited[0].id, first[0].id);
    let markdown = vault(&tabs, cx).reply(&edited[0].id).unwrap().markdown;
    assert_eq!(markdown, "PERSON_1 replied, from the box.");
    // Cleared, the box keeps the saved reply; a new paste is a new reply.
    fill(&view, "", cx);
    settle(cx);
    assert_eq!(vault(&tabs, cx).replies().len(), 1);
    fill(&view, "ORG_2 wrote again.", cx);
    settle(cx);
    assert_eq!(vault(&tabs, cx).replies().len(), 2);
    let manifest = dir.path().join("session.json");
    cx.update(|_, cx| session_store::save(&manifest, &tabs.read(cx).snapshot(cx)).unwrap());
    assert!(
        !std::fs::read_to_string(&manifest)
            .unwrap()
            .contains("from the box")
    );
}

/// The reply restored against the tab's names now.
fn restored_reply(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.update(cx, |view, _| {
        view.refresh_reply();
        view.reply.restored().text.clone()
    })
}

/// A move reloads the tab with the review it keeps (#1531): the reply
/// still names the same people, after the move, its Undo and a second move
/// (#1453).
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
    open_share(&view, cx);
    fill(&view, reply, cx);
    let check = |step: &str, project: Option<&str>, cx: &mut VisualTestContext| {
        assert_eq!(project_of_tab(&tabs, cx, tab).as_deref(), project, "{step}");
        cx.update(|_, cx| assert_eq!(view.read(cx).reply.text(), reply, "{step}"));
        assert_eq!(restored_reply(&view, cx), restored, "{step}");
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
}
