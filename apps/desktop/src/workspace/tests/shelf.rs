//! The menu bar shelf's list and handoff: what it lists from the
//! window's tabs and the Vault, and that nothing leaves it unless the
//! Vault's outbound check finds it ready.
pub(super) mod menu_bar;
use super::*;
use crate::shelf::{Readiness, ShelfExports, ShelfKey};
use mdoc_pii::Category::{Organization, Other, Person};
use mdoc_store::document_id::VaultId;

const ORIGINALS: [&str; 5] = [
    "Anna Petrova",
    "Northwind Ltd",
    "Boris Ivanov",
    "Ivan Ivanov",
    "Clara Moss",
];

/// Pending autosaves, and the Project writes they start, land.
fn written(cx: &mut VisualTestContext) {
    wait(cx, 800);
    wait(cx, 800);
}

/// Apply every proposal in the active tab: a moved document's Project names.
fn apply_all(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let view = active(tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
}

fn close(tabs: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) {
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    cx.run_until_parked();
}

/// Done when: ready, not-ready and changed-since-review documents, open
/// and stored, are copied and dragged from the shelf; only ready ones carry
/// anything, the Vault's outbound text; no export holds an original.
#[gpui::test]
fn the_shelf_hands_off_only_ready_documents_and_never_an_original(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));

    // Ready and open, in a Project.
    let ready = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Anna Petrova contract.md",
        "Anna Petrova met Northwind Ltd.\n\nThe second line.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, ready);

    // Ready and stored: moved in, its Project's names applied, written and
    // closed.
    let closed = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Clara Moss notes.md",
        "Clara Moss paid Anna Petrova.",
        &[("Clara Moss", Person)],
    );
    move_tab(&tabs, cx, closed, Some(&project));
    apply_all(&tabs, cx);
    written(cx);
    let closed_document = cx.update(|_, cx| tabs.read(cx).tab_document(closed, cx).unwrap());
    close(&tabs, closed, cx);

    // Changed since review: written ready and closed, then its stored text
    // changed by another writer.
    let changed = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Ivan Ivanov settlement.md",
        "Ivan Ivanov owes Northwind Ltd.",
        &[("Ivan Ivanov", Person)],
    );
    move_tab(&tabs, cx, changed, Some(&project));
    // Its Project's names applied, so it is written ready: left proposed,
    // it was never reviewed, which the shelf once read as changed (#1209).
    apply_all(&tabs, cx);
    written(cx);
    let changed_document = cx.update(|_, cx| tabs.read(cx).tab_document(changed, cx).unwrap());
    close(&tabs, changed, cx);
    let vault = vault(&tabs, cx);
    vault
        .update_document(changed_document.as_str(), |document| {
            document
                .markdown
                .push_str("\n\nA paragraph added elsewhere.")
        })
        .unwrap();

    // Not ready: open, moved in, with the Project's names still proposed.
    let pending = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Boris Ivanov memo.md",
        "Boris Ivanov wrote to Anna Petrova.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, pending, Some(&project));
    written(cx);

    let rows = cx.update(|_, cx| tabs.read(cx).shelf_documents(cx));
    let state = |key: &ShelfKey| {
        rows.iter()
            .find(|row| &row.key == key)
            .unwrap_or_else(|| panic!("{key:?} is listed"))
            .readiness
    };
    let stored = |document: &VaultId| ShelfKey::Document(document.clone());
    assert_eq!(rows.len(), 4);
    // Open tabs first, then documents no tab shows.
    assert!(rows[..2].iter().all(|r| matches!(r.key, ShelfKey::Tab(_))));
    assert!(
        rows[2..]
            .iter()
            .all(|r| matches!(r.key, ShelfKey::Document(_)))
    );
    assert_eq!(state(&ShelfKey::Tab(ready)), Readiness::Ready);
    assert_eq!(state(&ShelfKey::Tab(pending)), Readiness::LeftToReview(1));
    assert_eq!(state(&stored(&closed_document)), Readiness::Ready);
    assert_eq!(
        state(&stored(&changed_document)),
        Readiness::ChangedSinceReview
    );
    assert!(
        rows.iter()
            .all(|row| row.project.as_ref().unwrap().id == project)
    );

    // Copy for AI is the editor's bytes for an open tab, as the Vault's
    // outbound check gives them, and the check's text for a stored one.
    let ready_view = cx.update(|_, cx| {
        tabs.read(cx)
            .tabs
            .get(ready)
            .unwrap()
            .view()
            .cloned()
            .unwrap()
    });
    let editor_copy = cx.update(|_, cx| ready_view.read(cx).text_for_ai(cx));
    let row = |key: &ShelfKey| rows.iter().find(|row| &row.key == key).unwrap();
    assert_eq!(
        row(&ShelfKey::Tab(ready)).text_for_ai(),
        Some(editor_copy.as_str())
    );
    let outbound = vault.text_for_ai(closed_document.as_str()).unwrap();
    assert_eq!(
        row(&stored(&closed_document)).text_for_ai(),
        Some(outbound.as_str())
    );

    // Copy and drag every row; only ready ones carry anything.
    let exports = ShelfExports::create_in(dir.path()).unwrap();
    let mut handed = Vec::new();
    for row in &rows {
        let copied = row.text_for_ai().map(str::to_owned);
        // Named as a drag names it, as it leaves.
        let mut row = row.clone();
        let name = cx.update(|_, cx| tabs.read(cx).shelf_share_name(&row.key, cx));
        row.set_share_name(name);
        let row = &row;
        let dragged = exports.export(row).unwrap();
        assert_eq!(copied.is_some(), row.readiness.is_ready(), "{:?}", row.key);
        assert_eq!(dragged.is_some(), row.readiness.is_ready(), "{:?}", row.key);
        if let Some(path) = dragged {
            let file = std::fs::read_to_string(&path).unwrap();
            assert_eq!(
                Some(&file),
                copied.as_ref(),
                "a drag carries Copy for AI's text"
            );
            assert!(copied.as_ref().unwrap().contains("PERSON_1"));
            handed.push(path.file_name().unwrap().to_string_lossy().into_owned());
            handed.push(file);
        }
        // What the shelf shows is handed to anyone watching the screen.
        handed.push(row.title.clone());
        handed.extend(row.project_label.clone());
        handed.extend(row.preview.iter().map(|line| line.text.clone()));
        // The drag card shows under the pointer, in other apps too.
        let card = row.drag_card();
        assert_eq!(card.is_some(), row.readiness.is_ready(), "{:?}", row.key);
        handed.extend(card.into_iter().flat_map(|(title, line)| [title, line]));
        handed.extend(copied);
    }
    // Exports leave under the Vault's neutral names, nothing of a title
    // (#1208).
    let ready_document = cx.update(|_, cx| tabs.read(cx).tab_document(ready, cx).unwrap());
    for document in [&ready_document, &closed_document] {
        let name = format!("{}.md", vault.share_name(document.as_str()).unwrap());
        assert!(handed.contains(&name), "{name} in {handed:?}");
    }
    for original in ORIGINALS {
        for text in &handed {
            assert!(
                !text.contains(original),
                "{original} left the shelf in {text:?}"
            );
        }
    }
    exports.clear();
}

