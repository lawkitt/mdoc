//! Documents live in the Vault: they restore by id with the session naming
//! nothing else, edits and reviews are kept through quits, failed writes and
//! other handles' writes, and with no key store nothing can be added.
use crate::workspace::tests::*;
use mdoc_store::{document_id::DocumentId, os_key::KeyError};
use mdoc_vault::{DocumentOrigin, NewDocument, SourceKind, Vault};
use std::path::Path;

fn open_vault(root: &Path) -> Vault {
    Vault::open(root.join("vault"), &[3; 32]).unwrap()
}

/// A Vault holding one Unfiled document, and a session whose tab names it.
fn vault_with_lease(root: &Path) -> (Session, String) {
    let stored = open_vault(root)
        .create_document(NewDocument {
            project: None,
            title: "Lease".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: "# Lease\n\nThe tenant pays rent.".into(),
        })
        .unwrap();
    let mut tab = TabRecord {
        caret: 7,
        ..TabRecord::default()
    };
    let id = mdoc_store::document_id::VaultId::parse(&stored.id).unwrap();
    tab.set_document(DocumentId::Vault(id));
    let session = Session {
        tabs: vec![tab],
        ..Session::default()
    };
    (session, stored.markdown)
}

fn text_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    active(tabs, cx).read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
}

#[gpui::test]
fn a_locked_key_keeps_restored_documents_waiting_until_unlock(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, markdown) = vault_with_lease(dir.path());
    let root = dir.path().to_path_buf();
    let (tabs, cx) = boot_home_with(cx, session, move |tabs, _, _| {
        tabs.stage_vault_key(Ok(open_vault(&root)))
    });
    assert_eq!(text_of(&tabs, cx), "");
    tabs.update_in(cx, |tabs, window, cx| tabs.unlock_projects(window, cx));
    draw(cx);
    let button = cx.debug_bounds("keychain-continue").unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(text_of(&tabs, cx), markdown);
    cx.update(|_, cx| assert!(tabs.read(cx).vault.vault().is_some()));
}

#[gpui::test]
fn no_key_store_leaves_documents_unavailable_and_adds_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, _) = vault_with_lease(dir.path());
    let (tabs, cx) = boot_home_with(cx, session, |tabs, window, cx| {
        tabs.vault_opened(
            crate::workspace::vault::Opening::Key(KeyError::NoKeyStore),
            window,
            cx,
        )
    });
    active(&tabs, cx).read_with(cx, |view, _| assert!(view.error.is_some()));
    let count = cx.update(|_, cx| tabs.read(cx).tabs.len());
    let note = dir.path().join("note.md");
    std::fs::write(&note, "# Note").unwrap();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted".into()));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![note], window, cx);
        tabs.paste_as_new_tab(window, cx);
    });
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(tabs.read(cx).tabs.len(), count));
}

/// Boot on the Vault in `root`, from `session`.
fn boot_on<'a>(
    cx: &'a mut TestAppContext,
    root: &Path,
    session: Session,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let root = root.to_path_buf();
    boot_home_with(cx, session, move |tabs, _, _| {
        tabs.use_vault(open_vault(&root))
    })
}

fn documents(root: &Path) -> Vec<mdoc_vault::DocumentSummary> {
    open_vault(root).documents()
}

#[gpui::test]
fn a_document_comes_back_after_a_restart_and_nothing_asks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("First line\nSecond");
    wait(cx, 1000);
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    // The session names the document by id: no title, text or path.
    let json = serde_json::to_string(&session).unwrap();
    let id = documents(dir.path())[0].id.clone();
    assert!(json.contains(&id), "{json}");
    assert!(
        !json.contains("First line") && !json.contains("Second"),
        "{json}"
    );
    assert!(!json.contains(".md"), "{json}");
    // Closing asks nothing.
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());

    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    assert_eq!(text_of(&restored, cx), "First line\nSecond");
}

#[gpui::test]
fn a_quit_right_after_an_edit_writes_it_and_asks_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, _) = vault_with_lease(dir.path());
    let (tabs, cx) = boot_on(cx, dir.path(), session);
    cx.simulate_input("Signed: ");
    tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(cx.cx.read(|cx| cx.windows().is_empty()));
    let id = documents(dir.path())[0].id.clone();
    let stored = open_vault(dir.path()).document(&id).unwrap();
    assert!(stored.markdown.contains("Signed: "), "{}", stored.markdown);
}

