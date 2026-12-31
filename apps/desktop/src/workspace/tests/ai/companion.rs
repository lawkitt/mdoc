//! The companion window, macOS: its reply's Copy is concealed and its Save
//! as document keeps the reply, and its Replace all replaces exactly what
//! its card listed, in the document's tab, so an AI app reads only the
//! replaced text. An AI app's calls go through the handler the
//! connector's listener runs.
#![cfg(target_os = "macos")]

use crate::workspace::tests::ai::project::{
    call, deliver, fixture, lease_document, open_member, shared_lease,
};
use crate::workspace::tests::*;
use crate::{ai::companion::CompanionView, shelf::menu_bar};
use mdoc_mcp::wire::{Answer, Call, Done, Kind};
use mdoc_store::document_id::VaultId as VaultIdOf;

/// The menu bar item on, as at launch.
fn install_menu_bar(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let handle = cx.window_handle().downcast::<Workspace>().unwrap();
    let preview = cx.update(|_, cx| tabs.read(cx).ai_preview_setting());
    cx.cx.update(|cx| {
        menu_bar::install(handle, true, true, cx);
        menu_bar::set_companion(preview, cx);
    });
}

fn companion(cx: &mut VisualTestContext) -> Option<gpui::WindowHandle<CompanionView>> {
    cx.run_until_parked();
    let open = cx.update(|_, cx| menu_bar::companion(cx));
    let windows = cx.update(|_, cx| {
        (cx.windows().iter())
            .filter(|window| window.downcast::<CompanionView>().is_some())
            .count()
    });
    assert_eq!(
        windows,
        usize::from(open.is_some()),
        "one companion at most"
    );
    open
}

fn view<R>(
    companion: gpui::WindowHandle<CompanionView>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&CompanionView, &gpui::App) -> R,
) -> R {
    companion.read_with(cx, |view, cx| f(view, cx)).unwrap()
}

fn update<R>(
    companion: gpui::WindowHandle<CompanionView>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut CompanionView, &mut Window, &mut gpui::Context<CompanionView>) -> R,
) -> R {
    let result = companion.update(cx, f).unwrap();
    cx.run_until_parked();
    result
}

/// Its Copy right after an Undo in the letter names neither of the two who
/// shared the alias there.
#[gpui::test]
fn the_copy_of_a_reply_counts_an_undo_at_once(cx: &mut TestAppContext) {
    let mut fixture = fixture();
    let store = mdoc_vault::Vault::open(fixture.dir.path().join("vault"), &[3; 32]).unwrap();
    let letter = store.create_document(mdoc_vault::NewDocument {
        project: Some(fixture.lease.clone()),
        title: "Letter".into(),
        source_kind: mdoc_vault::SourceKind::Markdown,
        origin: mdoc_vault::DocumentOrigin::Ordinary,
        markdown: "Anna Petrova met Boris Ivanov.".into(),
    });
    fixture.lease_doc = letter.unwrap().id;
    let names = ["Anna Petrova", "Boris Ivanov"];
    mdoc_vault::test_support::replace_all(&store, &fixture.lease_doc, &names).unwrap();
    store.flush().unwrap();
    drop(store);
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    open_member(&tabs, cx, &fixture.lease_doc);
    let letter = active(&tabs, cx);
    let merged = letter.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_string();
        let boris = text.trim_end_matches('.').rsplit(' ').next().unwrap();
        view.merge_shown(boris, "PERSON_1", cx)
    });
    assert!(merged);
    cx.run_until_parked();
    cx.deactivate_window();
    deliver(&tabs, cx, &fixture, Kind::Reply);
    let open = companion(cx).unwrap();
    crate::workspace::tests::replies::undo(&letter, cx);
    update(open, cx, |view, window, cx| view.copy_reply(window, cx));
    let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
    assert_eq!(copied.text().as_deref(), Some("PERSON_1 pays on time."));
}

