//! The companion window, macOS: its reply's Copy is concealed and its Save
//! as document keeps the reply, and its Replace all replaces exactly what
//! its card listed, in the document's tab, so an AI app reads only the
//! replaced text. An AI app's calls go through the handler the
//! connector's listener runs.
#![cfg(target_os = "macos")]

use crate::workspace::tests::ai::project::{Fixture, call, deliver, fixture, shared_lease};
use crate::workspace::tests::*;
use crate::{ai::companion::CompanionView, shelf::menu_bar};
use mdoc_mcp::wire::{Answer, Call, Done, Kind};
use mdoc_pii::Category::Person;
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

/// "Anna Petrova" is PERSON_1 in "Lease", before the window opens, so its
/// reply restores and its document is a shelf row.
fn name_anna(fixture: &Fixture) {
    let vault = mdoc_vault::Vault::open(fixture.dir.path().join("vault"), &[3; 32]).unwrap();
    seed_name(
        &vault,
        &fixture.lease,
        Person,
        &["Anna Petrova"],
        "PERSON_1",
    );
    mdoc_vault::test_support::ready_with_its_aliases(&vault, &fixture.lease_doc).unwrap();
    vault.flush().unwrap();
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

/// Done when: the latest reply's Copy puts the restored text on the
/// clipboard marked as restored, and its Save as document makes one
/// Document of it, once.
#[gpui::test]
fn the_restored_reply_copies_and_saves(cx: &mut TestAppContext) {
    let fixture = fixture();
    name_anna(&fixture);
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

/// Lease's memo now reads `text` and needs review: its saved review
/// proposes each of `proposed` and keeps each of `kept`, as a scan and the
/// window's own decisions would leave it.
fn needs_review(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
    text: &str,
    proposed: &[&str],
    kept: &[&str],
) {
    let vault = vault(tabs, cx);
    let owner = match vault.document(&fixture.lease_doc).unwrap().project {
        Some(project) => mdoc_vault::Owner::Project(project),
        None => mdoc_vault::Owner::Document(fixture.lease_doc.clone()),
    };
    let mut review = mdoc_pii::Review::default();
    review.set_names(vault.names_of(&fixture.lease_doc, &owner).unwrap());
    for name in proposed.iter().chain(kept) {
        let at = text.find(name).unwrap();
        let id = review
            .add_manual(text, at..at + name.len(), Person)
            .unwrap();
        if kept.contains(name) {
            review.keep(id, None);
        }
    }
    let saved = review.save_names(text).unwrap();
    vault
        .update_document(&fixture.lease_doc, |d| {
            d.markdown = text.into();
            d.review = Some(saved);
            d.scanned = true;
            d.set_ready(false);
        })
        .unwrap();
}

/// Claude asks for Lease's memo: it needs review, and the companion opens
/// with its request.
fn asked(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
) -> (gpui::WindowHandle<CompanionView>, Answer) {
    let answer = call(tabs, cx, read_lease(fixture));
    assert!(
        matches!(answer, Answer::Ok(Done::NeedsReview { .. })),
        "{answer:?}"
    );
    (companion(cx).expect("a review request opens it"), answer)
}

fn read_lease(fixture: &Fixture) -> Call {
    Call::GetDocument {
        doc_id: fixture.lease_doc.clone(),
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

/// What the tab holding Lease's memo says of its review: Ready as its
/// save would write it, and the proposals left.
fn tab_review(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
) -> Option<(bool, usize)> {
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let tab = tabs.companion_tab(&fixture.lease_doc, cx)?;
        let view = tabs.tab_view(tab)?;
        let view = view.read(cx);
        Some((
            crate::workspace::shelf_source::ready(view, cx),
            view.pii.review().remaining(),
        ))
    })
}

/// The companion lists what a closed document still proposes and names
/// nobody: a name forgotten since is not made anew by looking.
#[gpui::test]
fn the_companion_names_nobody_by_looking(cx: &mut TestAppContext) {
    use mdoc_pii::names::Names as _;
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    let text = "Boris Ivanov met Clara Moss.";
    let both = ["Boris Ivanov", "Clara Moss"];
    needs_review(&tabs, cx, &fixture, text, &both, &[]);
    let owner = mdoc_vault::Owner::Project(fixture.lease.clone());
    let names = vault(&tabs, cx).names(&owner).unwrap();
    let table = names.table();
    let boris = (table.names.iter())
        .find(|name| name.holding(both[0]).is_some())
        .unwrap();
    names.forget(&boris.id).unwrap();
    let before = names.table();
    let (open, _) = asked(&tabs, cx, &fixture);
    assert!(matches!(
        step(open, cx),
        Some(crate::workspace::ReviewStep::Proposals(proposals)) if proposals.len() == 2
    ));
    assert_eq!(names.table().names.len(), before.names.len());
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
    needs_review(
        &tabs,
        cx,
        &fixture,
        text,
        &["Anna Petrova", "Boris Ivanov"],
        &[],
    );
    let (open, _) = asked(&tabs, cx, &fixture);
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
    let stored = vault(&tabs, cx).document(&fixture.lease_doc).unwrap();
    let expected = format!(
        "{a} rents from {b}. {a} pays.",
        a = proposals[0].alias,
        b = proposals[1].alias
    );
    assert_eq!(stored.markdown, expected);
    // Ready exactly as the window's rules say: its tab would save it so.
    assert_eq!(tab_review(&tabs, cx, &fixture), Some((true, 0)));
    assert_eq!(
        vault(&tabs, cx).readiness(&fixture.lease_doc).unwrap(),
        mdoc_vault::Readiness::Ready
    );
    // The AI app's retry reads it.
    let read = call(&tabs, cx, read_lease(&fixture));
    let Answer::Ok(Done::Text { text, .. }) = read else {
        panic!("readable now: {read:?}");
    };
    assert!(text.contains(&expected), "{text}");
    crate::document::DocumentView::hold_scans(false);
}

/// Done when: a Keep left in the review keeps the Project's document not
/// Ready after the companion's Replace all, as a Project has no Keep
/// (#1429), and an AI app's read is still refused.
#[gpui::test]
fn a_kept_name_keeps_the_document_from_ai_after_replace_all(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _notes) = shared_lease(cx, &fixture);
    install_menu_bar(&tabs, cx);
    needs_review(
        &tabs,
        cx,
        &fixture,
        "Anna Petrova rents from Boris Ivanov.",
        &["Anna Petrova"],
        &["Boris Ivanov"],
    );
    let (open, _) = asked(&tabs, cx, &fixture);
    let Some(crate::workspace::ReviewStep::Proposals(proposals)) = step(open, cx) else {
        panic!("its proposals");
    };
    assert_eq!(proposals.len(), 1, "a Keep is no proposal");
    update(open, cx, |view, _, cx| view.replace_all(cx));
    wait(cx, 3000);
    let (_, left) = tab_review(&tabs, cx, &fixture).unwrap();
    assert_eq!(left, 0);
    let readiness = vault(&tabs, cx).readiness(&fixture.lease_doc).unwrap();
    assert!(!readiness.is_ready(), "{readiness:?}");
    assert!(matches!(
        call(&tabs, cx, read_lease(&fixture)),
        Answer::Ok(Done::NeedsReview { .. })
    ));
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
    needs_review(
        &tabs,
        cx,
        &fixture,
        text,
        &["Anna Petrova", "Boris Ivanov"],
        &[],
    );
    let (open, _) = asked(&tabs, cx, &fixture);
    let Some(crate::workspace::ReviewStep::Proposals(mut proposals)) = step(open, cx) else {
        panic!("its proposals");
    };
    // The card showed one fewer than the review holds.
    proposals.pop();
    let document = fixture.lease_doc.clone();
    cx.update(|window, cx| {
        tabs.update(cx, |tabs, cx| {
            tabs.companion_replace_all(&document, proposals, window, cx)
        })
    });
    wait(cx, 3000);
    let stored = vault(&tabs, cx).document(&fixture.lease_doc).unwrap();
    assert_eq!(stored.markdown, text);
    let Some(crate::workspace::ReviewStep::Proposals(now)) = step(open, cx) else {
        panic!("its proposals again");
    };
    assert_eq!(now.len(), 2);
    crate::document::DocumentView::hold_scans(false);
}

/// A new document in Lease that reads `text`, by title `title`.
fn lease_document(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
    title: &str,
    text: &str,
) -> String {
    vault(tabs, cx)
        .create_document(mdoc_vault::NewDocument {
            project: Some(fixture.lease.clone()),
            title: title.into(),
            source_kind: mdoc_vault::SourceKind::Markdown,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: text.into(),
        })
        .unwrap()
        .id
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
    needs_review(&tabs, cx, &fixture, text, &["Anna Petrova"], &[]);
    let others: Vec<String> = (0..=LIMIT)
        .map(|i| lease_document(&tabs, cx, &fixture, &format!("Note {i}"), "A note."))
        .collect();
    for other in &others {
        let id = VaultIdOf::parse(other).unwrap();
        cx.update(|window, cx| {
            tabs.update(cx, |tabs, cx| tabs.open_vault_document(id, window, cx))
        });
        cx.run_until_parked();
    }
    cx.deactivate_window();
    let (open, _) = asked(&tabs, cx, &fixture);
    update(open, cx, |view, _, cx| view.replace_all(cx));
    // Another document needs review and is asked for meanwhile.
    let later = lease_document(&tabs, cx, &fixture, "Later", "Boris Ivanov pays.");
    let read_later = Call::GetDocument {
        doc_id: later.clone(),
        part: None,
    };
    assert!(matches!(
        call(&tabs, cx, read_later),
        Answer::Ok(Done::NeedsReview { .. })
    ));
    wait(cx, 3000);
    assert_eq!(
        vault(&tabs, cx).readiness(&fixture.lease_doc).unwrap(),
        mdoc_vault::Readiness::Ready
    );
    let review = view(open, cx, |view, _| view.content().review.clone()).unwrap();
    assert_eq!(review.document, later, "the newer request shows");
    // Still live after another document opens; its Undo takes it back.
    let tab = cx.update(|_, cx| tabs.read(cx).companion_tab(&fixture.lease_doc, cx));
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