#[gpui::test]
fn a_review_comes_back_after_a_restart_and_its_mapping_asks_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, markdown) = vault_with_lease(dir.path());
    let (tabs, cx) = boot_on(cx, dir.path(), session);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let start = markdown.find("tenant").unwrap();
        view.pii
            .review_mut()
            .add_manual(
                &markdown,
                start..start + "tenant".len(),
                mdoc_pii::Category::Person,
            )
            .unwrap();
        view.pii.set_reviewing(true);
        view.review_changed(cx);
        view.toggle_replacements_panel(window, cx);
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
    });
    wait(cx, 1000);
    let text = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string());
    assert!(text.contains("PERSON_1"), "{text}");
    let stored = open_vault(dir.path())
        .document(&documents(dir.path())[0].id)
        .unwrap();
    assert_eq!(stored.markdown, text);
    assert!(stored.review.is_some(), "the review is saved with its text");
    // A Vault document keeps its own mapping: closing asks nothing.
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());

    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    assert_eq!(text_of(&restored, cx), text);
    active(&restored, cx).read_with(cx, |view, _| {
        assert_eq!(view.pii.review().applied().len(), 1);
        assert!(view.pii.reviewing());
    });
}

/// Open `paths` as the user would and let the imports finish.
fn open(tabs: &Entity<Workspace>, paths: Vec<std::path::PathBuf>, cx: &mut VisualTestContext) {
    tabs.update_in(cx, |tabs, window, cx| tabs.open_paths(paths, window, cx));
    cx.run_until_parked();
}

fn original(root: &Path, id: &str) -> Vec<u8> {
    use std::io::Read;
    let mut bytes = Vec::new();
    open_vault(root)
        .open_original(id)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

#[gpui::test]
fn each_opened_file_is_one_unfiled_document_with_its_original(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let fixtures =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let pdf = fixtures.join("reference.pdf");
    let docx = fixtures.join("import/text.docx");
    let note = dir.path().join("Note.md");
    std::fs::write(&note, "# Note\n\nWords.").unwrap();
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    open(&tabs, vec![pdf.clone(), docx.clone(), note.clone()], cx);
    let listed = documents(dir.path());
    assert_eq!(listed.len(), 3);
    for (path, kind) in [
        (&pdf, SourceKind::Pdf),
        (&docx, SourceKind::Word),
        (&note, SourceKind::Markdown),
    ] {
        let name = path.file_stem().unwrap().to_string_lossy();
        let summary = listed.iter().find(|d| d.title == name).unwrap();
        assert_eq!(summary.source_kind, kind, "{name}");
        assert_eq!(summary.origin, DocumentOrigin::Ordinary);
        assert!(summary.project.is_none());
        assert_eq!(
            original(dir.path(), &summary.id),
            std::fs::read(path).unwrap()
        );
    }
    // A Markdown file is its own text; the tab is the Vault document.
    let note_id = listed
        .iter()
        .find(|d| d.title == "Note")
        .unwrap()
        .id
        .clone();
    let stored = open_vault(dir.path()).document(&note_id).unwrap();
    assert_eq!(stored.markdown, "# Note\n\nWords.");
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        // The session names them by id alone.
        let json = serde_json::to_string(&tabs.snapshot(cx)).unwrap();
        assert!(
            !json.contains("reference") && !json.contains("Note"),
            "{json}"
        );
    });
}

#[gpui::test]
fn a_converted_pdf_comes_back_from_the_vault_with_its_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/reference.pdf");
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    open(&tabs, vec![pdf], cx);
    let view = active(&tabs, cx);
    let (text, copy) = view.read_with(cx, |view, cx| {
        assert!(!view.lifecycle.source_only(), "converted on its own");
        (
            view.editor.read(cx).text().to_string(),
            view.preview.source().cloned().unwrap(),
        )
    });
    assert!(!text.is_empty());
    wait(cx, 1000);
    let id = documents(dir.path())[0].id.clone();
    assert_eq!(open_vault(dir.path()).document(&id).unwrap().markdown, text);
    // The viewing copy lives outside the Vault and goes with the tab.
    assert!(copy.exists() && !copy.starts_with(dir.path().join("vault")));
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    assert!(!copy.exists());

    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    let view = active(&restored, cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.editor.read(cx).text(), text);
        assert!(view.preview.source().is_some_and(|source| source.exists()));
    });
}

