//! The menu bar shelf: what it lists and shows, and its controls. That
//! nothing leaves it that may not is `exits.rs`.
pub(super) mod menu_bar;
use super::*;
use crate::review::refusal::Readiness;
use crate::shelf::ShelfKey;
use mdoc_pii::Category::{Organization, Person};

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
        view.save_now(cx);
    });
    cx.run_until_parked();
    written(cx);
    // The edited paragraph's scan follows the typing pause.
    wait(cx, 1600);
    written(cx);
    assert_eq!(row_of(&tabs, id, cx).readiness, Readiness::Ready);
}

/// A kept name leaves as written, and the shelf, which anyone may look at,
/// shows nothing of it.
#[gpui::test]
fn a_kept_name_is_not_shown(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova met Clara Moss.";
    let names = [("Anna Petrova", Person), ("Clara Moss", Person)];
    let id = open_applied(&tabs, cx, dir.path(), "Clara Moss.md", text, &[]);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&names, cx);
        view.keep_shown("Clara Moss", cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    written(cx);
    let text = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned());
    assert_eq!(text, "PERSON_1 met Clara Moss.");
    let row = row_of(&tabs, id, cx);
    assert_eq!(row.readiness, Readiness::Ready);
    assert!(!row.title.contains("Clara"), "{}", row.title);
    assert!(row.preview.is_none());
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

/// Its controls: a row that may not leave copies nothing and opens at what
/// it asks about.
#[gpui::test]
fn the_shelf_shows_no_name_and_opens_a_row_at_its_question(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let anna = [("Anna Petrova", Person)];
    let text = "Anna Petrova met Northwind Ltd.";
    let contract = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Anna Petrova contract.md",
        text,
        &anna,
    );
    let project = new_project(&tabs, cx, contract);
    let boris = [("Boris Ivanov", Person)];
    let text = "Boris Ivanov wrote to Anna Petrova.";
    let memo = open_applied(&tabs, cx, dir.path(), "memo.md", text, &boris);
    move_tab(&tabs, cx, memo, Some(&project));
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(contract, window, cx));
    cx.run_until_parked();

    let shelf = open_shelf(cx);
    let (rows, names_from) = shelf
        .read_with(cx, |view, cx| {
            (view.content(cx).documents, view.source_line().unwrap())
        })
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(!names_from.contains("Anna"), "{names_from}");
    let row = rows.iter().position(|row| row.key == ShelfKey::Tab(memo));
    let row = row.unwrap();
    // The Project is named after its first document: masked too.
    let label = crate::shelf::shelf_ui::row_label(&rows[row]);
    assert!(label.contains("PERSON_1 contract"), "{label}");
    assert!(!label.contains("Anna"), "{label}");
    assert!(matches!(rows[row].readiness, Readiness::Not(_)));

    shelf
        .update(cx, |view, window, cx| {
            view.copy(row, window, cx);
            assert_eq!(view.copied(cx), None);
            view.open(row, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), memo);
    let windows = cx.update(|_, cx| cx.windows());
    assert!(windows.iter().all(|w| w.window_id() != shelf.window_id()));
    let view = active(&tabs, cx);
    view.read_with(cx, |view, cx| {
        assert!(view.pii.popup().is_some());
        let editor = view.editor.read(cx);
        assert!(editor.text()[editor.cursor()..].starts_with("Anna Petrova"));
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

/// An answer to a text that left by the clipboard reads its aliases, from
/// the shelf and from Edit; one that nothing sent reads nobody.
#[gpui::test]
fn the_clipboard_rows_replace_and_restore(cx: &mut TestAppContext) {
    use crate::shelf::shelf_ui::ClipboardRow::{Pseudonymize, Restore};
    use crate::workspace::ClipboardSource;
    for whole in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (tabs, cx) = boot(cx, Session::default());
        let anna = [("Anna Petrova", Person)];
        let tab = open_applied(
            &tabs,
            cx,
            dir.path(),
            "lease.md",
            "Anna Petrova signed.",
            &anna,
        );
        let project = new_project(&tabs, cx, tab);
        written(cx);
        let title = "lease".to_owned();
        let source = match whole {
            true => ClipboardSource::Project {
                id: project,
                name: title,
            },
            false => ClipboardSource::Tab { id: tab, title },
        };
        let shelf = open_shelf(cx);
        let run = |row, text: &str, cx: &mut VisualTestContext| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
            (shelf.update(cx, |view, window, cx| {
                view.choose(source.clone(), window, cx);
                view.clipboard(row, window, cx);
            }))
            .unwrap();
            cx.run_until_parked();
            cx.read_from_clipboard().unwrap()
        };
        let reply = "PERSON_1 agreed; PERSON_9 is new.";
        assert_eq!(run(Restore, reply, cx).text().unwrap(), reply);
        let sent = run(Pseudonymize, "Anna Petrova called.", cx);
        assert_eq!(sent.text().unwrap(), "PERSON_1 called.");
        let read = "Anna Petrova agreed; PERSON_9 is new.";
        let restored = run(Restore, reply, cx);
        assert_eq!(restored.text().unwrap(), read);
        assert!(crate::review::restored_clipboard::is_restored(&restored));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
        active(&tabs, cx).update_in(cx, |view, window, cx| {
            view.restore_clipboard(&crate::workspace::RestoreClipboard, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), read);
    }
}

/// #2258: a title that names somebody without a number yet shows none: the
/// next free one would be another person in the next row.
#[gpui::test]
fn a_title_shows_no_number_that_is_not_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let anna = [("Anna Petrova", Person)];
    let text = "Anna Petrova met Northwind Ltd.";
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "Daniel Petrova letter.md",
        text,
        &anna,
    );
    let label = crate::shelf::shelf_ui::row_label(&row_of(&tabs, letter, cx));
    assert!(
        !label.contains("PERSON_") && !label.contains("Daniel"),
        "{label}"
    );
}
