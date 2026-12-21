//! The menu bar shelf's list and handoff: what it lists from the
//! window's tabs and the Vault, and that nothing leaves it unless the
//! Vault's outbound check finds it ready.
pub(super) mod menu_bar;
use super::*;
use crate::shelf::{Readiness, ShelfExports, ShelfKey};
use mdoc_pii::Category::{Organization, Person};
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
    // and hand out nothing.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    shelf
        .update(cx, |view, window, cx| {
            view.copy(index, window, cx);
            view.drag(index, window, cx);
            assert!(view.rows().read(cx).dragged.is_none());
            assert_eq!(view.copied(cx), None);
            assert_eq!(
                view.content(cx).documents[index].readiness,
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

/// #1429: an Unfiled tab's Keep is enough, and its row shows nothing of
/// the kept text: its share name for the title ("Clara Moss.md"), and no
/// preview. A scan still finding proposals after an edit keeps a tab from
/// leaving the shelf (#263).
#[gpui::test]
fn a_kept_name_leaves_unshown_and_a_scan_in_flight_holds_a_tab(cx: &mut TestAppContext) {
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
        // Kept as the card's Keep keeps it.
        view.pii.review_mut().keep_mentions([(clara, 17..27)]);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    written(cx);
    let kept = row_of(&tabs, id, cx);
    assert_eq!(
        cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned()),
        "PERSON_1 met Clara Moss."
    );
    assert_eq!(kept.readiness, Readiness::Ready);
    assert!(
        kept.text_for_ai()
            .unwrap()
            .contains("PERSON_1 met Clara Moss.")
    );
    assert!(!kept.title.contains("Clara"), "{}", kept.title);
    assert!(
        kept.preview.is_none(),
        "the preview would show the kept name"
    );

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
    assert!(label.contains("PERSON_1 contract"), "{label}");
    assert!(!label.contains("Anna"), "{label}");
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

/// A stored document reopened and not edited lists with when the Vault
/// last wrote it, as its stored row did, not 1 Jan 1970 (#1433 native
/// check).
#[gpui::test]
fn a_reopened_unedited_document_keeps_its_stored_time(cx: &mut TestAppContext) {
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
    new_project(&tabs, cx, letter);
    apply_all(&tabs, cx);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    close(&tabs, letter, cx);
    let edited = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| tabs.read(cx).shelf_documents(cx))
            .into_iter()
            .map(|row| row.edited)
            .collect::<Vec<_>>()
    };
    let stored = edited(cx);
    assert_eq!(stored.len(), 1);

    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    cx.run_until_parked();
    let listed = edited(cx);
    assert_eq!(listed.len(), 1, "the tab's row, in place of the stored one");
    assert_eq!(listed, stored);
}

/// Review of #2014, findings 1 and 4: the shelf's Pseudonymize goes through
/// the exit that checks it and records what it carried, and Restore, the
/// shelf's and Edit's, reads by the records: an alias no exit carried
/// restores no one, one an exit carried names its person.
#[gpui::test]
fn the_clipboard_rows_go_through_the_exits(cx: &mut TestAppContext) {
    use crate::shelf::shelf_ui::ClipboardRow::{Pseudonymize, Restore};
    use crate::workspace::ClipboardSource;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let ready = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, ready);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(ready, cx).unwrap());
    let records =
        |cx: &mut VisualTestContext| (vault(&tabs, cx).records(document.as_str()).unwrap()).len();
    let shelf = open_shelf(cx);
    let tab = ClipboardSource::Tab {
        id: ready,
        title: "lease".into(),
    };
    let whole = ClipboardSource::Project {
        id: project.clone(),
        name: "lease".into(),
    };
    let run = |source: &ClipboardSource, row, text: &str, cx: &mut VisualTestContext| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
        let source = source.clone();
        (shelf.update(cx, |view, window, cx| {
            view.choose(source, window, cx);
            view.clipboard(row, window, cx);
        }))
        .unwrap();
        cx.run_until_parked();
        cx.read_from_clipboard().unwrap().text().unwrap()
    };
    let reply = "PERSON_1 agreed.";
    for source in [&tab, &whole] {
        assert_eq!(run(source, Restore, reply, cx), reply, "{source:?}");
    }
    let view = active(&tabs, cx);
    let edit_restore = |cx: &mut VisualTestContext| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
        view.update_in(cx, |view, window, cx| {
            view.restore_clipboard(&crate::workspace::RestoreClipboard, window, cx)
        });
        cx.run_until_parked();
        cx.read_from_clipboard().unwrap().text().unwrap()
    };
    assert_eq!(edit_restore(cx), reply, "Edit › Restore Clipboard");
    // A known word left written out: refused from either source, nothing
    // written, nothing recorded.
    let partly = "Anna Petrova called. ANNA said Petrova will pay.";
    for source in [&tab, &whole] {
        assert_eq!(run(source, Pseudonymize, partly, cx), partly, "{source:?}");
    }
    assert_eq!(records(cx), 0);
    // Replaced with the Project's names: checked, but no document carries
    // it, so nothing records it. A reply to it restores no one until Who
    // is names its alias.
    let called = run(&whole, Pseudonymize, "Anna Petrova called.", cx);
    assert_eq!(called, "PERSON_1 called.");
    assert_eq!(records(cx), 0);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&crate::workspace::PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    let page = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
            (page.id().to_string(), page.restored().text.clone())
        })
    };
    let (id, text) = page(cx);
    assert_eq!(text, reply);
    let choices = vault(&tabs, cx).reply_choices(&id, "PERSON_1").unwrap();
    let anna = (choices.into_iter())
        .find(|choice| choice.wording == "Anna Petrova")
        .unwrap()
        .name;
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_alias_menu(id, "PERSON_1".into(), gpui::Point::default(), window, cx);
        tabs.choose_alias_name(anna, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(page(cx).1, "Anna Petrova agreed.");
    // Replaced from the tab: recorded, so its alias restores Anna.
    let called = run(&tab, Pseudonymize, "Anna Petrova called.", cx);
    assert_eq!(called, "PERSON_1 called.");
    assert_eq!(records(cx), 1);
    for source in [&tab, &whole] {
        assert_eq!(run(source, Restore, reply, cx), "Anna Petrova agreed.");
    }
    assert_eq!(edit_restore(cx), "Anna Petrova agreed.");
}