#[gpui::test]
fn a_quit_right_after_typing_a_new_document_restores_it_from_session_json(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("session.json");
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    tabs.update(cx, |tabs, _| {
        tabs.session_writer.set_path(Some(manifest.clone()))
    });
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("Typed and quit");
    cx.dispatch_action(Quit);
    cx.run_until_parked();
    assert!(cx.cx.read(|cx| cx.windows().is_empty()));
    let session = session_store::load(&manifest).unwrap();
    assert_eq!(session.tabs.len(), 1, "{session:?}");
    assert!(session.tabs[0].document.is_some());
    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    assert_eq!(text_of(&restored, cx), "Typed and quit");
}

#[gpui::test]
fn a_close_whose_write_fails_keeps_the_tab_and_its_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("member.md");
    std::fs::write(&path, "original").unwrap();
    // The Vault stops at the next Document write, as a full disk would.
    let fail = Arc::new(AtomicBool::new(false));
    let root = dir.path().join("vault");
    let hook: mdoc_vault::FaultHook = {
        let fail = fail.clone();
        Arc::new(move |step| {
            if fail.load(Ordering::SeqCst) && step.kind == mdoc_vault::ObjectKind::Document {
                mdoc_vault::Fault::Crash
            } else {
                mdoc_vault::Fault::Continue
            }
        })
    };
    let (tabs, cx) = boot_home_with(cx, Session::default(), move |tabs, _, _| {
        tabs.use_vault(Vault::open_with_hook(root, &[3; 32], hook).unwrap())
    });
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path.clone()], window, cx)
    });
    cx.run_until_parked();
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    fail.store(true, Ordering::SeqCst);
    cx.simulate_input("my edit ");
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.tabs.contains(tab), "the tab stays with its edit");
        let notice = tabs.notices.message().unwrap();
        assert!(notice.starts_with("Could not save"), "{notice}");
    });
    assert!(text_of(&tabs, cx).contains("my edit"));
}

#[gpui::test]
fn a_converted_text_emptied_by_its_user_stays_empty_after_a_restart(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let docx = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/import/text.docx");
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    open(&tabs, vec![docx], cx);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        assert!(!view.editor.read(cx).text().is_empty());
        view.editor
            .update(cx, |editor, cx| editor.set_text(String::new(), cx));
    });
    wait(cx, 1000);
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    active(&restored, cx).read_with(cx, |view, cx| {
        assert!(!view.lifecycle.source_only());
        assert!(view.editor.read(cx).text().is_empty());
    });
}

/// Review of #1145 (P2-6): a converted document whose original is gone
/// still opens its saved Markdown and review.
#[gpui::test]
fn a_missing_original_leaves_the_saved_markdown_open(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let docx = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/import/text.docx");
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    open(&tabs, vec![docx], cx);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let edited = format!("{} Edited.", view.editor.read(cx).text());
        view.editor
            .update(cx, |editor, cx| editor.set_text(edited, cx));
    });
    wait(cx, 1000);
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tabs.read(cx).tabs.active(), cx));
    let root = vault(&tabs, cx).root().to_path_buf();
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    let original = root
        .join("docs")
        .join(id.unwrap().as_str())
        .join("original.enc");
    std::fs::remove_file(&original).unwrap();
    let (restored, cx) = boot_on(&mut cx.cx, dir.path(), session);
    active(&restored, cx).read_with(cx, |view, cx| {
        assert!(!view.lifecycle.unavailable(), "{:?}", view.error);
        assert!(view.editor.read(cx).text().ends_with(" Edited."));
    });
}

