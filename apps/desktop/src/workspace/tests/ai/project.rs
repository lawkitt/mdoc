//! The AI project in the window: what an AI app may read (only the shared
//! Project, nothing after Stop sharing or with "AI connector (preview)"
//! off), the scan on entry, and notifications that name nothing. An AI
//! app's calls go through the handler the connector's listener runs.
use crate::workspace::tests::*;
use mdoc_mcp::wire::{self, Answer, Call, Done, Kind, Refusal, Request};
use mdoc_store::settings;

/// Two Projects in a Vault in `dir`, "Lease" (pinned) and "Estate", each
/// with one Ready document: their ids and the documents'.
pub(in crate::workspace::tests) struct Fixture {
    pub(in crate::workspace::tests) dir: tempfile::TempDir,
    pub(in crate::workspace::tests) lease: String,
    pub(in crate::workspace::tests) lease_doc: String,
    pub(in crate::workspace::tests) estate: String,
    pub(in crate::workspace::tests) estate_doc: String,
}

pub(in crate::workspace::tests) fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let vault = mdoc_vault::Vault::open(dir.path().join("vault"), &[3; 32]).unwrap();
    let mut made = Vec::new();
    // "Lease" is pinned, so it lists first.
    for (name, text, pinned) in [
        ("Estate", "PERSON_1 inherits.", false),
        ("Lease", "PERSON_1 rents.", true),
    ] {
        let project = vault
            .create_project(mdoc_vault::NewProject {
                name: name.into(),
                colour: None,
                pinned,
            })
            .unwrap();
        let document = vault
            .create_document(mdoc_vault::NewDocument {
                project: Some(project.id.clone()),
                title: format!("{name} memo"),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: text.into(),
            })
            .unwrap();
        vault
            .update_document(&document.id, |d| {
                d.scanned = true;
                d.set_ready(true);
            })
            .unwrap();
        made.push((project.id, document.id));
    }
    vault.flush().unwrap();
    let [(estate, estate_doc), (lease, lease_doc)] = <[_; 2]>::try_from(made).unwrap();
    Fixture {
        dir,
        lease,
        lease_doc,
        estate,
        estate_doc,
    }
}

pub(in crate::workspace::tests) fn boot_fixture<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &fixture.dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    tabs.update(cx, |tabs, cx| tabs.load_projects(cx));
    draw(cx);
    (tabs, cx)
}

/// Turn "AI connector (preview)" on or off, as Settings applying it does.
pub(in crate::workspace::tests) fn set_preview(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    on: bool,
) {
    tabs.update_in(cx, |tabs, window, cx| {
        (tabs
            .window
            .preferences
            .borrow_mut()
            .current
            .as_mut()
            .unwrap())
        .ai_connector
        .preview = on;
        tabs.refresh_ai_connector(window, cx);
    });
    cx.run_until_parked();
    draw(cx);
}

/// AI app "claude-ai" makes `call`, as through the pipe; the window hears
/// of it at its next poll.
pub(in crate::workspace::tests) fn call(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    call: Call,
) -> Answer {
    let answer = cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let running = tabs.ai.connector.as_ref().expect("the connector runs");
        running.call(&Request {
            v: wire::VERSION,
            app: "claude-ai".into(),
            call,
        })
    });
    wait(cx, 300);
    answer
}

fn list(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Answer {
    call(tabs, cx, Call::ListDocuments)
}

pub(in crate::workspace::tests) fn shared(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    cx.update(|_, cx| tabs.read(cx).ai.connector.as_ref()?.connector.ai_project())
}

fn prompt(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    draw(cx);
    cx.update(|_, cx| tabs.read(cx).ai.project.prompt().map(|p| p.choices.clone()))
}

/// The pseudonymization model as Settings found it: set up, or missing.
fn pii_model(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, ready: bool) {
    let (panel, model) = cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let config = tabs
            .window
            .preferences
            .borrow()
            .snapshot()
            .unwrap()
            .pseudonymization;
        (tabs.settings.clone(), settings::Model::Pii(config.model))
    });
    panel.update(cx, |panel, cx| {
        panel.pending.fill(Default::default());
        panel.statuses[crate::settings::Panel::index(model)] = if ready {
            crate::settings::Status::Ready
        } else {
            crate::settings::Status::Missing
        };
        cx.notify();
    });
}

pub(in crate::workspace::tests) fn show_page(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) {
    let id = id.to_string();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.show_project_page(
            &id,
            crate::workspace::projects::project_page::Place::Header,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    draw(cx);
}

pub(in crate::workspace::tests) fn open_member(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) {
    let id = mdoc_store::document_id::VaultId::parse(id).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(id, window, cx)
    });
    cx.run_until_parked();
    draw(cx);
}

