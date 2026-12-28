//! The AI project in the window: what an AI app may read (only the shared
//! Project, nothing after Stop sharing or with "AI connector (preview)"
//! off), and notifications that name nothing. An AI app's calls go
//! through the handler the connector's listener runs.
use crate::workspace::tests::*;
use mdoc_mcp::wire::{self, Answer, Call, Done, Kind, Refusal, Request};

/// Two Projects in a Vault in `dir`, "Lease" (pinned) and "Estate", each
/// with one document whose name is replaced: Anna Petrova is PERSON_1 in
/// Lease. Their ids and the documents'.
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
    for (name, who, does, pinned) in [
        ("Lease", "Anna Petrova", "rents", true),
        ("Estate", "Boris Ivanov", "inherits", false),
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
                markdown: format!("{who} {does}."),
            })
            .unwrap();
        mdoc_vault::test_support::replace_all(&vault, &document.id, &[who]).unwrap();
        made.push((project.id, document.id));
    }
    vault.flush().unwrap();
    let [(lease, lease_doc), (estate, estate_doc)] = <[_; 2]>::try_from(made).unwrap();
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

/// A document in Lease that reads `text`, where a scan found `people`: its
/// id.
pub(in crate::workspace::tests) fn lease_document(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    fixture: &Fixture,
    text: &str,
    people: &[&str],
) -> String {
    let vault = vault(tabs, cx);
    let new = mdoc_vault::NewDocument {
        project: Some(fixture.lease.clone()),
        title: "Memo".into(),
        source_kind: mdoc_vault::SourceKind::Markdown,
        origin: mdoc_vault::DocumentOrigin::Ordinary,
        markdown: text.into(),
    };
    let id = vault.create_document(new).unwrap().id;
    if !people.is_empty() {
        let people: Vec<_> = people
            .iter()
            .map(|name| (*name, mdoc_pii::Category::Person))
            .collect();
        let mut open = mdoc_session::open::OpenDocument::open(&vault, &id).unwrap();
        crate::review::scan::scanned(&mut open, &people);
        open.save(&vault).unwrap();
    }
    id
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
/// prompts; only the user shares, and after Stop it is refused
/// without a prompt.
#[gpui::test]
fn nothing_is_read_until_a_project_is_shared(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    let refused = Answer::Refused(Refusal::NothingShared);
    assert_eq!(list(&tabs, cx), refused);
    assert!(
        prompt(&tabs, cx).is_some(),
        "asking with nothing shared prompts"
    );
    assert_eq!(shared(&tabs, cx), None);
    click_toolbar(cx, "ai-share");
    assert_eq!(shared(&tabs, cx), Some(fixture.lease.clone()));
    let read = list(&tabs, cx);
    assert!(matches!(read, Answer::Ok(Done::Documents { .. })));
    // The app goes on asking after Stop, which was the answer.
    tabs.update(cx, |tabs, cx| tabs.stop_sharing_with_ai(cx));
    assert_eq!(list(&tabs, cx), refused);
    assert_eq!(prompt(&tabs, cx), None);
    assert_eq!(shared(&tabs, cx), None);
    // By hand it is shared at once.
    tabs.update(cx, |tabs, cx| tabs.share_with_ai(&fixture.lease, cx));
    assert!(matches!(list(&tabs, cx), Answer::Ok(_)));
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
    // Once nothing is shared, the Project viewed since is offered first,
    // and the one chosen is shared, not the one in view.
    tabs.update(cx, |tabs, _| {
        let running = tabs.ai.connector.as_ref().unwrap();
        running.connector.stop_sharing();
    });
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

// ---- Item 9: notifications ------------------------------------------------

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

/// A notification never holds a title, a restored name or the text.
fn assert_private(notes: &[Note]) {
    for note in notes {
        let all = format!("{} {} {}", note.tag, note.title, note.body);
        for secret in ["Lease", "Rent", "PERSON", "pays", "emo", "Clara"] {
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
    open_member(&tabs, cx, &fixture.lease_doc);
    cx.deactivate_window();
    active(&tabs, cx).update_in(cx, |view, window, cx| view.show_replies(window, cx));
    let (_, document) = deliver(&tabs, cx, &fixture, Kind::Reply);
    assert_eq!(document, None);
    assert_eq!(notes.borrow().len(), 1);
    // The open document lists it at once.
    draw(cx);
    assert!(cx.debug_bounds("share-saved-reply-0").is_some());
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
    let doc_id = lease_document(&tabs, cx, &fixture, "Clara Moss rents.", &["Clara Moss"]);
    let read = Call::GetDocument { doc_id, part: None };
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

/// #2258: after Not now, the Project's menu still shares it, and the question
/// shows over Settings, where the connector is set up.
#[gpui::test]
fn a_project_is_shared_from_its_menu_after_not_now(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    tabs.update_in(cx, |tabs, window, cx| tabs.show_settings(window, cx));
    list(&tabs, cx);
    click_toolbar(cx, "ai-share-not-now");
    tabs.update(cx, |tabs, cx| {
        tabs.settings.update(cx, |panel, _| panel.open = false)
    });
    for (project, now) in [
        (&fixture.lease, Some(&fixture.lease)),
        // Another one takes its place, and Stop ends it.
        (&fixture.estate, Some(&fixture.estate)),
        (&fixture.estate, None),
    ] {
        show_page(&tabs, cx, project);
        click_toolbar(cx, "project-page-menu");
        click_toolbar(cx, "project-action-share");
        assert_eq!(shared(&tabs, cx).as_ref(), now);
    }
}

/// #2258: a request for review opens Review, also where Replies showed last.
#[gpui::test]
fn needs_review_opens_review(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _) = shared_lease(cx, &fixture);
    let doc_id = lease_document(&tabs, cx, &fixture, "Clara Moss rents.", &["Clara Moss"]);
    open_member(&tabs, cx, &doc_id);
    let view = cx.update(|_, cx| tabs.read(cx).active_view().unwrap());
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    show_page(&tabs, cx, &fixture.lease);
    call(&tabs, cx, Call::GetDocument { doc_id, part: None });
    draw(cx);
    click_toolbar(cx, "ai-badge");
    view.read_with(cx, |view, _| {
        assert!(view.inspector == crate::document::Inspector::Review)
    });
    crate::document::DocumentView::hold_scans(false);
}

/// #2258: a request for review goes with the Project it was for.
#[gpui::test]
fn sharing_another_project_drops_requests_for_the_last_one(cx: &mut TestAppContext) {
    crate::document::DocumentView::hold_scans(true);
    let fixture = fixture();
    let (tabs, cx, _) = shared_lease(cx, &fixture);
    let doc_id = lease_document(&tabs, cx, &fixture, "Clara Moss rents.", &["Clara Moss"]);
    let badge = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.debug_bounds("ai-badge").is_some()
    };
    deliver(&tabs, cx, &fixture, Kind::Reply);
    call(&tabs, cx, Call::GetDocument { doc_id, part: None });
    show_page(&tabs, cx, &fixture.estate);
    click_toolbar(cx, "project-page-menu");
    click_toolbar(cx, "project-action-share");
    assert_eq!(shared(&tabs, cx).as_ref(), Some(&fixture.estate));
    // Only the reply waits on the badge.
    assert!(badge(cx));
    click_toolbar(cx, "ai-badge");
    assert!(cx.update(|_, cx| tabs.read(cx).reply_page.is_some()));
    assert!(!badge(cx));
    crate::document::DocumentView::hold_scans(false);
}

/// #2258: one document read again and again is one line, also where the app
/// asks for its only part; the Vault keeps every read.
#[gpui::test]
fn repeated_reads_are_one_line_of_activity(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx, _) = shared_lease(cx, &fixture);
    let doc_id = fixture.lease_doc.clone();
    for part in [None, Some(1), None, Some(1)] {
        let doc_id = doc_id.clone();
        assert!(matches!(
            call(&tabs, cx, Call::GetDocument { doc_id, part }),
            Answer::Ok(_)
        ));
    }
    show_page(&tabs, cx, &fixture.lease);
    tabs.update(cx, |tabs, cx| {
        tabs.show_project_segment(
            crate::workspace::projects::project_page::Segment::Activity,
            cx,
        )
    });
    draw(cx);
    let rows = [
        "project-activity-0",
        "project-activity-1",
        "project-activity-2",
        "project-activity-3",
    ];
    let shown = rows.map(|row| cx.debug_bounds(row).is_some());
    assert_eq!(shown, [true, false, false, false]);
    let kept = vault(&tabs, cx).ai_activity(&fixture.lease).unwrap();
    assert_eq!(kept.len(), 4);
}

/// #2267: every Project can be shared from the question, however many.
#[gpui::test]
fn every_project_can_be_chosen_to_share(cx: &mut TestAppContext) {
    let fixture = fixture();
    {
        let vault = mdoc_vault::Vault::open(fixture.dir.path().join("vault"), &[3; 32]).unwrap();
        for n in 0..12 {
            let name = format!("Matter {n}");
            let new = mdoc_vault::NewProject {
                name,
                colour: None,
                pinned: false,
            };
            vault.create_project(new).unwrap();
        }
        vault.flush().unwrap();
    }
    let (tabs, cx) = boot_fixture(cx, &fixture);
    set_preview(&tabs, cx, true);
    list(&tabs, cx);
    let choices = prompt(&tabs, cx).unwrap();
    assert_eq!(choices.len(), 14);
    // By keyboard, the focused one is in sight.
    let list = cx.debug_bounds("ai-share-choices").unwrap();
    click_toolbar(cx, "ai-share-choice-0");
    for _ in 0..13 {
        cx.update(|window, cx| window.focus_next(cx));
        draw(cx);
        draw(cx);
    }
    let last = cx.debug_bounds("ai-share-choice-13").unwrap();
    assert!(last.top() >= list.top() && last.bottom() <= list.bottom());
    cx.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(2000.))),
        ..Default::default()
    });
    draw(cx);
    // The last one, past what shows at once.
    let list = cx.debug_bounds("ai-share-choices").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: list.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-2000.))),
        ..Default::default()
    });
    draw(cx);
    click_toolbar(cx, "ai-share-choice-13");
    click_toolbar(cx, "ai-share");
    assert_eq!(shared(&tabs, cx).as_ref(), choices.last());
}

/// #2267: Settings keeps the keyboard when the question over it goes away.
#[gpui::test]
fn settings_has_the_keyboard_after_not_now(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (tabs, cx) = boot_fixture(cx, &fixture);
    cx.update(|_, cx| crate::settings::bind_keys(cx));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.new_tab(window, cx);
    });
    set_preview(&tabs, cx, true);
    list(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.show_settings(window, cx));
    draw(cx);
    let not_now = cx.debug_bounds("ai-share-not-now").unwrap().center();
    cx.simulate_mouse_down(not_now, gpui::MouseButton::Left, Default::default());
    draw(cx);
    cx.simulate_mouse_up(not_now, gpui::MouseButton::Left, Default::default());
    draw(cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    draw(cx);
    cx.simulate_keystrokes("escape");
    assert!(!tabs.read_with(cx, |tabs, cx| tabs.settings.read(cx).open));
}