/// Review of #1145 (P2-7): a file open in a tab comes to the front again
/// only while its bytes are unchanged; replaced at the same path, it is
/// imported as a new document, never shown as the old import.
#[gpui::test]
fn reopening_a_replaced_file_imports_its_new_bytes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lease.md");
    std::fs::write(&path, "First version.").unwrap();
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    open(&tabs, vec![path.clone()], cx);
    let first = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_eq!(text_of(&tabs, cx), "First version.");
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    cx.run_until_parked();
    // Unchanged: its tab comes to the front, nothing is imported.
    open(&tabs, vec![path.clone()], cx);
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), first);
    let vault = vault(&tabs, cx);
    assert_eq!(vault.documents().len(), 1);
    // Replaced in another app: a new document with the new text.
    std::fs::write(&path, "Second version.").unwrap();
    open(&tabs, vec![path.clone()], cx);
    assert!(!cx.has_pending_prompt(), "new bytes are no repeat");
    let second = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_ne!(second, first);
    assert_eq!(text_of(&tabs, cx), "Second version.");
    assert_eq!(vault.documents().len(), 2);
    // The path now finds the new import.
    open(&tabs, vec![path], cx);
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), second);
    assert_eq!(vault.documents().len(), 2);
}

/// Review of #1122: a Project delete with Move to Unfiled moves an
/// unconverted member as it is: it opens from its source and converts,
/// though the move wrote it again.
#[gpui::test]
fn an_unconverted_member_moved_to_unfiled_by_a_delete_still_converts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/reference.pdf");
    let (project, id) = {
        let vault = open_vault(dir.path());
        let project = vault
            .create_project(mdoc_vault::NewProject {
                name: "Lease".into(),
                ..mdoc_vault::NewProject::default()
            })
            .unwrap();
        let new = NewDocument {
            project: Some(project.id.clone()),
            title: "reference".into(),
            source_kind: SourceKind::Pdf,
            origin: DocumentOrigin::Ordinary,
            markdown: String::new(),
        };
        let info = mdoc_vault::OriginalInfo {
            file_name: "reference.pdf".into(),
            ..mdoc_vault::OriginalInfo::default()
        };
        let source = std::fs::File::open(&pdf).unwrap();
        let document = vault.import_document(new, source, info).unwrap();
        (project.id, document.id)
    };
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    let moved = open_vault(dir.path()).document(&id).unwrap();
    assert_eq!(moved.project, None);
    assert!(moved.revision > 1, "the move wrote it");
    assert!(moved.unconverted && moved.markdown.is_empty());

    let vault_id = mdoc_store::document_id::VaultId::parse(&id).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(vault_id, window, cx)
    });
    cx.run_until_parked();
    let text = active(&tabs, cx).read_with(cx, |view, cx| {
        assert!(!view.lifecycle.source_only(), "converted from its source");
        view.editor.read(cx).text().to_string()
    });
    assert!(!text.is_empty());
    wait(cx, 1000);
    let converted = open_vault(dir.path()).document(&id).unwrap();
    assert_eq!(converted.markdown, text);
    assert!(!converted.unconverted);
}

/// A stored review that no longer fits its text does not open, and it is
/// the only record of what the document's aliases stand for: no save
/// replaces it, also once its text is edited (names-saved.md, `restore`).
#[gpui::test]
fn a_stored_review_that_did_not_open_is_not_saved_over(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova wrote.";
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        text,
        &[("Anna Petrova", mdoc_pii::Category::Person)],
    );
    wait(cx, 800);
    wait(cx, 800);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    wait(cx, 800);
    let vault = vault(&tabs, cx);
    let stored = vault.document(document.as_str()).unwrap().review;
    assert!(stored.is_some(), "its review is stored");
    // Its alias is no longer where the review says it is.
    (vault.update_document(document.as_str(), |d| d.markdown = "Someone wrote.".into())).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    cx.run_until_parked();
    wait(cx, 800);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.set_cursor(end, cx);
        });
        let handle = view.editor.focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.simulate_input(" Later.");
    wait(cx, 800);
    wait(cx, 800);
    let after = vault.document(document.as_str()).unwrap();
    assert_eq!(after.review, stored, "the review that did not open stays");
}

