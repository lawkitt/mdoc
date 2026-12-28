//! Ask: it shares the document's Project and opens the app with a prompt
//! naming the document by its AI label, never its title or text; an
//! excluded document, Stop sharing or a page since left shares nothing. No
//! app launches: GPUI's test platform only records the link it was asked
//! to open.
use crate::workspace::tests::ai::project::{
    Fixture, boot_fixture, fixture, open_member, set_preview, shared, show_page,
};
use crate::workspace::tests::*;
use mdoc_store::settings::AskWith;

/// The fixture, plus in "Lease" a Ready document whose title holds a real
/// name and whose heading doesn't, and an Unfiled Ready document: their
/// ids.
struct More {
    headed: String,
    unfiled: String,
}

fn more_documents(fixture: &Fixture) -> More {
    let vault = mdoc_vault::Vault::open(fixture.dir.path().join("vault"), &[3; 32]).unwrap();
    let mut made = Vec::new();
    for (project, title, text) in [
        (
            Some(fixture.lease.clone()),
            "Maria Lopez lease",
            "# Lease of Anna Petrova's flat\n\nAnna Petrova rents.",
        ),
        (None, "Loose note", "Anna Petrova called."),
    ] {
        let document = vault
            .create_document(mdoc_vault::NewDocument {
                project,
                title: title.into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: text.into(),
            })
            .unwrap();
        let people = ["Anna Petrova"];
        mdoc_vault::test_support::replace_all(&vault, &document.id, &people).unwrap();
        made.push(document.id);
    }
    vault.flush().unwrap();
    let [headed, unfiled] = <[_; 2]>::try_from(made).unwrap();
    More { headed, unfiled }
}

/// Whether `id` is drawn now.
fn shown(cx: &mut VisualTestContext, id: &'static str) -> bool {
    draw(cx);
    cx.debug_bounds(id).is_some()
}

/// Close the notices' popover, which a notice opens over the header.
fn close_notices(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    tabs.update(cx, |tabs, cx| {
        tabs.window.title.notices_open.set(false);
        cx.notify();
    });
    draw(cx);
}

fn opened(cx: &mut VisualTestContext) -> Option<String> {
    cx.opened_url()
}

/// Done when: Ask Claude on a document shares its Project, in place of
/// the one shared before, and opens Claude with a prompt naming the
/// document by its AI label and id, never its title or text.
#[gpui::test]
fn ask_claude_shares_the_documents_project_and_names_it_by_label(cx: &mut TestAppContext) {
    let fixture = fixture();
    let more = more_documents(&fixture);
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.estate.clone(), cx)
    });
    open_member(&tabs, cx, &more.headed);
    click_toolbar(cx, "header-ask");
    click_toolbar(cx, "ask-claude");
    assert_eq!(shared(&tabs, cx), Some(fixture.lease.clone()));
    // Ready at the click: its reviewed heading names it.
    let prompt = format!(
        "Read “Lease of PERSON_1's flat” in mdoc (doc_id {}). My question: ",
        more.headed
    );
    let url = opened(cx).expect("Claude opens");
    assert_eq!(url, crate::ai::links::claude(&prompt));
    for private in ["Maria", "Lopez", "rents"] {
        assert!(!url.contains(private), "{url}");
    }
}

/// Found by hand: the menu bar's Move to Project… opened its list with Ask
/// AI's still open over it, and a click meant for a Project shared one.
#[gpui::test]
fn a_menu_that_opens_closes_the_one_before(cx: &mut TestAppContext) {
    use crate::document::ShowReplies;
    use crate::workspace::{MoveToProject, OpenProject, home::ShowHome, palette::OpenPalette};
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    open_member(&tabs, cx, &fixture.lease_doc);
    click_toolbar(cx, "header-ask");
    assert!(shown(cx, "ask-menu"));
    cx.dispatch_action(MoveToProject);
    cx.run_until_parked();
    assert!(shown(cx, "document-context-menu"));
    assert!(!shown(cx, "ask-menu"), "Ask AI stays open under it");
    // The keyboard goes back to the text, not to Ask AI's button.
    key(cx, "escape");
    assert!(!shown(cx, "document-context-menu"));
    let view = active(&tabs, cx);
    let in_text = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let text = view.read(cx).editor.read(cx).focus_handle(cx);
            text.is_focused(window)
        })
    };
    assert!(in_text(cx));
    cx.dispatch_action(MoveToProject);
    cx.run_until_parked();
    // The palette closes the window's menus and the document's.
    active(&tabs, cx).update_in(cx, |view, window, cx| {
        view.open_decision_history(window, cx)
    });
    assert!(shown(cx, "decision-history"));
    cx.dispatch_action(OpenPalette);
    cx.run_until_parked();
    assert!(!shown(cx, "decision-history"));
    assert!(!shown(cx, "document-context-menu"));
    // The menu bar opens another over the palette and the Project list.
    cx.dispatch_action(MoveToProject);
    cx.run_until_parked();
    assert!(shown(cx, "document-context-menu"));
    assert!(!shown(cx, "command-palette"), "the palette stays open");
    cx.dispatch_action(OpenProject);
    cx.run_until_parked();
    assert!(shown(cx, "project-list"));
    assert!(!shown(cx, "document-context-menu"));
    cx.dispatch_action(OpenPalette);
    cx.run_until_parked();
    assert!(!shown(cx, "project-list"), "the Project list stays open");
    cx.dispatch_action(OpenPalette);
    cx.run_until_parked();
    // So do its commands for the document, and leaving it.
    click_toolbar(cx, "header-ask");
    assert!(shown(cx, "ask-menu"));
    cx.dispatch_action(ShowReplies);
    cx.run_until_parked();
    assert!(!shown(cx, "ask-menu"), "Ask AI stays open beside Replies");
    click_toolbar(cx, "header-ask");
    cx.dispatch_action(ShowHome);
    cx.run_until_parked();
    open_member(&tabs, cx, &fixture.lease_doc);
    assert!(!shown(cx, "ask-menu"), "Ask AI is open again");
    assert_eq!(shared(&tabs, cx), None);
}

