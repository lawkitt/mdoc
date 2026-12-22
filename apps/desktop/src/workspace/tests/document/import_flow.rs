//! Conversions seen from the window (`ImportFlow`): an import never lands
//! on another tab's text or overwrites edits, and a locked file's password
//! and unlocked content stay in memory, never in the session or its folder.
use crate::workspace::tests::*;

#[gpui::test]
fn conversion_stays_in_source_tab_and_ready_ocr_requires_consent(cx: &mut TestAppContext) {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/import/handmade-partly-scanned.pdf");
    let original = std::fs::read(&source).unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(source.clone(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let pdf = cx.update(|_, cx| view.read(cx).preview.pdf().cloned().unwrap());
    view.update(cx, |view, _| {
        view.ocr_state = OcrState::Ready(ocr::Installed {
            config: mdoc_store::settings::OcrConfig::default(),
            models: "must-not-load".into(),
            pdfium: "must-not-load".into(),
            onnx: "must-not-load".into(),
        })
    });
    cx.dispatch_action(Import);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).import.ocr_required(), Some(&[2, 5][..]));
        assert!(view.read(cx).lifecycle.source_only());
        assert!(matches!(view.read(cx).ocr_state, OcrState::Ready(_)));
    });
    view.update_in(cx, |view, window, cx| view.ocr_action(true, window, cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(!view.lifecycle.source_only());
        assert!(view.editor.read(cx).text().contains("Readable page three"));
        assert!(view.session.warning.as_ref().unwrap().contains("2, 5"));
        assert_eq!(view.preview.pdf(), Some(&pdf));
        assert_eq!(tabs.read(cx).tabs.len(), 1);
        // The conversion is its Vault document's text: the tab names it.
        let snapshot = tabs.read(cx).snapshot(cx);
        assert!(
            snapshot.tabs[0].document.is_some() && snapshot.tabs[0].attachment.is_none(),
            "the tab names its document, never the scan"
        );
    });
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(source.clone(), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(active(&tabs, cx), view);
    cx.simulate_input("preserve edits");
    let text = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned());
    cx.dispatch_action(Import);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).editor.read(cx).text(), text));
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn background_import_finishes_in_its_own_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.csv");
    std::fs::write(&source, "name,value\nalpha,42\n").unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_input("keep original");
    cx.run_until_parked();
    let original = active(&tabs, cx);
    let id = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(source, window, cx);
    });
    cx.run_until_parked();
    let imported = active(&tabs, cx);
    imported.update_in(cx, |view, window, cx| view.import(&Import, window, cx));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.activate(id, window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(tabs.read(cx).tabs.active(), id);
        assert_eq!(original.read(cx).editor.read(cx).text(), "keep original");
        let imported = tabs.read(cx).tabs[1].view().unwrap().read(cx);
        assert!(imported.editor.read(cx).text().contains("alpha"));
    });
}

