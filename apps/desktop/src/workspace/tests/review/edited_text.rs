//! An edit's new text is scanned: once typing pauses, the paragraphs
//! edited since they were scanned are scanned as a fresh document is
//! (`review::edit_scan`). A new name typed into a document never leaves as
//! typed: with no alias yet, left mid-edit and reopened, or moved since.
use crate::review::{CopyForAi, TEST_SCAN, refusal::Step};
use crate::settings::Status;
use crate::workspace::tests::*;
use mdoc_pii::{Category::Person, Detection, Recognizer};

/// Pending autosaves, and the Project writes they start, land.
fn written(cx: &mut VisualTestContext) {
    wait(cx, 800);
    wait(cx, 800);
}

/// The edit scan's pause, its scan and the write after it.
fn paused(cx: &mut VisualTestContext) {
    wait(cx, 1600);
    written(cx);
}

/// What the name finder finds in edited text here: Clara Moss.
fn clara(text: &str) -> Vec<Detection> {
    text.match_indices("Clara Moss")
        .map(|(start, name)| Detection {
            range: start..start + name.len(),
            category: Person,
            score: 0.9,
            recognizer: Recognizer::Model,
        })
        .collect()
}

/// Types `typed` at the end of tab `id`'s text.
fn type_at_end(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64, typed: &str) {
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(id, window, cx));
    let view = active(tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let end = view.editor.read(cx).text().len();
        view.editor
            .update(cx, |editor, cx| editor.set_cursor(end, cx));
        window.focus(&view.editor.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_input(typed);
}

/// Copy for AI in the editor; what the clipboard holds after, and the
/// refusal's reason if nothing was copied.
fn copy(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> (String, Option<String>) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    view.update_in(cx, |view, window, cx| {
        view.copy_refusal = None;
        view.copy_for_ai(&CopyForAi, window, cx)
    });
    paused(cx);
    let clipboard = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    let why = view.read_with(cx, |view, _| {
        (view.copy_refusal.as_ref()).map(|why| why.reason())
    });
    (clipboard, why)
}

/// A document with no alias, scanned with nothing found, then given a new
/// name: its Copy for AI, checked though the shelf lists no row for it,
/// refuses until the name is replaced.
#[gpui::test]
fn a_typed_name_in_a_document_with_no_alias_does_not_leave(cx: &mut TestAppContext) {
    *TEST_SCAN.lock().unwrap() = Some(clara);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "note.md",
        "The lease ends in May.",
        &[],
    );
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| view.scan_finding(Vec::new(), cx));
    written(cx);
    type_at_end(&tabs, cx, id, " Clara Moss agreed.");
    let (copied, why) = copy(&view, cx);
    assert_eq!(copied, "before");
    assert!(why.is_some());
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    written(cx);
    let (copied, why) = copy(&view, cx);
    assert_eq!(why, None);
    assert!(
        copied.ends_with("The lease ends in May. PERSON_1 agreed."),
        "{copied}"
    );
}

/// Close tab `id` before its pause ends, as quitting mid-edit would, and
/// open its document again: the new tab's id.
fn reopen_mid_edit(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> u64 {
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    written(cx);
    let stored = vault(tabs, cx).document(document.as_str()).unwrap();
    assert!(!stored.scanned, "saved mid-edit: not all of it scanned");
    assert!(stored.ready_fingerprint.is_none());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    cx.run_until_parked();
    cx.update(|_, cx| tabs.read(cx).tabs.active())
}

/// Q2 (b) of item 44: a document left mid-edit is saved unscanned and
/// reopens owing a scan of all its text, which the pause runs; its typed
/// name is proposed then, and scanned comes back once it is replaced.
#[gpui::test]
fn a_document_left_mid_edit_reopens_owing_a_scan(cx: &mut TestAppContext) {
    *TEST_SCAN.lock().unwrap() = Some(clara);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed the lease.",
        &[("Anna Petrova", Person)],
    );
    written(cx);
    type_at_end(&tabs, cx, id, " Clara Moss agreed.");
    wait(cx, 1000);
    let id = reopen_mid_edit(&tabs, cx, id);
    let view = active(&tabs, cx);
    assert!(view.read_with(cx, |view, _| view.pii.review().edits_unscanned()));
    let (copied, why) = copy(&view, cx);
    assert_eq!(copied, "before");
    assert!(why.is_some());
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    assert!(
        vault(&tabs, cx)
            .document(document.as_str())
            .unwrap()
            .scanned
    );
    let (copied, why) = copy(&view, cx);
    assert_eq!(why, None);
    assert!(!copied.contains("Clara"), "{copied}");
}

/// A Project member saved mid-edit and then moved, which clears its review
/// but keeps its aliases, still owes the scan of all its text when it
/// opens: its typed name never leaves as typed.
#[gpui::test]
fn a_document_moved_after_a_save_mid_edit_owes_a_scan(cx: &mut TestAppContext) {
    *TEST_SCAN.lock().unwrap() = Some(clara);
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed the lease.",
        &[("Anna Petrova", Person)],
    );
    new_project(&tabs, cx, id);
    written(cx);
    type_at_end(&tabs, cx, id, " Clara Moss agreed.");
    wait(cx, 1000);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    written(cx);
    vault(&tabs, cx)
        .move_document(document.as_str(), None, &[])
        .unwrap()
        .done()
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let (copied, why) = copy(&view, cx);
    assert_eq!(copied, "before");
    assert!(why.is_some());
}

/// An edit no model can scan refuses its Copy for AI with a step that
/// works, Find names, which offers the model; while a scan runs, the
/// refusal only asks to wait (#2128).
#[gpui::test]
fn an_owed_scan_without_a_model_offers_find_names(cx: &mut TestAppContext) {
    if !mdoc_detect::SUPPORTED {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed the lease.",
        &[("Anna Petrova", Person)],
    );
    written(cx);
    let view = active(&tabs, cx);
    let step = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.copy_refusal.as_ref().unwrap().step)
    };
    DocumentView::edit_scans_need_a_model();
    type_at_end(&tabs, cx, id, " Clara Moss agreed.");
    paused(cx);
    assert_eq!(copy(&view, cx).0, "before");
    assert_eq!(step(cx), Some(Step::FindNames));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.run_tab_step(id, Step::FindNames, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("pii-setup-card").is_some());

    // Find names just after an edit stops the search for its known names.
    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Later.", cx);
        });
    });
    view.update(cx, |view, cx| view.start_pii_scan(cx));
    assert_eq!(copy(&view, cx).0, "before");
    assert_eq!(step(cx), Some(Step::FindNames));

    // The model is there now, and Find names runs.
    let panel = view.read_with(cx, |view, _| view.model_panel.clone());
    panel.update(cx, |panel, _| {
        panel.statuses.fill(Status::Ready);
        panel.pending.fill(Default::default());
    });
    DocumentView::hold_scans(true);
    view.update(cx, |view, cx| view.start_pii_scan(cx));
    assert_eq!(copy(&view, cx).0, "before");
    assert_eq!(step(cx), None);
    DocumentView::hold_scans(false);
}
