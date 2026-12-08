use crate::{
    bind_app_keys,
    document::markdown_search,
    document::search_session::ReplaceNextMarkdown,
    document::{
        CopyMarkdown, DismissImportWarning, DocumentView, ExportMarkdown, Next, OcrState, Save,
        bind_markdown_search_keys,
    },
    review,
    review::PiiApplyAll,
    ui,
    ui::style::{self, Theme},
    workspace::{self, Import, Open},
};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px};
use mdoc_import::{import, ocr};
use mdoc_store::session_store;
use std::path::PathBuf;

mod document_lifecycle;
mod import_flow;
use crate::test_support::converted;

pub(crate) fn boot(cx: &mut TestAppContext) -> (Entity<DocumentView>, &mut VisualTestContext) {
    cx.update(mdoc_editor::bind_keys);
    cx.update(ui::bind_keys);
    cx.update(gpui_pdf::bind_keys);
    cx.update(workspace::bind_app_actions);
    cx.update(markdown_search::bind_keys);
    cx.update(review::bind_keys);
    cx.update(crate::settings::bind_keys);
    // After the global ⌘↩ (Apply all), as in main, so find fields win.
    cx.update(bind_markdown_search_keys);
    let (tabs, cx) = cx.add_window_view(|window, cx| {
        let mut tabs = workspace::Workspace::empty(window, cx);
        tabs.restore(session_store::Session::default(), window, cx);
        // Start from an Untitled tab rather than Home.
        tabs.new_tab(window, cx);
        tabs
    });
    cx.run_until_parked();
    let app = cx.update(|_, cx| tabs.read(cx).active_view().unwrap());
    (app, cx)
}

/// The active document in `_app`'s window.
pub(crate) fn active_document(
    _app: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> Entity<DocumentView> {
    cx.update(|window, cx| {
        let tabs = window.root::<workspace::Workspace>().flatten().unwrap();
        tabs.read(cx).active_view().unwrap()
    })
}

/// Import the Markdown file `path` as a Vault document, as Open does.
pub(crate) fn open_document(
    app: &Entity<DocumentView>,
    path: PathBuf,
    cx: &mut VisualTestContext,
) -> Entity<DocumentView> {
    cx.update(|window, cx| {
        let tabs = window.root::<workspace::Workspace>().flatten().unwrap();
        tabs.update(cx, |tabs, cx| tabs.open_paths(vec![path], window, cx));
    });
    cx.run_until_parked();
    active_document(app, cx)
}

pub(crate) fn new_document(
    app: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> Entity<DocumentView> {
    app.update(cx, |_, cx| {
        cx.emit(workspace::TabEvent::Tabs(workspace::TabsEvent::New))
    });
    cx.run_until_parked();
    active_document(app, cx)
}

pub(crate) fn close_document(
    app: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> Entity<DocumentView> {
    let _ = app;
    cx.update(|window, cx| {
        let tabs = window.root::<workspace::Workspace>().flatten().unwrap();
        tabs.update(cx, |tabs, cx| tabs.release_active(window, cx));
    });
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Don't Save");
        cx.run_until_parked();
    }
    active_document(app, cx)
}

#[gpui::test]
fn pseudonymization_group_accept_undo_save_and_identity_reset(cx: &mut TestAppContext) {
    use mdoc_pii::{Category, Detection};
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("legal.md");
    let source = "# Contract\n\nAlice Morgan represents **Alice Morgan**. [contact](https://x.invalid/Alice_Morgan)\n";
    std::fs::write(&source_path, source).unwrap();
    let source_path = session_store::identity(&source_path);
    let (app, cx) = boot(cx);
    let app = open_document(&app, source_path.clone(), cx);
    app.update_in(cx, |app, window, cx| {
        app.pii.set_reviewing(true);
        app.pii.review_mut().ingest(source, vec![Detection { range: 12..24, category: Category::Person, score: 0.9, recognizer: mdoc_pii::Recognizer::Model }]).unwrap();
        app.review_changed(cx);
        let id = app.pii.review().variants()[0].id;
        let range=app.pii.review().variant(id).unwrap().mentions[0].clone();
        let annotation=app.pii.review().annotation_id(id,&range).unwrap();
        app.activate_annotation(annotation,window,cx);
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(app.editor.read(cx).text(), "# Contract\n\nPERSON_1 represents **PERSON_1**. [contact](https://x.invalid/Alice_Morgan)\n");
        assert_eq!(app.pii.review().remaining(), 0);
        assert!(app.session.document.vault.is_some());
        assert!(app.unsaved(cx));
        app.copy_markdown(&CopyMarkdown, window, cx);
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), app.editor.read(cx).text());
        window.focus(&app.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.editor.read(cx).text(), source);
        assert_eq!(app.pii.review().remaining(), 2);
        assert!(!app.unsaved(cx));
        let id = app.pii.review().variants()[0].id;
        let range = app.pii.review().variant(id).unwrap().mentions[0].clone();
        let annotation = app
            .pii
            .review()
            .annotation_id(id, &range)
            .unwrap();
        app.activate_annotation(annotation, window, cx);
        app.pii.review_mut().keep(id, Some(range));
        app.apply_all_pii(&PiiApplyAll, window, cx);
        assert_eq!(app.pii.review().remaining(), 0);
        assert_eq!(app.editor.read(cx).text(), "# Contract\n\nAlice Morgan represents **PERSON_1**. [contact](https://x.invalid/Alice_Morgan)\n");
        let text = app.editor.read(cx).text().to_owned();
        mdoc_store::document::export(&dir.path().join("prepared.md"), &text).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("prepared.md")).unwrap(),
            text
        );
        assert_eq!(std::fs::read_to_string(&source_path).unwrap(), source);
        app.proceed(
            Next::Import(Box::new(converted(dir.path().join("replacement.docx")))),
            window,
            cx,
        );
        assert!(app.pii.review().variants().is_empty());
    });
    let app = close_document(&app, cx);
    cx.update(|_, cx| assert!(app.read(cx).pii.review().variants().is_empty()));
}