/// Done when: the latest reply's Copy puts the restored text on the
/// clipboard marked as restored, and its Save as document makes one
/// Document of it, once.
#[gpui::test]
fn the_restored_reply_copies_and_saves(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let (reply, _) = deliver(&tabs, cx, &fixture, Kind::Reply);
    let open = companion(cx).unwrap();
    let shown = view(open, cx, |view, _| view.content().reply.clone()).unwrap();
    assert_eq!(shown.id, reply);
    assert_eq!(shown.restored, "Anna Petrova pays on time.");
    // Copy: restored, marked as a restored reply's copy.
    update(open, cx, |view, window, cx| view.copy_reply(window, cx));
    let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
    assert_eq!(copied.text().as_deref(), Some("Anna Petrova pays on time."));
    assert!(crate::review::restored_clipboard::is_restored(&copied));
    // Save as document: one new Document in Lease, restored.
    let members = |cx: &mut VisualTestContext| vault(&tabs, cx).documents_in(Some(&fixture.lease));
    let before = members(cx).len();
    update(open, cx, |view, _, cx| view.save_reply(cx));
    wait(cx, 800);
    let after = members(cx);
    assert_eq!(after.len(), before + 1);
    let made = (after.iter())
        .find(|summary| summary.id != fixture.lease_doc)
        .unwrap();
    let made = vault(&tabs, cx).document(&made.id).unwrap();
    assert_eq!(made.from_reply.as_deref(), Some(reply.as_str()));
    assert!(made.markdown.contains("Anna Petrova pays on time."));
    // Once: a second click makes nothing more.
    update(open, cx, |view, _, cx| view.save_reply(cx));
    wait(cx, 800);
    assert_eq!(members(cx).len(), before + 1);
}

// ---- Review in the companion -----------------------------------------------

/// Claude asks for `document`: it needs review, and the companion opens
/// with its request.
fn asked(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    document: &str,
) -> (gpui::WindowHandle<CompanionView>, Answer) {
    let answer = call(tabs, cx, read(document));
    assert!(
        matches!(answer, Answer::Ok(Done::NeedsReview { .. })),
        "{answer:?}"
    );
    (companion(cx).expect("a review request opens it"), answer)
}

fn read(document: &str) -> Call {
    Call::GetDocument {
        doc_id: document.to_owned(),
        part: None,
    }
}

fn step(
    open: gpui::WindowHandle<CompanionView>,
    cx: &mut VisualTestContext,
) -> Option<crate::workspace::ReviewStep> {
    view(open, cx, |view, _| {
        view.content().review.clone().map(|review| review.step)
    })
}

/// What the tab holding `document` says of it: whether it may leave, and
/// what it still asks about.
fn tab_review(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    document: &str,
) -> Option<(bool, usize)> {
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let tab = tabs.companion_tab(document, cx)?;
        let view = tabs.tab_view(tab)?;
        let view = view.read(cx);
        Some((
            view.pii.shown().readiness.is_ready(),
            view.pii.shown().asked(),
        ))
    })
}

/// Done when: a document that needs review lists its pending proposals;
/// Replace all replaces them all in mdoc's window, and the save makes it
/// Ready as the window's rules do; the AI app's next read gets the
/// replaced text.
#[gpui::test]
fn replace_all_in_the_companion_makes_the_document_ready(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let text = "Anna Petrova rents from Boris Ivanov. Anna Petrova pays.";
    let memo = lease_document(&tabs, cx, &fixture, text, &["Anna Petrova", "Boris Ivanov"]);
    let (open, _) = asked(&tabs, cx, &memo);
    let Some(crate::workspace::ReviewStep::Proposals(proposals)) = step(open, cx) else {
        panic!("its proposals");
    };
    let listed: Vec<_> = (proposals.iter())
        .map(|p| (p.original.as_str(), p.mentions))
        .collect();
    assert_eq!(listed, [("Anna Petrova", 2), ("Boris Ivanov", 1)]);
    assert!(proposals.iter().all(|p| !p.alias.is_empty()));
    // The card says Replace all opens it, though the connector lists it
    // as never reviewed, not as names left to replace.
    let (opens, state) = view(open, cx, |view, _| {
        let content = view.content();
        let review = content.review.as_ref().unwrap();
        let listed = (content.documents.as_ref().unwrap().iter())
            .find(|d| d.id == review.document)
            .unwrap();
        (review.opens, listed.state.clone())
    });
    assert!(opens, "{state}");
    // Replace all: in mdoc's window.
    update(open, cx, |view, _, cx| view.replace_all(cx));
    wait(cx, 3000);
    let stored = vault(&tabs, cx).document(&memo).unwrap();
    let expected = "PERSON_1 rents from PERSON_3. PERSON_1 pays.";
    assert_eq!(stored.markdown, expected);
    // Ready exactly as the window's rules say: its tab would save it so.
    assert_eq!(tab_review(&tabs, cx, &memo), Some((true, 0)));
    // The AI app's retry reads it.
    let answer = call(&tabs, cx, read(&memo));
    let Answer::Ok(Done::Text { text, .. }) = answer else {
        panic!("readable now: {answer:?}");
    };
    assert!(text.contains(expected), "{text}");
    crate::document::DocumentView::hold_scans(false);
}