/// Done when (#1292, the maintainer's (2)): a Ready document moved out of a
/// deleted Project leaves the shelf's Ready rows, as the Vault refuses its
/// text. Opened, its save makes it Ready again with no rescan.
#[gpui::test]
fn a_document_moved_out_of_a_deleted_project_is_ready_once_opened(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna Petrova wrote about the lease.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    close(&tabs, letter, cx);
    let key = ShelfKey::Document(document.clone());
    let listed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            tabs.read(cx)
                .shelf_documents(cx)
                .into_iter()
                .find(|row| row.key == key)
                .unwrap()
        })
    };
    assert_eq!(listed(cx).readiness, Readiness::Ready);
    vault(&tabs, cx)
        .delete_project(&project, mdoc_vault::ProjectDocuments::MoveToUnfiled)
        .unwrap();
    let moved = listed(cx);
    assert_eq!(moved.readiness, Readiness::NotReviewed);
    assert_eq!(moved.text_for_ai(), None);
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert!(stored.scanned && stored.project.is_none(), "review 3");

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    cx.run_until_parked();
    written(cx);
    assert_eq!(
        vault(&tabs, cx).readiness(document.as_str()).unwrap(),
        mdoc_vault::Readiness::Ready
    );
}

/// Done when (#1527 Decision 55): a saved mark taken back by Undo leaves
/// its wording off: autosaved, the document reads Ready, and the Project's
/// table still has the name.
#[gpui::test]
fn an_undone_saved_mark_autosaves_ready_with_the_name_kept(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova wrote about the lease.";
    let letter = open_applied(&tabs, cx, dir.path(), "letter.md", text, &[]);
    let project = new_project(&tabs, cx, letter);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        // Scanned: a document with nothing left to replace is reviewed.
        view.pii
            .add_scan(mdoc_store::settings::PiiConfig::default());
        view.editor.update(cx, |editor, cx| {
            editor.set_selection(0.."Anna Petrova".len(), cx)
        });
        view.add_manual_candidate(Some(Person), window, cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    let readiness =
        |cx: &mut VisualTestContext| vault(&tabs, cx).readiness(document.as_str()).unwrap();
    assert_eq!(readiness(cx), mdoc_vault::Readiness::Ready);
    // Its Replace undone, then its mark.
    for _ in 0..2 {
        view.update_in(cx, |view, window, cx| {
            view.editor
                .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
        });
        cx.run_until_parked();
    }
    written(cx);
    assert!(
        view.read_with(cx, |view, cx| view
            .editor
            .read(cx)
            .text()
            .contains("Anna Petrova")),
        "the Undo took the mark back"
    );
    assert_eq!(readiness(cx), mdoc_vault::Readiness::Ready);
    let names = table_names(&vault(&tabs, cx), mdoc_vault::Owner::Project(project));
    assert!(
        names
            .iter()
            .any(|name| name.originals.iter().any(|o| &**o == "Anna Petrova")),
        "the table keeps the name"
    );
}

/// Done when: a name another document adds to the Project takes a row off
/// ready without touching its file, and a shelf opened before hands out
/// nothing for it.
#[gpui::test]
fn a_name_another_document_adds_takes_a_row_off_ready(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna Petrova wrote to Boris Ivanov about the lease.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    close(&tabs, letter, cx);
    let vault = vault(&tabs, cx);
    let file = vault
        .root()
        .join("docs")
        .join(document.as_str())
        .join("doc.enc");
    let before = std::fs::read(&file).unwrap();
    let key = ShelfKey::Document(document.clone());
    let listed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            tabs.read(cx)
                .shelf_documents(cx)
                .into_iter()
                .find(|row| row.key == key)
                .unwrap()
        })
    };
    assert_eq!(listed(cx).readiness, Readiness::Ready);
    let shelf = open_shelf(cx);
    let index = shelf
        .read_with(cx, |view, cx| {
            let documents = &view.content(cx).documents;
            documents.iter().position(|d| d.key == key).unwrap()
        })
        .unwrap();

    // Another document names Boris Ivanov and joins the Project.
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    written(cx);
    let names = table_names(&vault, mdoc_vault::Owner::Project(project.clone()));
    assert!(
        names
            .iter()
            .any(|n| n.originals.iter().any(|o| &**o == "Boris Ivanov"))
    );

    let row = listed(cx);
    assert_eq!(row.readiness, Readiness::NamesNotReplaced(1));
    assert_eq!(row.text_for_ai(), None);
    assert!(row.preview.is_none());
    assert_eq!(
        vault.readiness(document.as_str()).unwrap(),
        mdoc_vault::Readiness::NamesNotReplaced(1)
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "its file is untouched"
    );

    // The shelf listed it ready before: Copy for AI and a drag check again
    // and hand out nothing. A check reads every row again, the memo's
    // too, so the row is found by its key each time.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    let at = |view: &crate::shelf::shelf_ui::ShelfView, cx: &gpui::App| {
        (view.content(cx).documents.iter())
            .position(|d| d.key == key)
            .unwrap()
    };
    shelf
        .update(cx, |view, window, cx| {
            view.copy(index, window, cx);
            let index = at(view, cx);
            view.drag(index, window, cx);
            assert!(view.rows().read(cx).dragged.is_none());
            assert_eq!(view.copied(cx), None);
            assert_eq!(
                view.content(cx).documents[at(view, cx)].readiness,
                Readiness::NamesNotReplaced(1)
            );
        })
        .unwrap();
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "before");
}

/// Review of #1145 (P1): the editor's Copy for AI is checked as the shelf
/// is, against the names its Project holds now. A name another document
/// adds takes it off ready, and Copy for AI copies nothing.
#[gpui::test]
fn copy_for_ai_in_the_editor_is_checked_against_the_projects_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova wrote to Boris Ivanov about the lease.";
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        text,
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    let view = active(&tabs, cx);
    let copy = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.error = None;
            view.copy_for_ai(&crate::review::CopyForAi, window, cx)
        });
        cx.run_until_parked();
    };
    // Ready: the Vault's outbound text, the shelf's bytes.
    copy(cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert!(copied.ends_with("PERSON_1 wrote to Boris Ivanov about the lease."));
    assert!(!copied.contains("Anna"));

    // Another document names Boris Ivanov and joins the Project.
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(letter, window, cx));
    cx.run_until_parked();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    copy(cx);
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "before");
}

/// Review of #1127: a name applied in an open member reaches the Vault
/// only once the Project is written; until then a stored member of that
/// Project is not checked against the old names, and does not leave.
#[gpui::test]
fn a_stored_row_waits_for_its_projects_unwritten_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna Petrova wrote to Boris Ivanov about the lease.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    close(&tabs, letter, cx);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Boris Ivanov signed for Anna Petrova.",
        &[],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    apply_all(&tabs, cx);
    written(cx);
    let key = ShelfKey::Document(document);
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            tabs.read(cx)
                .shelf_documents(cx)
                .into_iter()
                .find(|row| row.key == key)
                .unwrap()
                .readiness
        })
    };
    assert_eq!(state(cx), Readiness::Ready);

    // The memo names Boris Ivanov: its review waits to be written, and
    // the Project's lists with it.
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("Boris Ivanov").unwrap();
        view.pii
            .review_mut()
            .add_manual(&text, start..start + 12, Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(state(cx), Readiness::Checking);
    written(cx);
    assert_eq!(state(cx), Readiness::NamesNotReplaced(1));
}

/// Review of #1127: a save made while an edit's names were still being
/// found recorded the review as not ready; once they are found it is
/// written again, so the row does not stay on "Checking names".
#[gpui::test]
fn a_save_during_a_scan_is_written_again_once_the_scan_ends(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    written(cx);
    assert_eq!(row_of(&tabs, id, cx).readiness, Readiness::Ready);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Later.", cx);
        });
    });
    // ⌘S at once: written while the edit's scan still runs.
    view.update(cx, |view, cx| {
        assert!(view.pii.review().awaiting_discovery());
        view.save_now(cx);
    });
    cx.run_until_parked();
    written(cx);
    // The edited paragraph's scan follows the typing pause.
    wait(cx, 1600);
    written(cx);
    assert_eq!(row_of(&tabs, id, cx).readiness, Readiness::Ready);
}