/// A locked DOCX unlocked in a tab keeps its unlock as long as the tab
/// (#1024 decision 6): the tab holds the unlocked bytes, not the password;
/// reloading the Original and the Show hidden text redraw render those
/// bytes in memory, never the file, and never ask again; the saved session
/// holds neither the password nor the unlocked document, so the tab it
/// restores opens its Markdown with no unlock and its Original asks for the
/// password, then again after a wrong one, and the right one unlocks the
/// tab; closing the tab drops the unlock. Nothing unlocked is written
/// beside the file.
#[gpui::test]
fn a_tab_keeps_its_unlock_in_memory_until_it_closes(cx: &mut TestAppContext) {
    const PASSWORD: &str = "fictional-pass";
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("documents");
    std::fs::create_dir(&folder).unwrap();
    let source = folder.join("Locked comments.docx");
    // Comments and one hidden passage, so the Original has both toggles.
    let plain = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/docx-preview/comments.docx"),
    )
    .unwrap();
    let locked = craft_offcrypto::encrypt_with_spin_count(&plain, PASSWORD, 1000).unwrap();
    std::fs::write(&source, &locked).unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1100.), px(760.)));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(source.clone(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    if cx.update(|_, cx| view.read(cx).import.password_prompt().is_none()) {
        cx.dispatch_action(Import);
        cx.run_until_parked();
    }
    draw(cx);
    let field = cx.update(|_, cx| view.read(cx).password_field.clone());
    field.update_in(cx, |field, window, cx| {
        field.set_value(PASSWORD.into(), cx);
        field.move_to_end(cx);
        window.focus(&field.focus_handle(cx), cx);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let held = cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(!view.lifecycle.source_only());
        let unlock = view.import.unlock().expect("the tab keeps its unlock");
        assert!(unlock.password().is_none(), "never the password");
        let unlocked = unlock.current_source().expect("the unlocked bytes");
        assert_eq!(unlocked.bytes(), plain.as_slice());
        unlocked.bytes().as_ptr() as usize
    });

    // The file now holds garbage of the same size and time: a preview that
    // read it would call it damaged, so a rendering shows it read the
    // tab's bytes.
    let modified = std::fs::metadata(&source).unwrap().modified().unwrap();
    let length = std::fs::metadata(&source).unwrap().len() as usize;
    std::fs::write(&source, vec![b'x'; length]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    // Reloading the Original renders the tab's bytes and never asks.
    let shown = |view: &Entity<DocumentView>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert_eq!(view.import.password_prompt(), None);
            assert_eq!(view.preview.password(), None);
            assert!(!view.preview.failed(), "{:?}", view.preview.message());
            assert!(view.preview.pdf().unwrap().read(cx).is_loaded());
            view.preview.docx().unwrap().options.show_hidden_text
        })
    };
    for _ in 0..2 {
        tabs.update_in(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.toggle_preview(window, cx);
                if !view.preview.visible() {
                    view.toggle_preview(window, cx);
                }
            })
        });
        cx.run_until_parked();
        draw(cx);
        assert!(!shown(&view, cx));
        cx.update(|_, cx| {
            let view = view.read(cx);
            let job = view
                .unlocked_source(view.preview.source().unwrap())
                .expect("the preview's job takes the tab's bytes");
            assert_eq!(job.bytes().as_ptr() as usize, held);
        });
    }
    // Show hidden text draws the tab's bytes again, with the text shown.
    let pdf = cx.update(|_, cx| view.read(cx).preview.pdf().unwrap().clone());
    let action = cx.update(|_, cx| pdf.read(cx).header_toggles()[1].action.clone());
    cx.update(|window, cx| action(window, cx));
    for _ in 0..3 {
        cx.run_until_parked();
        draw(cx);
    }
    assert!(shown(&view, cx), "drawn again with the hidden text");

    // Saved, the Markdown is the user's; the session saves nothing unlocked.
    // The conversion saves itself into the Vault.
    wait(cx, 1000);
    let root = cx.update(|_, cx| tabs.read(cx).opened_vault().unwrap().root().to_path_buf());
    let session_path = dir.path().join("session.json");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.session_writer.set_path(Some(session_path.clone()));
        tabs.checkpoint(window, cx);
    });
    cx.run_until_parked();
    let saved = std::fs::read(&session_path).unwrap();
    let text = String::from_utf8_lossy(&saved);
    assert!(!text.contains("Locked comments"), "{text}");
    assert!(!text.contains(PASSWORD), "{text}");
    assert!(!text.contains("quoted paragraph"), "{text}");

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.close_tab(tabs.tabs.active(), window, cx)
    });
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Don't Save");
        cx.run_until_parked();
    }
    cx.update(|_, cx| {
        assert!(view.read(cx).import.unlock().is_none(), "closing drops it");
    });
    let left: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [source.file_name().unwrap()]);

    // Reopened, the tab has its Markdown and no unlock; the file is locked
    // again, as it was.
    std::fs::write(&source, &locked).unwrap();
    // The session as it was saved before the tab closed.
    let kept = dir.path().join("kept-session.json");
    std::fs::write(&kept, &saved).unwrap();
    let restored = session_store::load(&kept).unwrap();
    assert_eq!(restored.tabs.len(), 1);
    assert!(restored.tabs[0].document.is_some());
    let (tabs, cx) = boot_on_vault(cx, restored, &root);
    cx.simulate_resize(size(px(1100.), px(760.)));
    cx.run_until_parked();
    draw(cx);
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(view.editor.read(cx).text().contains("quoted paragraph"));
        assert!(view.import.unlock().is_none());
        // The Original asks again.
        assert_eq!(
            view.preview.password(),
            Some(crate::document::preview::OriginalPassword::Asking)
        );
        assert!(view.preview.pdf().is_none());
    });
    let field = cx.update(|_, cx| view.read(cx).original_password_field.clone());
    let type_password = |text: &str, cx: &mut VisualTestContext| {
        field.update_in(cx, |field, window, cx| {
            field.set_value(text.into(), cx);
            field.move_to_end(cx);
            window.focus(&field.focus_handle(cx), cx);
        });
    };
    type_password("wrong-pass", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.preview.password(),
            Some(crate::document::preview::OriginalPassword::Wrong)
        );
        assert!(view.import.unlock().is_none());
        assert_eq!(
            field.read(cx).value(),
            "",
            "the field never keeps a password"
        );
    });
    type_password(PASSWORD, cx);
    let unlock = cx.debug_bounds("unlock-original").unwrap();
    cx.simulate_click(unlock.center(), Default::default());
    cx.run_until_parked();
    draw(cx);
    assert!(!shown(&view, cx));
    cx.update(|_, cx| {
        let view = view.read(cx);
        let unlock = view.import.unlock().expect("the Original unlocked the tab");
        assert!(unlock.password().is_none(), "never the password");
        assert_eq!(unlock.current_source().unwrap().bytes(), plain.as_slice());
        assert_eq!(field.read(cx).value(), "");
    });
    let left: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [source.file_name().unwrap()]);
}

