//! The saved tab list (`SessionWriter`): it names documents, never their text.
use crate::workspace::tests::*;

/// A document of `markdown` in the Vault under `dir`; a tab record naming
/// it.
fn vault_tab(dir: &std::path::Path, markdown: &str) -> TabRecord {
    let vault = mdoc_vault::Vault::open(dir.join("vault"), &[3; 32]).unwrap();
    let stored = vault
        .create_document(mdoc_vault::NewDocument {
            project: None,
            title: "note".into(),
            source_kind: mdoc_vault::SourceKind::Pdf,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: markdown.into(),
        })
        .unwrap();
    let mut record = TabRecord::default();
    record.set_document(mdoc_store::document_id::DocumentId::Vault(
        mdoc_store::document_id::VaultId::parse(&stored.id).unwrap(),
    ));
    record
}

#[gpui::test]
fn snapshot_names_documents_by_id_and_never_their_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let record = vault_tab(dir.path(), "saved");
    let session = Session {
        tabs: vec![record],
        ..Session::default()
    };
    let (tabs, cx) = boot_on_vault(cx, session, &dir.path().join("vault"));
    cx.simulate_input("dirty text");
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("untitled secret");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let snapshot = tabs.read(cx).snapshot(cx);
        assert!(snapshot.tabs.iter().all(|tab| tab.attachment.is_none()));
        let serialized = serde_json::to_string(&snapshot).unwrap();
        assert!(!serialized.contains("dirty text"));
        assert!(!serialized.contains("untitled secret"));
        assert!(!serialized.contains("saved"));
    });
}

#[gpui::test]
fn source_only_manifest_restores_multiple_sources_and_missing_source_is_retryable(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("missing.csv");
    let pdf = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/reference.pdf");
    let session = Session {
        tabs: vec![pdf, csv.clone()]
            .into_iter()
            .map(|source| TabRecord {
                source_only: true,
                attachment: Some(source),
                preview_visible: true,
                ..TabRecord::default()
            })
            .collect(),
        ..Session::default()
    };
    let manifest = dir.path().join("session.json");
    session_store::save(&manifest, &session).unwrap();
    let (tabs, cx) = boot(cx, session_store::load(&manifest).unwrap());
    cx.update(|_, cx| {
        assert_eq!(tabs.read(cx).tabs.len(), 2);
        assert!(tabs.read(cx).tabs[1].view().is_none());
        assert_eq!(tabs.read(cx).snapshot(cx).tabs.len(), 2);
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.show_next_recent(window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    cx.update(|_, cx| assert!(view.read(cx).preview.retryable()));
    std::fs::write(csv, "name,count\napples,2\n").unwrap();
    cx.dispatch_action(RetryPreview);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(!view.read(cx).preview.retryable());
        assert!(!view.read(cx).unsaved(cx));
    });
}