/// A write records the Ready text's fingerprint in the Vault document, and
/// a write while not Ready forgets it; the outbound check then refuses it.
#[gpui::test]
fn a_write_records_whether_the_document_is_ready(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    new_project(&tabs, cx, id);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(id, window, cx));
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    let stored = vault.document(document.as_str()).unwrap();
    assert!(stored.scanned && stored.ready_fingerprint.is_some());
    assert!(vault.readiness(document.as_str()).unwrap().is_ready());

    // A new proposal makes it not ready; its next write forgets it.
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("met").unwrap();
        view.pii
            .review_mut()
            .add_manual(&text, start..start + 3, Person)
            .unwrap();
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Later.", cx);
        });
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(id, window, cx));
    cx.run_until_parked();
    assert_eq!(
        vault.document(document.as_str()).unwrap().ready_fingerprint,
        None
    );
    assert!(!vault.readiness(document.as_str()).unwrap().is_ready());
}

/// Item 48: a write that changes the text takes back a phone's "I checked
/// the names myself", as the phone does; one that leaves the text as it
/// was keeps it.
#[gpui::test]
fn a_write_of_new_text_takes_back_a_phones_names_check(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    new_project(&tabs, cx, id);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(id, window, cx));
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    (vault.update_document(document.as_str(), |d| d.names_checked_by_hand = true)).unwrap();
    let checked = || {
        vault
            .document(document.as_str())
            .unwrap()
            .names_checked_by_hand
    };

    // A review change alone: the text is as it was.
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("met").unwrap();
        view.pii
            .review_mut()
            .add_manual(&text, start..start + 3, Person)
            .unwrap();
    });
    let before = vault.document(document.as_str()).unwrap().revision;
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(id, window, cx));
    cx.run_until_parked();
    assert!(
        vault.document(document.as_str()).unwrap().revision > before,
        "written"
    );
    assert!(checked(), "unchanged text keeps the check");

    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Later.", cx);
        });
    });
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(id, window, cx));
    cx.run_until_parked();
    assert!(!checked(), "new text was never checked");
}

/// Review findings on #263: a scan still finding proposals after an edit
/// keeps an open tab from leaving the shelf, and a kept name stays masked
/// in the title. The kept original itself leaves as written: no other
/// document replaces it (names-saved.md).
#[gpui::test]
fn kept_names_and_scans_in_flight_on_the_shelf(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let path = dir.path().join("Clara Moss.md");
    let source = "Anna Petrova met Clara Moss.";
    std::fs::write(&path, source).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path], window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let id = cx.update(|_, cx| tabs.read(cx).tabs.active());
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        // A scan's finds.
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        view.pii
            .review_mut()
            .add_manual(source, 0..12, Person)
            .unwrap();
        let clara = view
            .pii
            .review_mut()
            .add_manual(source, 17..27, Person)
            .unwrap();
        // As the popup's Keep does: each mention, kept as written.
        let mentions = view.pii.review().variant(clara).unwrap().mentions.clone();
        (view.pii.review_mut()).keep_mentions(mentions.into_iter().map(|range| (clara, range)));
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    written(cx);
    let kept = row_of(&tabs, id, cx);
    assert_eq!(
        cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned()),
        "PERSON_1 met Clara Moss."
    );
    assert_eq!(kept.readiness, Readiness::Ready);
    let copied = kept.text_for_ai().unwrap();
    assert!(copied.ends_with("PERSON_1 met Clara Moss."), "{copied}");
    assert!(!kept.title.contains("Clara Moss"), "{}", kept.title);

    // A ready document gets a new proposal, then an unrelated edit: until
    // the scan finds the proposal again, it is not ready.
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Anna Petrova met Boris.",
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    written(cx);
    assert_eq!(row_of(&tabs, id, cx).readiness, Readiness::Ready);
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("Boris").unwrap();
        view.pii
            .review_mut()
            .add_manual(&text, start..start + 5, Person)
            .unwrap();
        view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Later.", cx);
        });
    });
    let checking = row_of(&tabs, id, cx).readiness;
    assert_eq!(checking, Readiness::Checking);
    cx.run_until_parked();
    assert_eq!(row_of(&tabs, id, cx).readiness, Readiness::LeftToReview(1));
}

/// #1910 reviews: a name kept as written never shows in its ready row,
/// however its Markdown spells it: with an entity ("AT&amp;T",
/// "Northwind&#160;Medical"), or run into the next word once its emphasis
/// is hidden ("**18,500**USD"). The row shows no preview, and its title,
/// the file's name, shows the name masked or not at all, also run into
/// another word ("IBMCloud.md") or spelled decomposed ("Mu\u{308}ller").
#[gpui::test]
fn a_kept_name_never_shows_in_a_row(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    for (text, kept, category, shown, title) in [
        (
            "Anna Petrova signed the agreement with AT&amp;T today, as both had planned.",
            "AT&amp;T",
            Organization,
            "AT&T",
            "AT&T.md",
        ),
        (
            "Anna Petrova signed the agreement with Northwind&#160;Medical today, as planned.",
            "Northwind&#160;Medical",
            Organization,
            "Northwind",
            "Northwind Medical.md",
        ),
        (
            "Anna Petrova paid **18,500**USD for services today, as both had planned.",
            "18,500",
            Other,
            "18,500",
            "18,500.md",
        ),
        (
            "Anna Petrova signed the agreement with IBM today, as both had planned.",
            "IBM",
            Organization,
            "IBM",
            "IBMCloud.md",
        ),
        (
            "Anna Petrova signed the agreement with Müller today, as both had planned.",
            "Müller",
            Organization,
            "ller",
            "Mu\u{0308}llerHolding.md",
        ),
    ] {
        let id = open_applied(
            &tabs,
            cx,
            dir.path(),
            title,
            text,
            &[("Anna Petrova", Person)],
        );
        let view = active(&tabs, cx);
        view.update_in(cx, |view, _, cx| {
            let source = view.editor.read(cx).text().to_owned();
            let start = source.find(kept).unwrap();
            let review = view.pii.review_mut();
            let held = (review.add_manual(&source, start..start + kept.len(), category)).unwrap();
            let mentions = review.variant(held).unwrap().mentions.clone();
            review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
            view.review_changed(cx);
        });
        written(cx);
        let row = row_of(&tabs, id, cx);
        assert_eq!(row.readiness, Readiness::Ready, "{kept}");
        assert!(row.preview.is_none(), "{kept}");
        assert!(!row.title.contains(shown), "{}", row.title);
    }
}

/// #1910 review 5: an open tab's row hides what its stored row hides. A
/// name whose mark an Undo took back, or marked Not a name here, is left
/// written out in a Ready document: its row shows no preview, and its
/// title, the file's name, never shows the name.
#[gpui::test]
fn a_name_left_written_out_never_shows_in_a_tab_row(cx: &mut TestAppContext) {
    use super::refusals::{cancel_mark, mark_as};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova wrote to Northwind Medical about the lease, as both had planned.";
    for not_a_name in [false, true] {
        let id = open_applied(
            &tabs,
            cx,
            dir.path(),
            &format!("Northwind Medical {not_a_name}.md"),
            text,
            &[("Anna Petrova", Person)],
        );
        let view = active(&tabs, cx);
        if not_a_name {
            view.update_in(cx, |view, _, cx| {
                let source = view.editor.read(cx).text().to_owned();
                let start = source.find("Northwind Medical").unwrap();
                let range = start..start + "Northwind Medical".len();
                let review = view.pii.review_mut();
                let held = (review.add_manual(&source, range, Organization)).unwrap();
                let mentions = review.variant(held).unwrap().mentions.clone();
                let mentions = mentions.into_iter().map(|range| (held, range));
                review.not_a_name_mentions(mentions, &Default::default());
                view.review_changed(cx);
            });
        } else {
            mark_as(&view, cx, "Northwind Medical", Organization);
            cancel_mark(cx);
        }
        written(cx);
        let row = row_of(&tabs, id, cx);
        assert_eq!(row.readiness, Readiness::Ready, "Not a name: {not_a_name}");
        assert!(row.preview.is_none(), "Not a name: {not_a_name}");
        assert!(!row.title.contains("Northwind"), "{}", row.title);
    }
}

