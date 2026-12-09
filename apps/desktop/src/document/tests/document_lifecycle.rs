//! Loading, saving and closing a document (`DocumentLifecycle`).
use super::*;

#[gpui::test]
fn closing_an_edited_tab_asks_nothing_and_keeps_its_text(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    cx.simulate_input("keep me");
    let _ = close_document(&app, cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    cx.update(|window, _| assert!(!window.has_active_prompt()));
    let next = active_document(&app, cx);
    assert_ne!(next, app);
    let vault = cx.update(|window, cx| {
        let workspace = window.root::<workspace::Workspace>().flatten().unwrap();
        workspace.read(cx).opened_vault().unwrap()
    });
    let documents = vault.documents();
    assert_eq!(documents.len(), 1);
    assert_eq!(
        vault.document(&documents[0].id).unwrap().markdown,
        "keep me"
    );
}

#[gpui::test]
fn opening_and_saving_preserves_markdown_bytes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.md");
    let source = "\u{feff}# Title\r\n\r\nWords $$x + y$$ more words.\r\n\tIndented\r\n";
    std::fs::write(&path, source).unwrap();
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_path(path.clone(), window, cx)
    });
    assert!(!cx.update(|_, cx| app.read(cx).unsaved(cx)));
    cx.dispatch_action(Save);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
}

#[gpui::test]
fn failed_open_preserves_current_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_path(dir.path().join("missing.md"), window, cx)
    });
    cx.run_until_parked();
    // Nothing to import: no tab opens, and the notice names the file.
    assert_eq!(active_document(&app, cx), app);
    cx.update(|window, cx| {
        let tabs = window.root::<workspace::Workspace>().flatten().unwrap();
        let notice = tabs.read(cx).notice_text().unwrap();
        assert!(notice.contains("missing.md"), "{notice}");
    });
}