#[gpui::test]
fn pseudonymization_keep_preserves_text_and_popup_edits_are_invalidated(cx: &mut TestAppContext) {
    use mdoc_pii::{Category, Detection};
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.editor
            .update(cx, |editor, cx| editor.set_text("Alice Alice", cx));
        app.pii.set_reviewing(true);
        app.pii
            .review_mut()
            .ingest(
                "Alice Alice",
                vec![Detection {
                    range: 0..5,
                    category: Category::Person,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }],
            )
            .unwrap();
        let id = app.pii.review().variants()[0].id;
        let range = app.pii.review().variant(id).unwrap().mentions[0].clone();
        let annotation = app.pii.review().annotation_id(id, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.pii.review_mut().keep(id, None);
        assert_eq!(app.editor.read(cx).text(), "Alice Alice");
        assert_eq!(app.pii.review().remaining(), 0);
        app.pii
            .review_mut()
            .add_manual("Alice Alice", 0..5, Category::Person)
            .unwrap();
        let range = app.pii.review().variant(id).unwrap().mentions[0].clone();
        let annotation = app.pii.review().annotation_id(id, &range).unwrap();
        app.activate_annotation(annotation, window, cx);
        app.editor.update(cx, |editor, cx| {
            let revision = editor.revision();
            editor.replace_ranges(revision, &[(0..5, "Betty".into())], cx);
        });
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.editor.read(cx).text(), "Betty Alice");
        assert_eq!(app.pii.review().remaining(), 1);
    });
}

#[gpui::test]
fn copy_markdown_refuses_loading_unavailable_and_source_only_views(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    for state in 0..3 {
        app.update_in(cx, |app, window, cx| {
            app.lifecycle.force(state == 0, state == 1, state == 2);
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("keep clipboard".into()));
            app.copy_markdown(&CopyMarkdown, window, cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("keep clipboard")
            );
            assert!(app.copy_feedback.is_none());
        });
    }
}

/// An accepted image import always shows the PDF it built, even when an
/// Original of the same path is already up: the file may have changed
/// since, and the Original must be the image OCR read.
#[gpui::test]
fn an_image_import_replaces_the_original_already_shown(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("scan.jpg");
    std::fs::write(&photo, crate::document::preview::tests::marked_photo(1)).unwrap();
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_path(photo.clone(), window, cx)
    });
    cx.run_until_parked();
    let first = cx.update(|_, cx| {
        app.read(cx)
            .preview
            .pdf()
            .cloned()
            .expect("the first Original")
    });
    // The file changed before OCR ran: the import read the new version.
    let built =
        mdoc_import::image_pdf::build(&[&crate::document::preview::tests::marked_photo(6)], 150)
            .unwrap();
    app.update_in(cx, |app, window, cx| {
        let mut imported = converted(photo.clone());
        imported.source = import::Source::new(photo.clone(), None, built.pdf);
        imported.is_pdf = true;
        imported.is_image = true;
        imported.warning = None;
        app.proceed(Next::Import(Box::new(imported)), window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let app = app.read(cx);
        let shown = app.preview.pdf().expect("the import's Original");
        assert_ne!(shown.entity_id(), first.entity_id());
        assert!(shown.read(cx).is_loaded());
        // Orientation 6 makes the page tall: the import's PDF, not the first.
        let frame = shown.read(cx).page_frames()[0];
        assert!(
            frame.height > frame.width,
            "{} x {}",
            frame.width,
            frame.height
        );
    });
}