/// #1910 review 7: a Keep of a name a scan found brings no name into the
/// Project a closed document moves to (names-moves.md), yet its wording,
/// as written or as it shows ("AT&amp;T" is "AT&T"), never shows in its
/// row's title or Project label, nor, as the Project is named after it,
/// in another member's label, the clipboard's picker or its "Names from"
/// line.
#[gpui::test]
fn a_kept_name_never_shows_after_a_move(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    for (n, (file, text, kept, shown)) in [
        (
            "Northwind.md",
            "Anna Petrova wrote to Northwind today, as both had planned.",
            "Northwind",
            "Northwind",
        ),
        (
            "AT&T.md",
            "Anna Petrova wrote to AT&amp;T today, as both had planned.",
            "AT&amp;T",
            "AT&T",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = open_applied(
            &tabs,
            cx,
            dir.path(),
            file,
            text,
            &[("Anna Petrova", Person)],
        );
        let view = active(&tabs, cx);
        view.update_in(cx, |view, _, cx| {
            let source = view.editor.read(cx).text().to_owned();
            let start = source.find(kept).unwrap();
            let review = view.pii.review_mut();
            let found = mdoc_pii::Detection {
                range: start..start + kept.len(),
                category: Organization,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            };
            review.ingest(&source, vec![found]).unwrap();
            let held = (review.variants().iter())
                .find(|variant| &*variant.original == kept)
                .unwrap()
                .id;
            let mentions = review.variant(held).unwrap().mentions.clone();
            review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
            view.review_changed(cx);
        });
        written(cx);
        let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
        close(&tabs, id, cx);
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.move_document_to_new_project(document.clone(), window, cx)
        });
        cx.run_until_parked();
        written(cx);
        let row = cx.update(|_, cx| {
            (tabs.read(cx).shelf_documents(cx).into_iter())
                .find(|row| row.key == ShelfKey::Document(document.clone()))
                .unwrap()
        });
        assert!(!row.title.contains(shown), "{}", row.title);
        let label = row.project_label.unwrap_or_default();
        assert!(!label.contains(shown), "{label}");

        // The Project is named after it: another member's row, the picker
        // and the "Names from" line hide that name too.
        let project = row.project.unwrap().id;
        let memo = open_applied(
            &tabs,
            cx,
            dir.path(),
            &format!("memo {n}.md"),
            "Clara Moss read the lease.",
            &[("Clara Moss", Person)],
        );
        move_tab(&tabs, cx, memo, Some(&project));
        written(cx);
        let label = row_of(&tabs, memo, cx).project_label.unwrap_or_default();
        assert!(!label.contains(shown), "{label}");
        let shelf = open_shelf(cx);
        let (names_from, picker) = shelf
            .read_with(cx, |view, cx| {
                let picker: Vec<String> = (view.content(cx).sources.iter())
                    .map(|source| source.name().to_string())
                    .collect();
                (view.source_line().unwrap(), picker)
            })
            .unwrap();
        assert!(!names_from.contains(shown), "{names_from}");
        assert!(
            picker.iter().all(|name| !name.contains(shown)),
            "{picker:?}"
        );
        // Checked again as Copy for AI leaves, its row keeps no badge.
        let row = shelf
            .read_with(cx, |view, cx| {
                (view.content(cx).documents.iter())
                    .position(|row| row.key == ShelfKey::Tab(memo))
                    .unwrap()
            })
            .unwrap();
        shelf
            .update(cx, |view, window, cx| view.copy(row, window, cx))
            .unwrap();
        let label = shelf
            .read_with(cx, |view, cx| {
                view.rows().read(cx).documents()[row].project_label.clone()
            })
            .unwrap()
            .unwrap_or_default();
        assert!(!label.contains(shown), "{label}");
    }
}

/// #1910 review 16: a title compares as readiness does, a mark past an
/// invisible character its letter's. "Müller.md" keeps
/// "Mu&#8203;&#776;ller" and moves into another document's Project, which
/// knows no Müller: its row never shows the name.
#[gpui::test]
fn a_kept_name_with_a_joined_mark_never_shows_after_a_move(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Clara Moss signed the lease.",
        &[("Clara Moss", Person)],
    );
    let project = new_project(&tabs, cx, lease);
    let kept = "Mu&#8203;&#776;ller";
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Müller.md",
        "Anna Petrova wrote to Mu&#8203;&#776;ller today, as both had planned.",
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    view.update_in(cx, |view, _, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find(kept).unwrap();
        let review = view.pii.review_mut();
        let found = mdoc_pii::Detection {
            range: start..start + kept.len(),
            category: Organization,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        };
        review.ingest(&source, vec![found]).unwrap();
        let held = (review.variants().iter())
            .find(|variant| &*variant.original == kept)
            .unwrap()
            .id;
        let mentions = review.variant(held).unwrap().mentions.clone();
        review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
        view.review_changed(cx);
    });
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    move_tab(&tabs, cx, id, Some(&project));
    written(cx);
    close(&tabs, id, cx);
    let row = cx.update(|_, cx| {
        (tabs.read(cx).shelf_documents(cx).into_iter())
            .find(|row| row.key == ShelfKey::Document(document.clone()))
            .unwrap()
    });
    for shown in [&row.title, &row.project_label.unwrap_or_default()] {
        assert!(!mdoc_pii::view::folded(shown).contains("müller"), "{shown}");
    }
}

/// #1910 review 8: a Document record that does not open may be any
/// Project's, with a Keep its table does not name: while one is damaged
/// the shelf shows no Project's name.
#[gpui::test]
fn a_damaged_document_hides_every_project_name(cx: &mut TestAppContext) {
    use mdoc_vault::{DocumentOrigin, NewDocument, NewProject, SourceKind};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let project = (vault.create_project(NewProject {
        name: "Matter".into(),
        ..NewProject::default()
    }))
    .unwrap();
    let document = |project: Option<String>, title: &str| NewDocument {
        project,
        title: title.into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: "A letter.".into(),
    };
    vault
        .create_document(document(Some(project.id.clone()), "Letter"))
        .unwrap();
    let other = vault.create_document(document(None, "Other")).unwrap();
    drop(vault);
    let record = root.join("docs").join(&other.id).join("doc.enc");
    std::fs::write(&record, b"damaged").unwrap();
    let (_, cx) = boot_on_vault(cx, Session::default(), &root);
    let picker = picker_names(cx);
    assert!(
        picker.iter().all(|name| !name.contains("Matter")),
        "{picker:?}"
    );
}

/// The names the shelf's picker offers, as it opens now.
fn picker_names(cx: &mut VisualTestContext) -> Vec<String> {
    let shelf = open_shelf(cx);
    shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).sources.iter())
                .map(|source| source.name().to_string())
                .collect()
        })
        .unwrap()
}

