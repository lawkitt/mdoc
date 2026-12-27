//! Converting a source to Markdown: an import never loses the current text
//! or the source (`ImportFlow`).
use super::*;

#[gpui::test]
fn inline_ocr_skip_imports_native_content_and_keeps_page_warning(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("tests/fixtures/import/handmade-partly-scanned.pdf");
    app.update_in(cx, |app, window, cx| {
        app.start_import(source.clone(), window, cx)
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| app.read(cx).import.ocr_required().is_some()));
    assert!(!cx.has_pending_prompt());
    app.update_in(cx, |app, window, cx| app.ocr_action(true, window, cx));
    cx.run_until_parked();
    app.update_in(cx, |app, _, cx| {
        assert!(!app.import.busy());
        assert!(!app.lifecycle.prompting());
        assert!(app.editor.read(cx).text().contains("Readable page three"));
        assert!(app.session.warning.as_ref().unwrap().contains("2, 5"));
        assert_eq!(app.session.source.as_ref(), Some(&source));
    });
}

#[gpui::test]
fn inline_ocr_wait_preserves_current_edits(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("keep edits", cx));
        app.import.job_mut().complete(
            app.session.generation,
            Err(import::ImportError::NeedsOcr(
                "scan.pdf".into(),
                vec![1],
                Vec::new(),
                1,
            )),
        );
        app.resume_import(window, cx);
    });
    assert!(!cx.has_pending_prompt());
    cx.run_until_parked();
    app.update_in(cx, |app, _, cx| {
        assert_eq!(app.editor.read(cx).text(), "keep edits");
        assert!(!app.import.busy());
        assert!(!app.lifecycle.prompting());
        assert!(app.session.source.is_none());
    });
}

#[gpui::test]
fn an_export_never_overwrites_the_imported_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("disguised.md");
    std::fs::write(&source, "source bytes").unwrap();
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        let mut result = converted(source.clone());
        result.markdown.clear();
        app.proceed(Next::Import(Box::new(result)), window, cx);
    });
    cx.dispatch_action(ExportMarkdown);
    cx.run_until_parked();
    cx.simulate_new_path_selection(|_| Some(source.clone()));
    cx.run_until_parked();
    app.update(cx, |app, _| {
        assert!(
            app.error
                .as_ref()
                .unwrap()
                .contains("preserve the imported source")
        );
    });
    assert_eq!(std::fs::read_to_string(source).unwrap(), "source bytes");
}

/// #2275: a name that Export can't write is asked for again, in its folder.
#[gpui::test]
fn an_export_as_word_asks_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_app, cx) = boot(cx);
    cx.simulate_input("Lease.");
    cx.dispatch_action(ExportMarkdown);
    cx.run_until_parked();
    cx.simulate_new_path_selection(|_| Some(dir.path().join("Lease 4.docx")));
    cx.run_until_parked();
    cx.simulate_new_path_selection(|folder| Some(folder.join("Lease 4.md")));
    cx.run_until_parked();
    let written = std::fs::read_to_string(dir.path().join("Lease 4.md"));
    assert_eq!(written.unwrap(), "Lease.");
}

#[gpui::test]
fn import_failure_and_stale_completion_keep_current_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.md");
    std::fs::write(&path, "other").unwrap();
    let (app, cx) = boot(cx);
    cx.simulate_input("keep edits");
    app.update_in(cx, |app, window, cx| {
        assert!(app.import.job_mut().begin(false));
        app.import
            .job_mut()
            .complete(app.session.generation, Err(import::ImportError::Damaged));
        app.resume_import(window, cx);
        assert_eq!(app.editor.read(cx).text(), "keep edits");
        assert_eq!(app.error, Some(import::ImportError::Damaged.to_string()));
        let generation = app.session.generation;
        let mut replacement = converted(path);
        replacement.markdown = "other".into();
        app.proceed(Next::Import(Box::new(replacement)), window, cx);
        assert!(app.import.job_mut().begin(false));
        app.import
            .job_mut()
            .complete(generation, Ok(converted(dir.path().join("source.docx"))));
        app.resume_import(window, cx);
        assert_eq!(app.editor.read(cx).text(), "other");
        assert!(app.error.is_none());
        assert!(!app.import.busy());
    });
}