#[gpui::test]
fn failed_replacement_preserves_loaded_preview_and_markdown(cx: &mut TestAppContext) {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/reference.pdf");
    let (app, cx) = boot(cx);
    cx.simulate_input("unsaved text");
    app.update_in(cx, |app, window, cx| app.open_path(source, window, cx));
    cx.run_until_parked();
    let old = cx.update(|_, cx| app.read(cx).preview.pdf().cloned().unwrap());
    for missing in ["missing.pdf", "missing.docx"] {
        app.update_in(cx, |app, window, cx| {
            app.open_path(PathBuf::from(missing), window, cx)
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(app.preview.pdf(), Some(&old));
            assert!(app.preview.retryable());
            assert_eq!(app.editor.read(cx).text(), "unsaved text");
        });
    }
}

#[gpui::test]
fn accepted_import_failure_clears_old_preview_and_pdf_retry_works(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.pdf");
    let reference =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/reference.pdf");
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_path(reference.clone(), window, cx)
    });
    cx.run_until_parked();
    app.update_in(cx, |app, window, cx| {
        let mut imported = converted(source.clone());
        imported.is_pdf = true;
        app.proceed(Next::Import(Box::new(imported)), window, cx);
        assert!(app.preview.pdf().is_none());
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| app.read(cx).preview.retryable()));
    std::fs::copy(reference, &source).unwrap();
    cx.dispatch_action(crate::document::preview::RetryPreview);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.preview.pdf().unwrap().read(cx).is_loaded());
        assert!(!app.preview.retryable());
    });
}

#[gpui::test]
fn close_and_newer_request_discard_pending_completions(cx: &mut TestAppContext) {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let docx = base.join("../../tests/fixtures/import/text.docx");
    let pdf = base.join("../../tests/fixtures/reference.pdf");
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_docx(docx.clone(), window, cx);
        app.close_preview(window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.preview.pdf().is_none());
        assert!(app.preview.source().is_none());
        assert!(app.preview.message().is_none());
        assert!(!app.preview.loading());
    });
    app.update_in(cx, |app, window, cx| {
        app.open_docx(docx, window, cx);
        app.open_pdf(pdf.clone(), window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(app.preview.source(), Some(&pdf));
        assert!(app.preview.pdf().unwrap().read(cx).is_loaded());
        assert!(app.preview.docx().is_none());
    });
}

#[gpui::test]
fn copy_markdown_marks_the_copy_and_preserves_source_and_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legal.md");
    let saved = "# Договор\r\n\r\n3. **Текст** [link](local.md)\r\n==Важно== <mark style='background:#ff0000'>условие</mark> <span style='color:blue'>сторона</span>\r\n\r\n```rust\r\nlet x = 1;\r\n```\r\n";
    std::fs::write(&path, saved).unwrap();
    let path = session_store::identity(&path);
    let (app, cx) = boot(cx);
    let app = open_document(&app, path.clone(), cx);
    app.update_in(cx, |app, window, cx| {
        app.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, "Unsaved edit\n", cx);
            editor.focus(window, cx);
        });
    });
    cx.dispatch_action(CopyMarkdown);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let current = format!("{saved}Unsaved edit\n");
        assert_eq!(
            cx.read_from_clipboard().unwrap().text(),
            Some(current.clone())
        );
        // Never scanned: a hand copy not known to be clean (#1209).
        assert!(crate::review::restored_clipboard::is_restored(
            &cx.read_from_clipboard().unwrap()
        ));
        assert_eq!(app.editor.read(cx).text(), current);
        assert!(app.unsaved(cx));
        assert_eq!(app.session.document.saved, saved);
        assert!(app.session.document.vault.is_some());
    });
    assert_eq!(std::fs::read_to_string(path).unwrap(), saved);
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).editor.read(cx).text(), saved);
        assert!(!app.read(cx).unsaved(cx));
    });
}

#[gpui::test]
fn opening_a_pdf_keeps_the_markdown(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.pdf");
    std::fs::write(&path, b"not a PDF").unwrap();
    let (app, cx) = boot(cx);
    cx.simulate_input("keep me");
    app.update_in(cx, |app, window, cx| app.open_path(path, window, cx));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned()),
        "keep me"
    );
}