/// #1910 review 9: a Project named after a person whose table does not
/// open shows no name: nothing could mask it.
#[gpui::test]
fn an_unreadable_names_table_hides_the_project_name(cx: &mut TestAppContext) {
    use mdoc_vault::NewProject;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let project = (vault.create_project(NewProject {
        name: "Anna Petrova".into(),
        ..NewProject::default()
    }))
    .unwrap();
    seed_name(&vault, &project.id, Person, &["Anna Petrova"], "");
    drop(vault);
    let table = root.join("names").join(format!("{}.enc", project.id));
    assert!(table.exists());
    std::fs::write(&table, b"damaged").unwrap();
    let (_, cx) = boot_on_vault(cx, Session::default(), &root);
    let picker = picker_names(cx);
    assert!(
        picker.iter().all(|name| !name.contains("Petrova")),
        "{picker:?}"
    );
}

/// #1910 review 9: what another handle saved counts the moment the shelf
/// opens. Another app's save marks a member's word Not a name: the Project's
/// name no longer shows.
#[gpui::test]
fn another_handles_save_counts_when_the_shelf_opens(cx: &mut TestAppContext) {
    use mdoc_pii::saved::v3::{SavedExclusion, SavedReview};
    use mdoc_vault::{DocumentOrigin, NewDocument, NewProject, SourceKind};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let project = (vault.create_project(NewProject {
        name: "Matter".into(),
        ..NewProject::default()
    }))
    .unwrap();
    let letter = (vault.create_document(NewDocument {
        project: Some(project.id.clone()),
        title: "Letter".into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: "Matter closed.".into(),
    }))
    .unwrap();
    drop(vault);
    let (_, cx) = boot_on_vault(cx, Session::default(), &root);
    let picker = picker_names(cx);
    assert!(
        picker.iter().any(|name| name.contains("Matter")),
        "{picker:?}"
    );

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    (other.update_document(&letter.id, |d| {
        d.review = Some(SavedReview {
            exclusions: vec![SavedExclusion {
                id: 1,
                range: 0..6,
                name: None,
                silent: true,
            }],
            next_id: 100,
            ..Default::default()
        });
    }))
    .unwrap();
    let picker = picker_names(cx);
    assert!(
        picker.iter().all(|name| !name.contains("Matter")),
        "{picker:?}"
    );
}

/// #1910 review 9: the picked source stays picked when its name stops
/// showing. Project A is picked; once a member of it keeps a word, its
/// name shows "Project", and Restore Clipboard still restores A's
/// PERSON_1, Anna Petrova, not the active B's Clara Moss.
#[gpui::test]
fn a_picked_project_stays_picked_when_its_name_hides(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Anna Petrova signed the lease with Northwind today.",
        &[("Anna Petrova", Person)],
    );
    let a = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Memo.md",
        "Clara Moss read the memo yesterday.",
        &[("Clara Moss", Person)],
    );
    new_project(&tabs, cx, second);
    written(cx);
    let shelf = open_shelf(cx);
    shelf
        .update(cx, |view, window, cx| {
            let picked = (view.content(cx).sources.into_iter())
                .find(|source| matches!(source, ClipboardSource::Project { id, .. } if *id == a))
                .unwrap();
            view.choose(picked, window, cx);
        })
        .unwrap();

    let view = cx.update(|_, cx| {
        tabs.read(cx)
            .tabs
            .get(first)
            .unwrap()
            .view()
            .unwrap()
            .clone()
    });
    view.update_in(cx, |view, _, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("Northwind").unwrap();
        let review = view.pii.review_mut();
        let held = (review.add_manual(&source, start..start + 9, Organization)).unwrap();
        let mentions = review.variant(held).unwrap().mentions.clone();
        review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
        view.review_changed(cx);
    });
    written(cx);
    // Restore Clipboard gives Project A's PERSON_1, not the active B's.
    let shelf = open_shelf(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 signed.".into()));
    shelf
        .update(cx, |view, window, cx| {
            view.clipboard(crate::shelf::shelf_ui::ClipboardRow::Restore, window, cx)
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "Anna Petrova signed."
    );
}

/// Keep the one mention of `wording` in tab `id`, as an organization.
fn keep_in_tab(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64, wording: &str) {
    let view = cx.update(|_, cx| tabs.read(cx).tabs.get(id).unwrap().view().unwrap().clone());
    view.update_in(cx, |view, _, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find(wording).unwrap();
        let review = view.pii.review_mut();
        let held =
            (review.add_manual(&source, start..start + wording.len(), Organization)).unwrap();
        let mentions = review.variant(held).unwrap().mentions.clone();
        review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
        view.review_changed(cx);
    });
}

/// #1910 review 13: Projects whose names may not show are told apart. Two
/// of them, each with a Keep, show apart in the picker, neither by its
/// name, and Restore Clipboard with the second picked restores its own
/// PERSON_1.
#[gpui::test]
fn hidden_projects_show_apart_in_the_picker(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Anna Petrova signed the lease with Northwind today.",
        &[("Anna Petrova", Person)],
    );
    let a = new_project(&tabs, cx, first);
    keep_in_tab(&tabs, cx, first, "Northwind");
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Memo.md",
        "Clara Moss read the memo from Acme yesterday.",
        &[("Clara Moss", Person)],
    );
    let b = new_project(&tabs, cx, second);
    keep_in_tab(&tabs, cx, second, "Acme");
    written(cx);
    let shelf = open_shelf(cx);
    let named = |id: &str, view: &crate::shelf::shelf_ui::ShelfView, cx: &gpui::App| {
        (view.content(cx).sources.into_iter())
            .find(|source| matches!(source, ClipboardSource::Project { id: at, .. } if at == id))
            .map(|source| source.name().to_string())
            .unwrap()
    };
    let (first_name, second_name) = shelf
        .read_with(cx, |view, cx| (named(&a, view, cx), named(&b, view, cx)))
        .unwrap();
    assert_ne!(first_name, second_name);
    for name in [&first_name, &second_name] {
        assert!(!name.contains("Lease") && !name.contains("Memo"), "{name}");
    }

    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 signed.".into()));
    shelf
        .update(cx, |view, window, cx| {
            let picked = (view.content(cx).sources.into_iter())
                .find(|source| matches!(source, ClipboardSource::Project { id, .. } if *id == b))
                .unwrap();
            view.choose(picked, window, cx);
            view.clipboard(crate::shelf::shelf_ui::ClipboardRow::Restore, window, cx)
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "Clara Moss signed."
    );
}

/// #1910 review 14: Unfiled documents whose titles may not show are told
/// apart. Two open on the same day, each titled after a kept name, show
/// apart in the picker, and Restore Clipboard with the second picked
/// restores its own PERSON_1.
#[gpui::test]
fn hidden_titles_show_apart_in_the_picker(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Northwind.md",
        "Anna Petrova signed the lease with Northwind today.",
        &[("Anna Petrova", Person)],
    );
    keep_in_tab(&tabs, cx, first, "Northwind");
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Acme.md",
        "Clara Moss read the memo from Acme yesterday.",
        &[("Clara Moss", Person)],
    );
    keep_in_tab(&tabs, cx, second, "Acme");
    written(cx);
    let shelf = open_shelf(cx);
    let titled = |id: u64, view: &crate::shelf::shelf_ui::ShelfView, cx: &gpui::App| {
        (view.content(cx).sources.into_iter())
            .find(|source| matches!(source, ClipboardSource::Tab { id: at, .. } if *at == id))
            .unwrap()
    };
    let (one, two) = shelf
        .read_with(cx, |view, cx| {
            (titled(first, view, cx), titled(second, view, cx))
        })
        .unwrap();
    assert_ne!(one.name(), two.name());
    for name in [one.name(), two.name()] {
        assert!(
            !name.contains("Northwind") && !name.contains("Acme"),
            "{name}"
        );
    }

    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 signed.".into()));
    shelf
        .update(cx, |view, window, cx| {
            view.choose(two, window, cx);
            view.clipboard(crate::shelf::shelf_ui::ClipboardRow::Restore, window, cx)
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "Clara Moss signed."
    );
}

