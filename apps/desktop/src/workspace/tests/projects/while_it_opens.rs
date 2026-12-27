//! A document moves while its tab reads it: what lands is the document as it
//! is now, and what is typed next is saved. A move asked for then is refused
//! by its menu; Undo Move and one that waited are not. (That a move by another
//! handle is still refused:
//! `a_write_after_another_handle_moved_its_document_is_refused`.)
use super::*;
use mdoc_store::document_id::VaultId;
use mdoc_vault::ProjectDocuments::{self, Delete, MoveToUnfiled};

/// A window with a document that was moved from the Project "Petrova" to
/// another, with the Undo on offer. Its tab opens, and the document is read,
/// but the read has not reached the window yet.
fn being_read<'a>(
    cx: &'a mut TestAppContext,
    root: &std::path::Path,
) -> (Entity<Workspace>, &'a mut VisualTestContext, VaultId) {
    let vault = mdoc_vault::Vault::open(root, &[3; 32]).unwrap();
    let (_, document) = saved_project(&vault);
    let other = vault.create_project(mdoc_vault::NewProject::default());
    let other = other.unwrap().id;
    drop(vault);
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root);
    let id = VaultId::parse(&document).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.move_document(id.clone(), Some(other), window, cx)
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(id.clone(), window, cx)
    });
    while cx.dispatcher.tick(true) {}
    let view = active(&tabs, cx);
    assert!(view.read_with(cx, |view, _| view.lifecycle.loading()));
    (tabs, cx, id)
}

fn delete_its_project(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &VaultId,
    documents: ProjectDocuments,
) {
    let project = vault(tabs, cx).document(id.as_str()).unwrap().project;
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.forget_project(&project.unwrap(), documents, vec![id.clone()], window, cx)
    });
}

/// The read lands: the tab has the document in the Project `place`, as the
/// Vault does, and what is typed is in the Vault once the tab is closed.
fn lands_in(
    place: Option<&str>,
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &VaultId,
) {
    cx.run_until_parked();
    let vault = vault(tabs, cx);
    let project = vault.document(id.as_str()).unwrap().project;
    let name = (project.as_ref()).map(|id| vault.project(id).unwrap().name);
    assert_eq!(name.as_deref(), place);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_eq!(project_of_tab(tabs, cx, tab), project);
    cx.simulate_input("Typed ");
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    settle(cx);
    cx.update(|_, cx| assert!(!tabs.read(cx).tabs.contains(tab), "it closes"));
    let stored = vault.document(id.as_str()).unwrap();
    assert!(stored.markdown.contains("Typed "), "{}", stored.markdown);
}

#[gpui::test]
fn text_typed_after_its_project_went_while_it_opened_is_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    delete_its_project(&tabs, cx, &id, MoveToUnfiled);
    lands_in(None, &tabs, cx, &id);
}

#[gpui::test]
fn a_move_undone_while_the_document_opens_is_undone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    lands_in(Some("Petrova"), &tabs, cx, &id);
}

/// Several changes while it opens end in the last.
#[gpui::test]
fn a_document_that_moves_twice_while_it_opens_is_where_it_went(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    tabs.update_in(cx, |tabs, window, cx| tabs.undo_move(window, cx));
    delete_its_project(&tabs, cx, &id, MoveToUnfiled);
    lands_in(None, &tabs, cx, &id);
}

#[gpui::test]
fn a_document_deleted_with_its_project_while_it_opens_stays_gone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    delete_its_project(&tabs, cx, &id, Delete);
    settle(cx);
    assert!(vault(&tabs, cx).document(id.as_str()).is_err());
    let id = mdoc_store::document_id::DocumentId::Vault(id);
    cx.update(|_, cx| assert_eq!(tabs.read(cx).find_document(&id, None, cx), None));
}

/// Where it can't be read as it is now, the older one doesn't show: Retry
/// reads it.
#[gpui::test]
fn a_document_that_moved_and_cannot_be_read_is_tried_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    delete_its_project(&tabs, cx, &id, MoveToUnfiled);
    let record = (dir.path().join("docs").join(id.as_str())).join("doc.enc");
    let away = record.with_extension("away");
    std::fs::rename(&record, &away).unwrap();
    cx.run_until_parked();
    let view = active(&tabs, cx);
    view.read_with(cx, |view, _| {
        assert!(view.lifecycle.unavailable());
        assert!(view.error.is_some());
    });
    std::fs::rename(&away, &record).unwrap();
    cx.dispatch_action(RetryDocument);
    lands_in(None, &tabs, cx, &id);
}

/// Copy for AI waits for the look for names; a change from elsewhere that
/// answers it first doesn't leave the copy waiting.
#[gpui::test]
fn a_copy_that_waits_for_names_goes_on_after_a_change_from_elsewhere(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, id) = being_read(cx, dir.path());
    let view = active(&tabs, cx);
    while view.read_with(cx, |view, _| view.lifecycle.loading()) {
        assert!(cx.executor().tick());
    }
    assert!(view.read_with(cx, |view, _| view.pii.finding_names()));
    view.update_in(cx, |view, window, cx| {
        view.copy_for_ai(&crate::review::CopyForAi, window, cx)
    });
    assert!(cx.read_from_clipboard().is_none(), "it waits");
    let elsewhere = vault(&tabs, cx).file_document(id.as_str(), None, None);
    elsewhere.unwrap();
    view.update(cx, |view, cx| view.follow(cx)).unwrap();
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert!(copied.is_some_and(|text| text.contains("met Bob")));
}