/// Done when: an AI app asking while nothing is shared is refused, and
/// prompts; only Share shares, and after Not now it is still refused.
#[gpui::test]
fn nothing_is_read_until_a_project_is_shared(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    assert_eq!(list(&tabs, cx), Answer::Refused(Refusal::NothingShared));
    assert!(
        prompt(&tabs, cx).is_some(),
        "asking with nothing shared prompts"
    );
    assert_eq!(shared(&tabs, cx), None);
    click_toolbar(cx, "ai-share");
    assert_eq!(shared(&tabs, cx), Some(fixture.lease.clone()));
    assert!(matches!(
        list(&tabs, cx),
        Answer::Ok(Done::Documents { .. })
    ));
    // Nothing shared again: Not now shares nothing.
    tabs.update(cx, |tabs, cx| tabs.stop_sharing_with_ai(cx));
    list(&tabs, cx);
    assert!(prompt(&tabs, cx).is_some());
    click_toolbar(cx, "ai-share-not-now");
    assert_eq!(list(&tabs, cx), Answer::Refused(Refusal::NothingShared));
    assert_eq!(shared(&tabs, cx), None);
}

/// Done when: the share never follows the view. The prompt offers the
/// Project last viewed first; only Share shares, and viewing another
/// Project or its documents never changes what is shared.
#[gpui::test]
fn the_share_does_not_follow_the_view(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    show_page(&tabs, cx, &fixture.estate);
    list(&tabs, cx);
    assert_eq!(
        prompt(&tabs, cx).unwrap(),
        [fixture.estate.clone(), fixture.lease.clone()],
        "the last-viewed Project comes first"
    );
    // Viewing another Project while it shows chooses nothing.
    open_member(&tabs, cx, &fixture.lease_doc);
    assert_eq!(shared(&tabs, cx), None);
    click_toolbar(cx, "ai-share");
    assert_eq!(shared(&tabs, cx), Some(fixture.estate.clone()));
    // The view moves on; the share stays.
    show_page(&tabs, cx, &fixture.lease);
    open_member(&tabs, cx, &fixture.lease_doc);
    tabs.update_in(cx, |tabs, window, cx| tabs.show_home(window, cx));
    cx.run_until_parked();
    assert_eq!(shared(&tabs, cx), Some(fixture.estate.clone()));
    let Answer::Ok(Done::Documents { documents }) = list(&tabs, cx) else {
        panic!("the shared Project is listed");
    };
    let ids: Vec<_> = documents.into_iter().map(|row| row.doc_id).collect();
    assert_eq!(ids, std::slice::from_ref(&fixture.estate_doc));
    // After Stop sharing, the Project viewed since is offered first, and
    // the one chosen is shared, not the one in view.
    tabs.update(cx, |tabs, cx| tabs.stop_sharing_with_ai(cx));
    list(&tabs, cx);
    assert_eq!(prompt(&tabs, cx).unwrap()[0], fixture.lease);
    click_toolbar(cx, "ai-share-choice-1");
    click_toolbar(cx, "ai-share");
    assert_eq!(shared(&tabs, cx), Some(fixture.estate.clone()));
}

/// Done when: Stop sharing, from the sidebar or the Project page, clears
/// the share: AI apps read nothing.
#[gpui::test]
fn stop_sharing_clears_the_share(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    expand_sidebar(&tabs, cx);
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.lease.clone(), cx)
    });
    click_toolbar(cx, "ai-stop-sharing");
    assert_eq!(shared(&tabs, cx), None);
    let read = Call::GetDocument {
        doc_id: fixture.lease_doc.clone(),
        part: None,
    };
    assert_eq!(
        call(&tabs, cx, read.clone()),
        Answer::Refused(Refusal::NothingShared)
    );
    // The Project page's own Stop sharing.
    tabs.update(cx, |tabs, cx| {
        tabs.ai.project.not_now(std::time::Instant::now());
        tabs.share_with_ai(&fixture.lease.clone(), cx)
    });
    show_page(&tabs, cx, &fixture.lease);
    click_toolbar(cx, "project-page-stop-sharing");
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(
        call(&tabs, cx, read),
        Answer::Refused(Refusal::NothingShared)
    );
}