/// A locked PDF (#1024 decisions 5 and 6) asks for its password on the
/// card, says so when it's wrong, and imports with the right one. The tab
/// keeps the password, never the decrypted bytes: its Original opens from
/// memory with it, with the annotations' rail, and reloads never ask. The
/// session and the folder hold neither, and closing the tab drops it.
#[gpui::test]
fn a_locked_pdf_asks_for_its_password_and_opens_its_original_in_memory(cx: &mut TestAppContext) {
    const PASSWORD: &str = "Petrov-2026";
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("documents");
    std::fs::create_dir(&folder).unwrap();
    let source = folder.join("Locked agreement.pdf");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/pdf-source/comments-aes256.pdf"),
        &source,
    )
    .unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1100.), px(760.)));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_path(source.clone(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    if cx.update(|_, cx| view.read(cx).import.password_prompt().is_none()) {
        cx.dispatch_action(Import);
        cx.run_until_parked();
    }
    assert_eq!(
        cx.update(|_, cx| view.read(cx).import.password_prompt()),
        Some(crate::document::PasswordPrompt::Asking)
    );
    let unlock = |password: &str, cx: &mut gpui::VisualTestContext| {
        draw(cx);
        let field = cx.update(|_, cx| view.read(cx).password_field.clone());
        field.update_in(cx, |field, window, cx| {
            field.set_value(password.into(), cx);
            field.move_to_end(cx);
            window.focus(&field.focus_handle(cx), cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    unlock("petrov-2026", cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.import.password_prompt(),
            Some(crate::document::PasswordPrompt::Wrong)
        );
        assert!(view.import.unlock().is_none());
    });
    unlock(PASSWORD, cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(!view.lifecycle.source_only());
        assert!(view.editor.read(cx).text().contains("agreement"));
        let unlock = view.import.unlock().expect("the tab keeps the password");
        assert_eq!(unlock.password().map(|p| p.expose()), Some(PASSWORD));
        assert!(unlock.current_source().is_none(), "never the bytes");
    });

    // The import reopened the Original with the tab's password, from
    // memory, and every reload does, with the annotations' rail.
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.preview.password(), None);
        let pdf = view.preview.pdf().expect("the Original").read(cx);
        assert!(pdf.is_loaded() && !pdf.is_locked());
    });
    for _ in 0..2 {
        tabs.update_in(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                if view.preview.visible() {
                    view.toggle_preview(window, cx);
                }
                view.toggle_preview(window, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert_eq!(view.import.password_prompt(), None);
            assert_eq!(view.preview.message(), None);
            let pdf = view.preview.pdf().expect("the Original").read(cx);
            assert!(pdf.is_loaded() && !pdf.is_locked());
            assert!(
                view.preview.comment_rail().is_some(),
                "the annotations' rail"
            );
        });
    }

    // Saved, the Markdown is the user's; the session saves no password.
    // The conversion saves itself into the Vault.
    wait(cx, 1000);
    let session_path = dir.path().join("session.json");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.session_writer.set_path(Some(session_path.clone()));
        tabs.checkpoint(window, cx);
    });
    cx.run_until_parked();
    let text = String::from_utf8_lossy(&std::fs::read(&session_path).unwrap()).into_owned();
    assert!(!text.contains("Locked agreement"), "{text}");
    assert!(!text.contains(PASSWORD), "{text}");

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.close_tab(tabs.tabs.active(), window, cx)
    });
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Don't Save");
        cx.run_until_parked();
    }
    cx.update(|_, cx| {
        assert!(view.read(cx).import.unlock().is_none(), "closing drops it");
    });
    let left: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [source.file_name().unwrap()]);
}

/// A document found with Search while its Original shows alone keeps the
/// keyboard: the hidden editor takes no key (#1438).
#[gpui::test]
fn a_document_opened_in_its_original_keeps_the_keyboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Zebra memo.docx");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/docx-preview/comments.docx"),
        &source,
    )
    .unwrap();
    cx.update(crate::bind_all_keys);
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1100.), px(760.)));
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(source, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    if cx.update(|_, cx| view.read(cx).lifecycle.source_only()) {
        cx.dispatch_action(Import);
        cx.run_until_parked();
    }
    click_toolbar(cx, "view-Original");
    draw(cx);
    cx.simulate_keystrokes("secondary-k");
    cx.simulate_input("Zebra");
    draw(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    cx.simulate_keystrokes("secondary-k");
    cx.update(|_, cx| assert!(tabs.read(cx).palette.palette.is_some(), "Search opens"));
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.simulate_keystrokes("secondary-shift-h");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(tabs.read(cx).showing_home(cx), "Home opens"));
}