/// Opening a photo builds its Original in memory: nothing is written
/// beside the photo, damaged or not.
#[gpui::test]
fn an_opened_image_writes_nothing_beside_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("photo.jpg");
    std::fs::write(&photo, crate::document::preview::tests::marked_photo(1)).unwrap();
    let damaged = dir.path().join("damaged.png");
    std::fs::write(&damaged, b"\x89PNG\r\n\x1a\n not an image").unwrap();
    let (app, cx) = boot(cx);
    app.update_in(cx, |app, window, cx| {
        app.open_path(photo.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let app = app.read(cx);
        assert!(!app.preview.failed(), "{:?}", app.preview.message());
        assert!(
            app.preview
                .pdf()
                .is_some_and(|pdf| pdf.read(cx).is_loaded())
        );
    });
    app.update_in(cx, |app, window, cx| {
        app.open_path(damaged.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).preview.failed()));
    let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(entries.len(), 2, "nothing written beside the photos");
}

#[gpui::test]
fn failed_replacement_preserves_the_markdown(cx: &mut TestAppContext) {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/reference.pdf");
    let (app, cx) = boot(cx);
    cx.simulate_input("unsaved text");
    app.update_in(cx, |app, window, cx| app.open_path(source, window, cx));
    cx.run_until_parked();
    for missing in ["missing.pdf", "missing.docx"] {
        app.update_in(cx, |app, window, cx| {
            app.open_path(PathBuf::from(missing), window, cx)
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(app.read(cx).editor.read(cx).text(), "unsaved text"));
    }
}

fn open_replace(
    app: &Entity<DocumentView>,
    text: &str,
    query: &str,
    with: &str,
    cx: &mut VisualTestContext,
) {
    app.update_in(cx, |app, window, cx| {
        app.editor.update(cx, |editor, cx| {
            editor.set_text(text, cx);
            editor.set_cursor(0, cx);
            editor.focus(window, cx);
        });
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-f"
    } else {
        "ctrl-h"
    });
    cx.run_until_parked();
    cx.simulate_input(query);
    app.update_in(cx, |app, window, cx| {
        window.focus(&app.markdown_replace.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_input(with);
    cx.run_until_parked();
}

fn replace_all_keys() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-alt-enter"
    }
}

#[gpui::test]
fn replace_all_skips_formatting_and_one_undo_reverts_it(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    // The chrome fallback must not override Find/Replace's explicit binding.
    cx.update(|_, cx| bind_app_keys(cx));
    let source = "hi **there**. hi there. Hi there.";
    open_replace(&app, source, "hi there", "yo", cx);
    cx.simulate_keystrokes(replace_all_keys());
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned())
    };
    assert_eq!(text(cx), "hi **there**. yo. yo.");

    // Straight from the Replace field, without returning to the document.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    cx.run_until_parked();
    assert_eq!(text(cx), source, "one undo reverts Replace all");
}

#[gpui::test]
fn replace_moves_past_the_replacement_and_skips_formatting(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    open_replace(&app, "cat **c**at cat", "cat", "cats", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned())
    };
    assert_eq!(text(cx), "cats **c**at cat", "not cat inside cats");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(text(cx), "cats **c**at cat", "formatting is passed over");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(text(cx), "cats **c**at cats");
}

#[gpui::test]
fn replace_twice_before_a_background_search_settles(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    // Past the 64 KiB background threshold.
    let text = format!("prefix cat cat\n\n{}", "padding ".repeat(10_000));
    open_replace(&app, &text, "cat", "cats", cx);
    app.update_in(cx, |app, window, cx| {
        app.replace_next_markdown(&ReplaceNextMarkdown, window, cx);
        app.replace_next_markdown(&ReplaceNextMarkdown, window, cx);
    });
    cx.run_until_parked();
    let edited = cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned());
    assert!(
        edited.starts_with("prefix cats cats\n"),
        "{}",
        &edited[..20]
    );
}

#[gpui::test]
fn replace_after_a_skip_takes_the_highlighted_match_while_a_search_runs(cx: &mut TestAppContext) {
    let (app, cx) = boot(cx);
    let text = format!("**c**at cat cat\n\n{}", "padding ".repeat(10_000));
    open_replace(&app, &text, "cat", "dog", cx);
    // An edit at the end queues a background search, left running below.
    app.update(cx, |app, cx| {
        app.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, "!", cx);
            editor.set_cursor(0, cx);
        });
    });
    assert!(cx.update(|_, cx| app.read(cx).search.running()));
    app.update_in(cx, |app, window, cx| {
        app.replace_next_markdown(&ReplaceNextMarkdown, window, cx);
        app.replace_next_markdown(&ReplaceNextMarkdown, window, cx);
        app.replace_next_markdown(&ReplaceNextMarkdown, window, cx);
    });
    cx.run_until_parked();
    let edited = cx.update(|_, cx| app.read(cx).editor.read(cx).text().to_owned());
    assert!(edited.starts_with("**c**at dog dog\n"), "{}", &edited[..20]);
}