/// Done when: a document excluded from AI is never shared by Ask.
#[gpui::test]
fn ask_on_an_excluded_document_shares_nothing(cx: &mut TestAppContext) {
    let fixture = fixture();
    let more = more_documents(&fixture);
    {
        let vault = mdoc_vault::Vault::open(fixture.dir.path().join("vault"), &[3; 32]).unwrap();
        for id in [&fixture.lease_doc, &more.unfiled] {
            vault
                .update_document(id, |d| d.exclude_from_ai = true)
                .unwrap();
        }
        vault.flush().unwrap();
    }
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    open_member(&tabs, cx, &fixture.lease_doc);
    click_toolbar(cx, "header-ask");
    click_toolbar(cx, "ask-claude");
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(opened(cx), None);
    // Unfiled and excluded: no offer to move it either (review of #1237).
    tabs.update(cx, |tabs, _| tabs.notices.dismiss());
    open_member(&tabs, cx, &more.unfiled);
    click_toolbar(cx, "header-ask");
    click_toolbar(cx, "ask-claude");
    assert!(!shown(cx, "ask-unfiled"));
    assert_eq!(shared(&tabs, cx), None);
}

/// Review of #1237: Stop sharing, or a menu left over a page since left,
/// shares nothing later.
#[gpui::test]
fn a_later_stop_or_another_page_shares_nothing(cx: &mut TestAppContext) {
    let fixture = fixture();
    let more = more_documents(&fixture);
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    // An Ask waiting for its move, then Stop sharing: the move lands and
    // shares nothing.
    open_member(&tabs, cx, &more.unfiled);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update(cx, |tabs, cx| {
        tabs.ai.ask.after_move(&more.unfiled, AskWith::Claude);
        tabs.stop_sharing_with_ai(cx);
    });
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.move_to_new_project(tab, window, cx)
    });
    wait(cx, 300);
    assert!(
        cx.update(|_, cx| tabs.read(cx).project_of(&more.unfiled))
            .is_some()
    );
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(opened(cx), None);
    // The Project page's menu goes with the page.
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    show_page(&tabs, cx, &fixture.lease);
    close_notices(&tabs, cx);
    click_toolbar(cx, "project-page-ask-more");
    assert!(shown(cx, "project-ask-menu"));
    tabs.update_in(cx, |tabs, window, cx| tabs.show_home(window, cx));
    cx.run_until_parked();
    assert!(!shown(cx, "project-ask-menu"));
    tabs.update(cx, |tabs, cx| {
        tabs.ask_about_project(&fixture.lease.clone(), AskWith::Claude, cx)
    });
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(opened(cx), None);
}

/// Done when: Copy for AI from Ask copies the document as today's Copy
/// for AI does, shares nothing and leaves the app choice alone.
#[gpui::test]
fn copy_for_ai_from_ask_copies_and_shares_nothing(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    let note = open_applied(
        &tabs,
        cx,
        fixture.dir.path(),
        "Anna Petrova note.md",
        "Anna Petrova called.",
        &[("Anna Petrova", mdoc_pii::Category::Person)],
    );
    wait(cx, 800);
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), note);
    let previous = last(&tabs, cx);
    cx.simulate_resize(size(px(600.), px(480.)));
    draw(cx);
    click_toolbar(cx, "header-ask");
    click_toolbar(cx, "ask-copy-for-ai");
    wait(cx, 800);
    assert!(!shown(cx, "ask-unfiled"), "Copy for AI needs no Project");
    assert_eq!(last(&tabs, cx), previous);
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(opened(cx), None);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert!(
        copied
            .as_deref()
            .is_some_and(|text| text.contains("PERSON_3 called.") && !text.contains("Anna")),
        "{copied:?}"
    );
    // The wide toolbar has its direct Copy action.
    cx.simulate_resize(size(px(1400.), px(850.)));
    draw(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    click_toolbar(cx, "primary-share");
    wait(cx, 800);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert!(
        copied
            .as_deref()
            .is_some_and(|text| text.contains("PERSON_3 called.")),
        "{copied:?}"
    );
    // The Project page offers the apps only, Claude first.
    show_page(&tabs, cx, &fixture.estate);
    click_toolbar(cx, "project-page-ask-more");
    assert!(shown(cx, "project-ask-menu"));
    assert!(shown(cx, "project-ask-claude"));
    assert!(shown(cx, "project-ask-chatgpt"));
    click_toolbar(cx, "project-ask-claude");
    assert!(!shown(cx, "project-ask-menu"));
    assert_eq!(shared(&tabs, cx), Some(fixture.estate.clone()));
    assert_eq!(
        opened(cx),
        Some(crate::ai::links::claude(crate::ai::ask::PROJECT_PROMPT))
    );
    assert_eq!(last(&tabs, cx), AskWith::Claude);
}

fn last(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> AskWith {
    cx.update(|_, cx| tabs.read(cx).ask_last())
}