/// #1910 review 14: a row used from the shelf picks its Project as it
/// shows now. The shelf opens with Project A named; another handle marks a
/// word Not a name in A's other member, which hides A's name; Copy for AI
/// on A's open row leaves the old name nowhere in the picker or the
/// "Names from" line.
#[gpui::test]
fn a_row_used_after_its_project_hides_shows_no_name(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    use mdoc_pii::saved::v3::SavedExclusion;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Anna Petrova signed the lease today.",
        &[("Anna Petrova", Person)],
    );
    let a = new_project(&tabs, cx, lease);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Memo.md",
        "Clara Moss read the memo yesterday.",
        &[("Clara Moss", Person)],
    );
    move_tab(&tabs, cx, memo, Some(&a));
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(memo, cx).unwrap());
    close(&tabs, memo, cx);
    let shelf = open_shelf(cx);
    let shown = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).sources.into_iter())
                .find(|source| matches!(source, ClipboardSource::Project { id, .. } if *id == a))
                .map(|source| source.name().to_string())
                .unwrap()
        })
        .unwrap();
    assert!(!shown.starts_with("Project"), "{shown}");

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    (other.update_document(document.as_str(), |d| {
        let start = d.markdown.find("memo").unwrap();
        let review = d.review.as_mut().unwrap();
        review.exclusions.push(SavedExclusion {
            id: review.next_id,
            range: start..start + 4,
            name: None,
            silent: true,
        });
        review.next_id += 1;
    }))
    .unwrap();
    let row = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).documents.iter())
                .position(|row| row.key == ShelfKey::Tab(lease))
                .unwrap()
        })
        .unwrap();
    shelf
        .update(cx, |view, window, cx| view.copy(row, window, cx))
        .unwrap();
    let (names_from, picker, copied) = shelf
        .read_with(cx, |view, cx| {
            let content = view.content(cx);
            let picker: Vec<String> = (content.sources.iter())
                .map(|source| source.name().to_string())
                .collect();
            (view.source_line().unwrap(), picker, view.copied(cx))
        })
        .unwrap();
    assert_eq!(copied, Some(row));
    assert!(!names_from.contains(&shown), "{names_from}");
    assert!(
        picker.iter().all(|name| !name.contains(&shown)),
        "{picker:?}"
    );
}

/// #1910 review 15: every source the picker offers shows apart, whatever
/// the names it starts from. Two Projects, "Acme contract" and "Beta
/// contract", each naming its organization ORG_1, both mask to "ORG_1
/// contract"; tabs read "Memo", "Memo" and "Memo (2)". All show apart, and
/// Restore Clipboard with the second Project picked restores its own
/// PERSON_1.
#[gpui::test]
fn every_source_shows_apart(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    use mdoc_vault::NewProject;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let mut projects = Vec::new();
    for (name, organization, person) in [
        ("Acme contract", "Acme", "Anna Petrova"),
        ("Beta contract", "Beta", "Clara Moss"),
    ] {
        let project = (vault.create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        }))
        .unwrap();
        seed_name(&vault, &project.id, Organization, &[organization], "");
        seed_name(&vault, &project.id, Person, &[person], "");
        vault
            .create_document(mdoc_vault::NewDocument {
                project: Some(project.id.clone()),
                title: "Letter".into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: "PERSON_1 signed for ORG_1.".into(),
            })
            .unwrap();
        projects.push(project.id);
    }
    vault.flush().unwrap();
    drop(vault);
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    for (n, (folder, file)) in [
        ("one", "Memo.md"),
        ("two", "Memo.md"),
        ("one", "Memo (2).md"),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = dir.path().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        open_applied(
            &tabs,
            cx,
            &folder,
            file,
            &format!("Dana Reyes wrote memo {n} today."),
            &[("Dana Reyes", Person)],
        );
    }
    written(cx);
    let names = picker_names(cx);
    let distinct: std::collections::HashSet<&String> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");
    assert!(
        names
            .iter()
            .all(|name| !name.contains("Acme") && !name.contains("Beta")),
        "{names:?}"
    );

    // #1910 review 16: a row shows its source as the picker does: a
    // Project's badge, an open Unfiled tab's title.
    let shelf = open_shelf(cx);
    let (rows, sources) = shelf
        .read_with(cx, |view, cx| {
            let content = view.content(cx);
            (content.documents, content.sources)
        })
        .unwrap();
    let mut seen = 0;
    for row in &rows {
        let source = sources
            .iter()
            .find(|source| match (source, &row.project, &row.key) {
                (ClipboardSource::Project { id, .. }, Some(project), _) => *id == project.id,
                (ClipboardSource::Tab { id, .. }, None, ShelfKey::Tab(tab)) => id == tab,
                _ => false,
            });
        let shown = match &row.project {
            Some(_) => row.project_label.clone().unwrap_or_default(),
            None => row.display_title().to_string(),
        };
        assert_eq!(shown, source.unwrap().name(), "{:?}", row.key);
        seen += 1;
    }
    assert_eq!(seen, 5, "{rows:?}");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 signed.".into()));
    shelf
        .update(cx, |view, window, cx| {
            let picked = (view.content(cx).sources.into_iter())
                .find(|source| matches!(source, ClipboardSource::Project { id, .. } if *id == projects[1]))
                .unwrap();
            view.choose(picked, window, cx);
            view.clipboard(crate::shelf::shelf_ui::ClipboardRow::Restore, window, cx)
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "Clara Moss signed."
    );
}

/// #1910 review 16: a row checked again rebuilds every row from fresh
/// reads. Two Ready Unfiled tabs; another handle marks "Northwind" Not a
/// name in the second, whose title and preview hold it; Copy for AI on the
/// first leaves "Northwind" in no row's title, preview or VoiceOver label.
#[gpui::test]
fn a_row_checked_again_rereads_every_row(cx: &mut TestAppContext) {
    use mdoc_pii::saved::v3::SavedExclusion;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Anna Petrova signed the lease today.",
        &[("Anna Petrova", Person)],
    );
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Northwind memo.md",
        "Clara Moss wrote to Northwind today, as both had planned.",
        &[("Clara Moss", Person)],
    );
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(memo, cx).unwrap());
    let shelf = open_shelf(cx);
    let shown = |cx: &mut VisualTestContext| {
        shelf
            .read_with(cx, |view, cx| {
                (view.content(cx).documents.iter())
                    .flat_map(|row| {
                        let preview = (row.preview.iter()).map(|line| line.text.clone());
                        [row.title.clone(), crate::shelf::shelf_ui::row_label(row)]
                            .into_iter()
                            .chain(preview)
                    })
                    .collect::<Vec<String>>()
            })
            .unwrap()
    };
    assert!(shown(cx).iter().any(|text| text.contains("Northwind")));

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    (other.update_document(document.as_str(), |d| {
        let start = d.markdown.find("Northwind").unwrap();
        let review = d.review.as_mut().unwrap();
        review.exclusions.push(SavedExclusion {
            id: review.next_id,
            range: start..start + 9,
            name: None,
            silent: true,
        });
        review.next_id += 1;
    }))
    .unwrap();
    let row = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).documents.iter())
                .position(|row| row.key == ShelfKey::Tab(lease))
                .unwrap()
        })
        .unwrap();
    shelf
        .update(cx, |view, window, cx| view.copy(row, window, cx))
        .unwrap();
    let after = shown(cx);
    assert!(
        after.iter().all(|text| !text.contains("Northwind")),
        "{after:?}"
    );
}