/// Done when: a document entering the AI project is scanned in its tab,
/// as Pseudonymize scans, and nothing is replaced by itself.
#[gpui::test]
fn a_document_entering_the_ai_project_is_scanned_not_replaced(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.lease.clone(), cx)
    });
    let opened = std::cell::Cell::new(0);
    let open = |cx: &mut VisualTestContext| {
        opened.set(opened.get() + 1);
        let path = fixture
            .dir
            .path()
            .join(format!("signing {}.md", opened.get()));
        // Each its own source, or Open finds the first again.
        let text = format!("Maria Lopez signs for Bob, copy {}.", opened.get());
        std::fs::write(&path, text).unwrap();
        tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
        cx.run_until_parked();
        cx.update(|_, cx| tabs.read(cx).tabs.active())
    };
    let scanning = |cx: &mut VisualTestContext, id: u64| {
        let view = cx.update(|_, cx| tabs.read(cx).tab_view(id).unwrap());
        cx.update(|_, cx| view.read(cx).pii.scanning())
    };
    // Unfiled, and then into a Project that isn't shared: no scan.
    pii_model(&tabs, cx, true);
    let elsewhere = open(cx);
    assert!(!scanning(cx, elsewhere));
    move_tab(&tabs, cx, elsewhere, Some(&fixture.estate));
    assert_eq!(
        project_of_tab(&tabs, cx, elsewhere),
        Some(fixture.estate.clone())
    );
    assert!(!scanning(cx, elsewhere));
    // Into the AI project while the model isn't set up: no scan, and no
    // setup card by itself.
    pii_model(&tabs, cx, false);
    let waiting = open(cx);
    move_tab(&tabs, cx, waiting, Some(&fixture.lease));
    assert_eq!(
        project_of_tab(&tabs, cx, waiting),
        Some(fixture.lease.clone())
    );
    assert!(!scanning(cx, waiting));
    // Once Settings has set the model up, the waiting one scans.
    pii_model(&tabs, cx, true);
    let (panel, model) = cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let config = tabs
            .window
            .preferences
            .borrow()
            .snapshot()
            .unwrap()
            .pseudonymization;
        (tabs.settings.clone(), settings::Model::Pii(config.model))
    });
    panel.update(cx, |_, cx| {
        cx.emit(crate::settings::Event::Finished(model, Ok(None)))
    });
    cx.run_until_parked();
    assert!(
        scanning(cx, waiting),
        "a member that waited for the model scans"
    );
    // Its scan fails: later loads and shares don't start it again.
    let view = cx.update(|_, cx| tabs.read(cx).tab_view(waiting).unwrap());
    view.update(cx, |view, cx| {
        view.finish_scan(Err("The model failed.".into()), cx)
    });
    tabs.update(cx, |tabs, cx| tabs.scan_on_entry(cx));
    assert!(
        !scanning(cx, waiting),
        "a failed entry scan does not repeat"
    );
    // Closed and opened again, in a new tab, it scans there.
    let document = document_of(&tabs, waiting, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(waiting, window, cx));
    cx.run_until_parked();
    open_member(&tabs, cx, &document);
    let reopened = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_ne!(reopened, waiting);
    assert!(
        scanning(cx, reopened),
        "a reopened member scans in its new tab"
    );
    // Into the AI project: its tab scans.
    let entering = open(cx);
    move_tab(&tabs, cx, entering, Some(&fixture.lease));
    assert_eq!(
        project_of_tab(&tabs, cx, entering),
        Some(fixture.lease.clone())
    );
    assert!(
        scanning(cx, entering),
        "a document entering the AI project scans"
    );
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("Maria Lopez").unwrap();
        view.finish_scan(
            Ok(vec![mdoc_pii::Detection {
                range: start..start + "Maria Lopez".len(),
                category: mdoc_pii::Category::Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            }]),
            cx,
        );
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.pii.review().remaining(), 1, "proposed");
        assert!(view.pii.review().applied().is_empty(), "never replaced");
        assert!(view.editor.read(cx).text().contains("Maria Lopez"));
    });
    // It scans once: a later load or share starts nothing.
    tabs.update(cx, |tabs, cx| tabs.scan_on_entry(cx));
    assert!(!scanning(cx, entering));
    // The other Project shared now: its open member enters, and scans.
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.estate.clone(), cx)
    });
    assert!(scanning(cx, elsewhere));
    crate::document::DocumentView::hold_scans(false);
}

/// Done when: with "AI connector (preview)" off no connector runs;
/// turning it off clears the share, and on again shares nothing.
#[gpui::test]
fn turning_the_setting_off_clears_the_share(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    assert!(cx.update(|_, cx| tabs.read(cx).ai.connector.is_none()));
    set_preview(&tabs, cx, true);
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.lease.clone(), cx)
    });
    assert!(matches!(
        list(&tabs, cx),
        Answer::Ok(Done::Documents { .. })
    ));
    set_preview(&tabs, cx, false);
    assert!(cx.update(|_, cx| tabs.read(cx).ai.connector.is_none()));
    // On once more: memory only, nothing is shared.
    set_preview(&tabs, cx, true);
    assert_eq!(shared(&tabs, cx), None);
    assert_eq!(list(&tabs, cx), Answer::Refused(Refusal::NothingShared));
}

// ---- Item 9: notifications and where a reply lands -----------------------