/// Done when: Replace all replaces only what the card listed: when the
/// review proposes anything else by the time its tab has settled, nothing
/// is replaced and the card lists what it proposes now.
#[gpui::test]
fn replace_all_replaces_only_what_the_card_listed(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let text = "Anna Petrova rents from Boris Ivanov.";
    let memo = lease_document(&tabs, cx, &fixture, text, &["Anna Petrova", "Boris Ivanov"]);
    let (open, _) = asked(&tabs, cx, &memo);
    let Some(crate::workspace::ReviewStep::Proposals(mut proposals)) = step(open, cx) else {
        panic!("its proposals");
    };
    // The card showed one fewer than the review holds.
    proposals.pop();
    cx.update(|window, cx| {
        tabs.update(cx, |tabs, cx| {
            tabs.companion_replace_all(&memo, proposals, window, cx)
        })
    });
    wait(cx, 3000);
    let stored = vault(&tabs, cx).document(&memo).unwrap();
    assert_eq!(stored.markdown, text);
    let Some(crate::workspace::ReviewStep::Proposals(now)) = step(open, cx) else {
        panic!("its proposals again");
    };
    assert_eq!(now.len(), 2);
    crate::document::DocumentView::hold_scans(false);
}

/// Review of #1269: with mdoc's live views all taken, Replace all on a
/// closed document still runs, its tab stays live after it, and Undo there
/// takes the step back; a request for another document meanwhile does not
/// stop it.
#[gpui::test]
fn replace_all_outlasts_eviction_and_a_newer_request(cx: &mut TestAppContext) {
    use crate::workspace::saving::live_views::LIMIT;
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let text = "Anna Petrova rents.";
    let memo = lease_document(&tabs, cx, &fixture, text, &["Anna Petrova"]);
    let others: Vec<String> = (0..=LIMIT)
        .map(|_| lease_document(&tabs, cx, &fixture, "A note.", &[]))
        .collect();
    for other in &others {
        let id = VaultIdOf::parse(other).unwrap();
        cx.update(|window, cx| {
            tabs.update(cx, |tabs, cx| tabs.open_vault_document(id, window, cx))
        });
        cx.run_until_parked();
    }
    cx.deactivate_window();
    let (open, _) = asked(&tabs, cx, &memo);
    update(open, cx, |view, _, cx| view.replace_all(cx));
    // Another document needs review and is asked for meanwhile.
    let later = lease_document(&tabs, cx, &fixture, "Clara Moss pays.", &[]);
    assert!(matches!(
        call(&tabs, cx, read(&later)),
        Answer::Ok(Done::NeedsReview { .. })
    ));
    wait(cx, 3000);
    assert_eq!(tab_review(&tabs, cx, &memo), Some((true, 0)));
    let review = view(open, cx, |view, _| view.content().review.clone()).unwrap();
    assert_eq!(review.document, later, "the newer request shows");
    // Still live after another document opens; its Undo takes it back.
    let tab = cx.update(|_, cx| tabs.read(cx).companion_tab(&memo, cx));
    let tab = tab.expect("its tab");
    let id = VaultIdOf::parse(&others[0]).unwrap();
    cx.update(|window, cx| tabs.update(cx, |tabs, cx| tabs.open_vault_document(id, window, cx)));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| tabs.read(cx).tab_view(tab).is_some()));
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    cx.run_until_parked();
    let editor = cx.update(|_, cx| {
        let view = tabs.read(cx).tab_view(tab).unwrap();
        view.read(cx).editor.read(cx).focus_handle(cx)
    });
    cx.update(|window, cx| window.focus(&editor, cx));
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    let shown = cx.update(|_, cx| {
        let view = tabs.read(cx).tab_view(tab).unwrap();
        view.read(cx).editor.read(cx).text().to_owned()
    });
    assert_eq!(shown, text);
    crate::document::DocumentView::hold_scans(false);
}