/// #1910 review 15: one row checked again relabels every row. The shelf
/// opens with two rows of Project A, named; another handle marks a word
/// Not a name in the closed one, which hides A's name, and writes a name
/// into it; Copy for AI on that row is refused, and leaves the old name in
/// no row's badge or VoiceOver label, the picker or the "Names from" line.
#[gpui::test]
fn a_row_checked_again_relabels_every_row(cx: &mut TestAppContext) {
    use crate::workspace::ClipboardSource;
    use mdoc_pii::saved::v3::SavedExclusion;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Lease.md",
        "Anna Petrova signed the lease today.",
        &[("Anna Petrova", Person)],
    );
    let a = new_project(&tabs, cx, lease);
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Memo.md",
        "Clara Moss read the memo yesterday.",
        &[("Clara Moss", Person)],
    );
    move_tab(&tabs, cx, memo, Some(&a));
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(memo, cx).unwrap());
    close(&tabs, memo, cx);
    let shelf = open_shelf(cx);
    let shown = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).sources.into_iter())
                .find(|source| matches!(source, ClipboardSource::Project { id, .. } if *id == a))
                .map(|source| source.name().to_string())
                .unwrap()
        })
        .unwrap();
    assert!(!shown.starts_with("Project"), "{shown}");

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    (other.update_document(document.as_str(), |d| {
        let start = d.markdown.find("memo").unwrap();
        let review = d.review.as_mut().unwrap();
        review.exclusions.push(SavedExclusion {
            id: review.next_id,
            range: start..start + 4,
            name: None,
            silent: true,
        });
        review.next_id += 1;
        d.markdown.push_str(" Clara Moss agreed.");
    }))
    .unwrap();
    let row = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).documents.iter())
                .position(|row| row.key == ShelfKey::Document(document.clone()))
                .unwrap()
        })
        .unwrap();
    shelf
        .update(cx, |view, window, cx| view.copy(row, window, cx))
        .unwrap();
    let (copied, rows, names_from, picker) = shelf
        .read_with(cx, |view, cx| {
            let content = view.content(cx);
            let rows: Vec<String> = (content.documents.iter())
                .map(crate::shelf::shelf_ui::row_label)
                .collect();
            let picker: Vec<String> = (content.sources.iter())
                .map(|source| source.name().to_string())
                .collect();
            (view.copied(cx), rows, view.source_line().unwrap(), picker)
        })
        .unwrap();
    assert_eq!(copied, None);
    // "<title>, <Project>, <state>": the Lease row's title may show.
    let badge = format!(", {shown}, ");
    assert!(rows.iter().all(|row| !row.contains(&badge)), "{rows:?}");
    assert!(!names_from.contains(&shown), "{names_from}");
    assert!(
        picker.iter().all(|name| !name.contains(&shown)),
        "{picker:?}"
    );
}

/// #1910 review 13: an open tab's row hides what another handle marked
/// in its stored review. Another app marks "Northwind" Not a name in
/// "Northwind memo": the open tab's row never shows it, before the tab
/// follows.
#[gpui::test]
fn an_exclusion_another_handle_saves_masks_an_open_row(cx: &mut TestAppContext) {
    use mdoc_pii::saved::v3::SavedExclusion;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Northwind memo.md",
        "Anna Petrova wrote to Northwind today, as both had planned.",
        &[("Anna Petrova", Person)],
    );
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    (other.update_document(document.as_str(), |d| {
        let start = d.markdown.find("Northwind").unwrap();
        let review = d.review.as_mut().unwrap();
        review.exclusions.push(SavedExclusion {
            id: review.next_id,
            range: start..start + 9,
            name: None,
            silent: true,
        });
        review.next_id += 1;
    }))
    .unwrap();
    let row = row_of(&tabs, id, cx);
    assert!(!row.title.contains("Northwind"), "{}", row.title);
    assert!(
        (row.preview.as_ref()).is_none_or(|preview| !preview.text.contains("Northwind")),
        "{:?}",
        row.preview.map(|preview| preview.text)
    );
}

/// #1910 review 12: an open tab's title is masked with its table as
/// stored now too. Another handle names Anna Petrova while "Anna
/// Petrova.md" is open: its row never shows her name, before the window
/// follows the table.
#[gpui::test]
fn a_name_another_handle_adds_masks_an_open_title(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Anna Petrova.md",
        "Boris Ivanov signed the lease today, as both had planned.",
        &[("Boris Ivanov", Person)],
    );
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let names = other
        .names(&mdoc_vault::Owner::Document(document.as_str().to_owned()))
        .unwrap();
    crate::names::Names::new_name(&*names, Person, &["Anna Petrova"], None).unwrap();
    let title = row_of(&tabs, id, cx).title;
    assert!(!title.contains("Petrova"), "{title}");
}

/// #1910 review 11: text shaped like an alias that names nobody is
/// masked as any other text. "CASE-2025" is no alias here, and spells the
/// replaced "CASE2025": the row never shows it.
#[gpui::test]
fn an_alias_shaped_title_naming_nobody_never_shows_a_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "CASE-2025.md",
        "Anna Petrova filed CASE2025 today, as both had planned.",
        &[("Anna Petrova", Person), ("CASE2025", Other)],
    );
    let row = row_of(&tabs, id, cx);
    assert!(!row.title.contains("2025"), "{}", row.title);
}

/// #1910 review 9: a "<" in a title is text, not the start of a tag. A
/// letter that keeps "IBM", retitled "Offer < IBMCloud" through the Vault
/// as the iPhone app renames, never shows "IBM" in its row.
#[gpui::test]
fn a_title_with_a_less_than_sign_never_shows_a_kept_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Offer.md",
        "Anna Petrova sent the offer to IBM today, as both had planned.",
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    view.update_in(cx, |view, _, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("IBM").unwrap();
        let review = view.pii.review_mut();
        let held = (review.add_manual(&source, start..start + 3, Organization)).unwrap();
        let mentions = review.variant(held).unwrap().mentions.clone();
        review.keep_mentions(mentions.into_iter().map(|range| (held, range)));
        view.review_changed(cx);
    });
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    close(&tabs, id, cx);
    (vault(&tabs, cx).update_document(document.as_str(), |d| {
        d.title = "Offer < IBMCloud".into();
    }))
    .unwrap();
    let row = cx.update(|_, cx| {
        (tabs.read(cx).shelf_documents(cx).into_iter())
            .find(|row| row.key == ShelfKey::Document(document.clone()))
            .unwrap()
    });
    assert!(!row.title.contains("IBM"), "{}", row.title);
}