/// Review of #1705: a document admitted unconverted names through its
/// owner's table once it converts, so the review made on it saves.
#[gpui::test]
fn a_review_of_a_document_converted_on_open_saves(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/reference.pdf");
    let id = {
        let vault = open_vault(dir.path());
        let new = NewDocument {
            project: None,
            title: "reference".into(),
            source_kind: SourceKind::Pdf,
            origin: DocumentOrigin::Ordinary,
            markdown: String::new(),
        };
        let info = mdoc_vault::OriginalInfo {
            file_name: "reference.pdf".into(),
            ..mdoc_vault::OriginalInfo::default()
        };
        let source = std::fs::File::open(&pdf).unwrap();
        vault.import_document(new, source, info).unwrap().id
    };
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    let vault_id = mdoc_store::document_id::VaultId::parse(&id).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(vault_id, window, cx)
    });
    cx.run_until_parked();
    wait(cx, 1000);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let text = view.editor.read(cx).text().to_string();
        let start = text.find(char::is_alphabetic).expect("converted text");
        let end = start + text[start..].find(|c: char| !c.is_alphabetic()).unwrap();
        view.pii.set_reviewing(true);
        (view.pii.review_mut())
            .add_manual(&text, start..end, mdoc_pii::Category::Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    wait(cx, 1000);
    let saved = open_vault(dir.path()).document(&id).unwrap();
    assert!(!saved.unconverted);
    assert!(saved.review.is_some_and(|review| review.applied.len() == 1));
}

/// Review of #1705: a review whose names did not join its new document's
/// table names in memory; the next write joins them, and it saves.
#[gpui::test]
fn names_that_did_not_join_join_at_the_next_write(cx: &mut TestAppContext) {
    names_join_at_the_next_write(cx, false);
}

/// The same once a New alias on the replaced mention is undone: the name
/// Undo took back joins too.
#[gpui::test]
fn names_join_at_the_next_write_after_an_undone_new_alias(cx: &mut TestAppContext) {
    names_join_at_the_next_write(cx, true);
}

fn names_join_at_the_next_write(cx: &mut TestAppContext, undone: bool) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("Anna Petrova wrote.");
    wait(cx, 1000);
    let listed = documents(dir.path());
    assert_eq!(listed.len(), 1);
    let view = active(&tabs, cx);
    // As a failed first join leaves it: its names in memory.
    view.update_in(cx, |view, window, cx| {
        let memory = mdoc_pii::local_names::LocalNames::new();
        view.pii.set_door(crate::review::ReviewDoor::Memory(memory));
        view.pii.replace_review(mdoc_pii::Review::default());
        let text = view.editor.read(cx).text().to_string();
        view.pii.set_reviewing(true);
        (view.pii.review_mut())
            .add_manual(&text, 0..12, mdoc_pii::Category::Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
        if undone {
            let replaced = view.pii.review().applied()[0].id;
            view.assign_mention(replaced, None, cx).unwrap();
            view.editor
                .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx));
        }
    });
    cx.run_until_parked();
    wait(cx, 1000);
    let saved = open_vault(dir.path()).document(&listed[0].id).unwrap();
    assert!(saved.review.is_some_and(|review| review.applied.len() == 1));
    view.read_with(cx, |view, _| assert!(view.pii.vault_names().is_some()));
}

fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

/// #1706: a tab's write names the place its review opened in, checked
/// under the Vault's lock. Another handle moved the document into a
/// Project meanwhile: the write is refused with a notice, the tab keeps
/// its edit, and the moved document is as the other handle left it.
#[gpui::test]
fn a_write_after_another_handle_moved_its_document_is_refused(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    settle(cx);
    let view = active(&tabs, cx);
    let id = view.read_with(cx, |view, _| match view.session.document.id() {
        Some(DocumentId::Vault(id)) => id.as_str().to_string(),
        other => panic!("not in the Vault: {other:?}"),
    });
    let root = vault(&tabs, cx).root().to_path_buf();
    let other = Vault::open(&root, &[3; 32]).unwrap();
    let brief = (other
        .create_project(mdoc_vault::NewProject::default())
        .unwrap())
    .id;
    other
        .move_document(&id, Some(&brief), &[])
        .unwrap()
        .done()
        .unwrap();
    let before = other.document(&id).unwrap();

    cx.simulate_input("my edit ");
    settle(cx);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let notice = tabs.notices.message().unwrap();
        assert!(notice.starts_with("Could not save"), "{notice}");
        assert!(notice.contains("moved the document"), "{notice}");
        assert!(tabs.tabs.unsaved.contains(&tab), "its edit is in no file");
    });
    assert!(text_of(&tabs, cx).contains("my edit"));
    let after = other.document(&id).unwrap();
    assert_eq!(
        (after.revision, &after.markdown),
        (before.revision, &before.markdown)
    );
    assert_eq!(after.project.as_deref(), Some(brief.as_str()));
}