/// #2258: an AI app that asks again and again for documents that need review
/// costs one look at them per poll, and none where nothing is new; mdoc
/// froze for minutes.
#[gpui::test]
fn many_refused_reads_cost_the_companion_one_look(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let memo = lease_document(
        &tabs,
        cx,
        &fixture,
        "Anna Petrova rents.",
        &["Anna Petrova"],
    );
    let other = lease_document(&tabs, cx, &fixture, "Clara Moss pays.", &["Clara Moss"]);
    let (open, _) = asked(&tabs, cx, &memo);
    let looks = std::rc::Rc::new(std::cell::Cell::new(0));
    // Each look makes its rows anew.
    let _counted = cx.update(|_, cx| {
        let looks = looks.clone();
        cx.observe_new(move |_: &mut crate::shelf::shelf_ui::ShelfRows, _, _| {
            looks.set(looks.get() + 1)
        })
    });
    // The window hears of them all at its next poll.
    let ask = |documents: &[&String], cx: &mut VisualTestContext| {
        for document in documents {
            cx.update(|_, cx| {
                let running = tabs.read(cx).ai.connector.as_ref().unwrap();
                running.call(&mdoc_mcp::wire::Request {
                    v: mdoc_mcp::wire::VERSION,
                    app: "claude-ai".into(),
                    call: read(document),
                });
            });
        }
        wait(cx, 300);
        looks.take()
    };
    assert_eq!(ask(&[&memo; 20], cx), 0, "it shows that request already");
    assert_eq!(ask(&[&memo, &other, &memo, &other], cx), 1);
    let now = view(open, cx, |view, _| {
        view.content().review.clone().unwrap().document
    });
    assert_eq!(now, other);
    deliver(&tabs, cx, &fixture, Kind::Reply);
    assert_eq!(looks.take(), 1, "a delivery");
    crate::document::DocumentView::hold_scans(false);
}

/// #2258: with mdoc in front, nothing opens over it, or moves the page away
/// from the user's next words; the badge says what came.
#[gpui::test]
fn a_delivery_does_not_get_in_the_way(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    cx.update(|window, _| window.activate_window());
    open_member(&tabs, cx, &fixture.lease_doc);
    let open_deliveries =
        |tabs: &mut Workspace, _: &mut Window, cx: &mut gpui::Context<Workspace>| {
            let mut preferences = tabs.window.preferences.borrow_mut();
            let ai = &mut preferences.current.as_mut().unwrap().ai_connector;
            ai.open_deliveries = true;
            let config = preferences.current.clone().unwrap();
            drop(preferences);
            tabs.settings.update(cx, |panel, _| panel.draft = config);
        };
    tabs.update_in(cx, open_deliveries);
    let editor = cx.update(|_, cx| tabs.read(cx).active_view().unwrap().read(cx).editor.clone());
    cx.update(|window, cx| window.focus(&editor.read(cx).focus_handle(cx), cx));
    draw(cx);
    deliver(&tabs, cx, &fixture, Kind::Reply);
    assert!(companion(cx).is_none(), "over mdoc's own window");
    let page = |cx: &mut VisualTestContext| cx.update(|_, cx| tabs.read(cx).reply_page.is_some());
    assert!(!page(cx), "the next words would go to it");
    assert!(cx.update(|_, cx| tabs.read(cx).arrival_badge().is_some()));
    // With nothing being written, it opens as before.
    tabs.update_in(cx, |tabs, window, cx| {
        let sidebar = tabs.sidebar_controls.toggle_focus.clone();
        window.focus(&sidebar, cx);
    });
    draw(cx);
    deliver(&tabs, cx, &fixture, Kind::Reply);
    assert!(page(cx));
    crate::document::DocumentView::hold_scans(false);
}