/// #1910 review 11: a stored row's title is masked with its table as
/// stored now, its Project's name shown or not. Another handle names Anna
/// Petrova after the shelf first read the table: the member titled after
/// her never shows her name.
#[gpui::test]
fn a_name_another_handle_adds_masks_a_stored_title(cx: &mut TestAppContext) {
    use mdoc_pii::saved::v3::{SavedExclusion, SavedReview};
    use mdoc_vault::{DocumentOrigin, NewDocument, NewProject, SourceKind};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let project = (vault.create_project(NewProject {
        name: "Matter".into(),
        ..NewProject::default()
    }))
    .unwrap();
    seed_name(&vault, &project.id, Person, &["Boris Ivanov"], "");
    let letter = (vault.create_document(NewDocument {
        project: Some(project.id.clone()),
        title: "Anna Petrova".into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: "PERSON_1 wrote to Acme.".into(),
    }))
    .unwrap();
    // A word marked Not a name: the Project's name does not show.
    (vault.update_document(&letter.id, |d| {
        d.review = Some(SavedReview {
            exclusions: vec![SavedExclusion {
                id: 1,
                range: 18..22,
                name: None,
                silent: true,
            }],
            next_id: 100,
            ..Default::default()
        });
    }))
    .unwrap();
    drop(vault);
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let key = ShelfKey::Document(VaultId::parse(&letter.id).unwrap());
    let title = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            (tabs.read(cx).shelf_documents(cx).into_iter())
                .find(|row| row.key == key)
                .unwrap()
                .title
        })
    };
    title(&tabs, cx);

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    seed_name(&other, &project.id, Person, &["Anna Petrova"], "");
    let shown = title(&tabs, cx);
    assert!(!shown.contains("Petrova"), "{shown}");
}

/// #1910 review 10: a Project's name is masked with its table as stored
/// now. Another handle names Anna Petrova after the shelf first read the
/// table: the Project named after her shows no name.
#[gpui::test]
fn a_name_another_handle_adds_masks_the_project_name(cx: &mut TestAppContext) {
    use mdoc_vault::NewProject;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    let project = (vault.create_project(NewProject {
        name: "Anna Petrova".into(),
        ..NewProject::default()
    }))
    .unwrap();
    drop(vault);
    let (_, cx) = boot_on_vault(cx, Session::default(), &root);
    let picker = picker_names(cx);
    assert!(
        picker.iter().any(|name| name.contains("Petrova")),
        "{picker:?}"
    );

    let other = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
    seed_name(&other, &project.id, Person, &["Anna Petrova"], "");
    let picker = picker_names(cx);
    assert!(
        picker.iter().all(|name| !name.contains("Petrova")),
        "{picker:?}"
    );
}

/// #1910 review 6: the clipboard's "Names from" line and its picker show
/// a Project's name as a row does. A Project named after its first
/// document, "AT&T contract", whose text spells the name "AT&amp;T",
/// never shows "AT&T".
#[gpui::test]
fn the_clipboard_source_never_shows_a_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "AT&T contract.md",
        "Anna Petrova signed with AT&amp;T today.",
        &[("Anna Petrova", Person), ("AT&amp;T", Organization)],
    );
    new_project(&tabs, cx, id);
    written(cx);
    let shelf = open_shelf(cx);
    let names_from = shelf
        .read_with(cx, |view, _| view.source_line().unwrap())
        .unwrap();
    assert!(!names_from.contains("AT&T"), "{names_from}");
    let picker = picker_names(cx);
    assert!(
        picker.iter().all(|name| !name.contains("AT&T")),
        "{picker:?}"
    );
}

fn row_of(
    tabs: &Entity<Workspace>,
    id: u64,
    cx: &mut VisualTestContext,
) -> crate::shelf::ShelfDocument {
    cx.update(|_, cx| {
        tabs.read(cx)
            .shelf_documents(cx)
            .into_iter()
            .find(|row| row.key == ShelfKey::Tab(id))
            .unwrap()
    })
}

/// The shelf's own controls: Copy for AI and a drag carry the
/// editor's bytes for a ready row and nothing for one that is not; Restore
/// Clipboard uses the current Project; a click brings the document forward.
#[gpui::test]
fn the_shelf_copies_drags_restores_and_opens(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let ready = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Anna Petrova contract.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, ready);
    let pending = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Boris Ivanov wrote to Anna Petrova.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, pending, Some(&project));
    written(cx);
    let editor_copy = cx.update(|_, cx| {
        let view = tabs
            .read(cx)
            .tabs
            .get(ready)
            .unwrap()
            .view()
            .cloned()
            .unwrap();
        view.read(cx).text_for_ai(cx)
    });

    let shelf = open_shelf(cx);
    let index = |key: ShelfKey, cx: &mut VisualTestContext| {
        shelf
            .read_with(cx, |view, cx| {
                view.content(cx)
                    .documents
                    .iter()
                    .position(|d| d.key == key)
                    .unwrap()
            })
            .unwrap()
    };
    let ready_row = index(ShelfKey::Tab(ready), cx);
    let pending_row = index(ShelfKey::Tab(pending), cx);
    let label = shelf
        .read_with(cx, |view, cx| {
            crate::shelf::shelf_ui::row_label(&view.content(cx).documents[pending_row])
        })
        .unwrap();
    // The Project is named after its first document: masked too.
    assert_eq!(label, "memo, PERSON_1 contract, 1 left to review");
    let names_from = shelf
        .read_with(cx, |view, _| view.source_line().unwrap())
        .unwrap();
    assert!(!names_from.contains("Anna"), "{names_from}");

    // Not ready: no copy, no drag.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    shelf
        .update(cx, |view, window, cx| {
            view.copy(pending_row, window, cx);
            view.drag(pending_row, window, cx);
            assert!(view.rows().read(cx).dragged.is_none());
        })
        .unwrap();
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "before");

    // Ready: the editor's Copy for AI bytes, on the clipboard and in a drag.
    shelf
        .update(cx, |view, window, cx| {
            view.copy(ready_row, window, cx);
            view.drag(ready_row, window, cx);
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        editor_copy
    );
    let (dragged, file) = shelf
        .read_with(cx, |view, cx| view.rows().read(cx).dragged.clone().unwrap())
        .unwrap();
    assert_eq!(dragged, editor_copy);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), editor_copy);
    // Its file leaves under the Vault's neutral name, nothing of its title
    // (#1208).
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(ready, cx).unwrap());
    let share_name = vault(&tabs, cx).share_name(document.as_str()).unwrap();
    assert!(share_name.starts_with("Document "), "{share_name}");
    let name = file.file_name().unwrap().to_string_lossy().to_lowercase();
    for word in ["anna", "petrova", "contract"] {
        assert!(!name.contains(word), "{word} of the title left in {name}");
    }
    assert_eq!(
        file.file_name().unwrap().to_string_lossy(),
        format!("{share_name}.md")
    );

    // Restore Clipboard with the Project of the document used last.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 owes ORG_1; PERSON_9 is new.".into(),
    ));
    shelf
        .update(cx, |view, window, cx| {
            view.clipboard(crate::shelf::shelf_ui::ClipboardRow::Restore, window, cx)
        })
        .unwrap();
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "Anna Petrova owes Northwind Ltd; PERSON_9 is new."
    );
    assert!(crate::review::restored_clipboard::is_restored(
        &cx.read_from_clipboard().unwrap()
    ));

    // A click on the not-ready row brings its tab forward at its proposal.
    shelf
        .update(cx, |view, window, cx| view.open(pending_row, window, cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), pending);
    assert!(
        cx.update(|_, cx| !cx
            .windows()
            .iter()
            .any(|w| w.window_id() == shelf.window_id())),
        "the shelf closes"
    );
    assert_first_proposal_shown(&tabs, cx);
}

/// The active tab shows its earliest pending proposal in the popup.
fn assert_first_proposal_shown(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let view = tabs.read(cx).active_view().unwrap();
        let view = view.read(cx);
        let first = view
            .pii
            .review()
            .candidates()
            .iter()
            .map(|c| c.range.start)
            .min()
            .expect("a pending proposal");
        assert!(view.pii.popup().is_some(), "the proposal's popup is open");
        assert_eq!(view.editor.read(cx).cursor(), first);
    });
}