/// Another handle's write of the document in the same place leaves an
/// older tab's autosave refused (#1732): the tab stays unsaved, and the
/// newer Markdown and review stay as written.
#[gpui::test]
fn an_older_tab_never_writes_over_a_newer_save(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    settle(cx);
    let view = active(&tabs, cx);
    let id = view.read_with(cx, |view, _| match view.session.document.id() {
        Some(DocumentId::Vault(id)) => id.as_str().to_string(),
        other => panic!("not in the Vault: {other:?}"),
    });
    let root = vault(&tabs, cx).root().to_path_buf();
    let other = Vault::open(&root, &[3; 32]).unwrap();
    let opened = other.document(&id).unwrap();
    let newer = other
        .update_document_at(&id, opened.project.as_deref(), opened.revision, |d| {
            d.markdown = "Their newer text.".into();
            d.review = None;
        })
        .unwrap();

    cx.simulate_input("my edit ");
    settle(cx);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let notice = tabs.notices.message().unwrap();
        assert!(notice.starts_with("Could not save"), "{notice}");
        assert!(notice.contains("changed the document"), "{notice}");
        assert!(tabs.tabs.unsaved.contains(&tab), "its edit is in no file");
    });
    assert!(text_of(&tabs, cx).contains("my edit"));
    let after = other.document(&id).unwrap();
    assert_eq!(
        (
            after.revision,
            after.markdown.as_str(),
            after.review.is_none()
        ),
        (newer.revision, "Their newer text.", true)
    );
}

/// Two tabs of one document, one showing other text, as a create that
/// binds its tab after the sidebar opened its row leaves them: a save
/// from one never hands the other its revision, so the other's next
/// autosave is refused, not written over the first's (#1732).
#[gpui::test]
fn a_save_never_gives_its_revision_to_a_tab_with_other_text(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, _) = vault_with_lease(dir.path());
    let root = dir.path().to_path_buf();
    let (tabs, cx) = boot_home_with(cx, session, move |tabs, _, _| {
        tabs.use_vault(open_vault(&root))
    });
    settle(cx);
    let lease = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let (id, opened) =
        active(&tabs, cx).read_with(cx, |view, _| match view.session.document.id() {
            Some(DocumentId::Vault(id)) => (id, view.session.document.revision),
            other => panic!("not in the Vault: {other:?}"),
        });
    // The late tab: its own older text, bound to the Lease as it opened.
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    cx.simulate_input("Older text.");
    settle(cx);
    let late = cx.update(|_, cx| tabs.read(cx).tabs.active());
    active(&tabs, cx).update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_string();
        view.session.document = mdoc_store::document::Document::in_vault(id.clone(), text, opened);
    });

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(lease, window, cx));
    settle(cx);
    cx.simulate_input("newer ");
    settle(cx);
    let written = vault(&tabs, cx).document(id.as_str()).unwrap();
    assert!(written.markdown.contains("newer "), "{}", written.markdown);

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(late, window, cx));
    settle(cx);
    cx.simulate_input(" stale");
    settle(cx);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let notice = tabs.notices.message().unwrap();
        assert!(notice.contains("changed the document"), "{notice}");
        assert!(tabs.tabs.unsaved.contains(&late), "its edit is in no file");
    });
    let after = vault(&tabs, cx).document(id.as_str()).unwrap();
    assert_eq!(
        (after.revision, after.markdown.as_str()),
        (written.revision, written.markdown.as_str())
    );
}

/// A reopen that renders a rename saves as an edit does, from the revision
/// it loaded: another handle's save between the reopen and its autosave
/// refuses that autosave, the tab stays unsaved and the newer text stays
/// (#1732).
#[gpui::test]
fn a_reopen_never_writes_its_render_over_a_newer_save(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    settle(cx);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();

    let root = vault(&tabs, cx).root().to_path_buf();
    let other = Vault::open(&root, &[3; 32]).unwrap();
    let owner = mdoc_vault::Owner::Document(id.as_str().to_string());
    let door = other.names_of(id.as_str(), &owner).unwrap();
    let person = (door.names().into_iter())
        .find(|name| name.alias == "PERSON_1")
        .unwrap();
    door.rename(&person.id, "CLIENT").unwrap();

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(id.clone(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(text_of(&tabs, cx), "CLIENT met ORG_1.");
    let opened = other.document(id.as_str()).unwrap();
    let newer = other
        .update_document_at(
            id.as_str(),
            opened.project.as_deref(),
            opened.revision,
            |d| d.markdown = "Their newer text.".into(),
        )
        .unwrap();
    settle(cx);

    let reopened = cx.update(|_, cx| tabs.read(cx).tabs.active());
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let notice = tabs.notices.message().unwrap();
        assert!(notice.contains("changed the document"), "{notice}");
        assert!(
            tabs.tabs.unsaved.contains(&reopened),
            "its render is in no file"
        );
    });
    let after = other.document(id.as_str()).unwrap();
    assert_eq!(
        (after.revision, after.markdown.as_str()),
        (newer.revision, "Their newer text.")
    );
}