use crate::workspace::ai::deliveries::{Note, Notifier};
use std::{cell::RefCell, rc::Rc};

pub(in crate::workspace::tests) type Notes = Rc<RefCell<Vec<Note>>>;

/// The window's notifications go to a recorder, never the OS.
pub(in crate::workspace::tests) fn record_notes(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Notes {
    let (notifier, notes) = Notifier::recording();
    tabs.update(cx, |tabs, _| tabs.ai.deliveries.notifier = notifier);
    notes
}

/// The connector on, "Lease" shared, the sidebar open, and the window in
/// the background, as while the user is in the AI app.
pub(in crate::workspace::tests) fn shared_lease<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, &'a mut VisualTestContext, Notes) {
    let (tabs, cx) = boot_fixture(cx, fixture);
    let notes = record_notes(&tabs, cx);
    expand_sidebar(&tabs, cx);
    set_preview(&tabs, cx, true);
    tabs.update(cx, |tabs, cx| {
        tabs.share_with_ai(&fixture.lease.clone(), cx)
    });
    cx.deactivate_window();
    draw(cx);
    (tabs, cx, notes)
}

pub(in crate::workspace::tests) fn deliver(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
    kind: Kind,
) -> (String, Option<String>) {
    // A delivery names a document the app read.
    call(
        tabs,
        cx,
        Call::GetDocument {
            doc_id: fixture.lease_doc.clone(),
            part: None,
        },
    );
    let delivered = call(
        tabs,
        cx,
        Call::Deliver {
            kind,
            title: Some("Rent check for Lease".into()),
            read: vec![fixture.lease_doc.clone()],
            markdown: "PERSON_1 pays on time.".into(),
        },
    );
    let Answer::Ok(Done::Delivered {
        reply, document, ..
    }) = delivered
    else {
        panic!("delivered: {delivered:?}");
    };
    (reply, document)
}

#[cfg(target_os = "macos")]
pub(in crate::workspace::tests) fn window_active(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.is_window_active())
}

#[cfg(target_os = "macos")]
pub(in crate::workspace::tests) fn document_shown(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        if tabs.reply_page.is_some() || tabs.project_ui.page.is_some() {
            return None;
        }
        let view = tabs.active_view()?;
        let document = view.read(cx).session.document.vault.clone()?;
        Some(document.as_str().to_string())
    })
}

/// The document in front shows its Review panel, as Pseudonymize opens
/// it.
#[cfg(target_os = "macos")]
pub(in crate::workspace::tests) fn review_open(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> bool {
    cx.update(|_, cx| {
        let view = tabs.read(cx).active_view();
        view.is_some_and(|view| {
            let view = view.read(cx);
            view.replacements_open() && view.inspector == crate::document::Inspector::Review
        })
    })
}

/// A notification never holds a title, a restored name or the text.
fn assert_private(notes: &[Note]) {
    for note in notes {
        let all = format!("{} {} {}", note.tag, note.title, note.body);
        for secret in ["Lease", "Rent", "PERSON", "pays", "memo"] {
            assert!(!all.contains(secret), "{secret} in {note:?}");
        }
    }
}

/// Done when: a delivered reply or Document raises one notification
/// each, and none holds a title, a restored name or the text.
#[gpui::test]
fn deliveries_notify_without_names(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, notes) = shared_lease(cx, &fixture);
    let (_, document) = deliver(&tabs, cx, &fixture, Kind::Reply);
    assert_eq!(document, None);
    assert_eq!(notes.borrow().len(), 1);
    let (_, document) = deliver(&tabs, cx, &fixture, Kind::Document);
    assert!(document.is_some(), "landed as a Document");
    assert_eq!(notes.borrow().len(), 2);
    assert_private(&notes.borrow());
    crate::document::DocumentView::hold_scans(false);
}

/// Done when: a request for a document that needs review is refused, and
/// its notification names it by its AI label only.
#[gpui::test]
fn a_review_request_is_refused_and_notifies_by_its_ai_label(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, notes) = shared_lease(cx, &fixture);
    cx.update(|_, cx| {
        let vault = tabs.read(cx).opened_vault().unwrap();
        vault
            .update_document(&fixture.lease_doc, |d| d.set_ready(false))
            .unwrap();
    });
    let read = Call::GetDocument {
        doc_id: fixture.lease_doc.clone(),
        part: None,
    };
    let Answer::Ok(Done::NeedsReview { label, .. }) = call(&tabs, cx, read) else {
        panic!("needs review");
    };
    assert_eq!(notes.borrow().len(), 1);
    assert!(
        notes.borrow()[0].title.contains(&label),
        "{:?}",
        notes.borrow()
    );
    assert_private(&notes.borrow());
    crate::document::DocumentView::hold_scans(false);
}