#[gpui::test]
fn a_new_document_is_created_by_its_first_keystroke_and_saves_itself(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on(cx, dir.path(), Session::default());
    cx.dispatch_action(New);
    cx.run_until_parked();
    wait(cx, 1000);
    assert!(
        documents(dir.path()).is_empty(),
        "an empty tab is no document"
    );
    cx.simulate_input("Lease notes");
    // Nothing is written while typing goes on.
    wait(cx, 300);
    assert!(documents(dir.path()).is_empty());
    wait(cx, 700);
    let listed = documents(dir.path());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, "Lease notes");
    assert_eq!(listed[0].origin, DocumentOrigin::New);
    assert_eq!(listed[0].source_kind, SourceKind::Text);
    assert!(listed[0].project.is_none(), "Unfiled");
    // Later typing saves into the same document, and its title follows.
    cx.simulate_input(" for May");
    wait(cx, 700);
    let listed = documents(dir.path());
    assert_eq!(listed.len(), 1);
    let stored = open_vault(dir.path()).document(&listed[0].id).unwrap();
    assert_eq!(stored.markdown, "Lease notes for May");
    assert_eq!(stored.title, "Lease notes for May");
    active(&tabs, cx).read_with(cx, |view, cx| {
        assert_eq!(view.session.display_name(), "Lease notes for May");
        assert!(!view.unsaved(cx));
        assert!(!view.window_title().contains('•'));
    });
}

#[gpui::test]
fn a_declined_dialog_offers_try_again_and_keeps_documents_waiting(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (session, markdown) = vault_with_lease(dir.path());
    let (tabs, cx) = boot_home_with(cx, session, |tabs, _, _| {
        tabs.stage_vault_key(Err(KeyError::KeyDenied))
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.unlock_projects(window, cx));
    draw(cx);
    let button = cx.debug_bounds("keychain-continue").unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let (line, action) = tabs.read(cx).vault_banner().unwrap();
        assert!(line.contains("Keychain"), "{line}");
        assert_eq!(action, Some("Try again…"));
    });
    let root = dir.path().to_path_buf();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.test_only.staged_vault = Some(Ok(open_vault(&root)));
        tabs.unlock_projects(window, cx);
    });
    draw(cx);
    let button = cx.debug_bounds("keychain-continue").unwrap();
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(text_of(&tabs, cx), markdown);
}

/// #1731's review, finding 6: an Unfiled document renders its review as
/// its table shows its names now when it opens, as a Project's member does.
/// Renamed through another handle while it was closed, it reopens showing
/// the new alias and saves the text it shows.
#[gpui::test]
fn an_unfiled_document_reopens_with_a_name_renamed_elsewhere(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    settle(cx);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    assert_eq!(text_of(&tabs, cx), "PERSON_1 met ORG_1.");
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();

    let root = vault(&tabs, cx).root().to_path_buf();
    let other = Vault::open(&root, &[3; 32]).unwrap();
    let owner = mdoc_vault::Owner::Document(id.as_str().to_string());
    let door = other.names_of(id.as_str(), &owner).unwrap();
    let person = (door.names().into_iter())
        .find(|name| name.alias == "PERSON_1")
        .unwrap();
    door.rename(&person.id, "CLIENT").unwrap();

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(id.clone(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(text_of(&tabs, cx), "CLIENT met ORG_1.");
    settle(cx);
    assert_eq!(
        other.document(id.as_str()).unwrap().markdown,
        "CLIENT met ORG_1."
    );
}
