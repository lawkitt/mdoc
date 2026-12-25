//! Every way in which the window hands a document's text to an AI: all of
//! them ask the Vault, which lets no name out that the Project knows. What
//! the Vault refuses is its own tests'; this is that each way asks.
//!
//! Not here, as they hand out text on purpose: Copy Markdown and Export
//! Markdown, a copied selection (`hand_copies.rs`), Export Project, and the
//! replies' and the clipboard's Restore. The connector has its own tests.
use super::*;
use crate::review::CopyForAi;
use crate::shelf::ShelfKey;
use mdoc_pii::Category::Person;

const EXITS: [&str; 10] = [
    "Copy for AI of the header",
    "Copy for AI of its menu",
    "Copy for AI of the menu bar",
    "the shortcut",
    "the palette",
    "Ask, Copy for AI",
    "the shelf's copy of an open document",
    "the shelf's copy of a stored one",
    "a drag of an open one from the shelf",
    "a drag of a stored one from the shelf",
];
const BEFORE: &str = "the clipboard before";

/// A letter in a Project with Anna Petrova replaced, by one of [`EXITS`]:
/// all it handed out, files' names too. `known`: somebody else in it is
/// known to the Project by then.
fn handed_out(cx: &mut TestAppContext, exit: usize, known: bool) -> String {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let narrow = exit == 5;
    cx.simulate_resize(size(px(if narrow { 600. } else { 1400. }), px(850.)));
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    let text = "Anna Petrova wrote to Boris Ivanov about the lease.";
    let names = [("Anna Petrova", Person)];
    if narrow {
        crate::workspace::tests::ai::project::set_preview(&tabs, cx, true);
    }
    let tab = open_applied(&tabs, cx, dir.path(), "Petrova.md", text, &names);
    let project = new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    wait(cx, 800);
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let stored = matches!(exit, 7 | 9);
    if stored {
        tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
        cx.run_until_parked();
    }
    let shelf = (exit >= 6).then(|| open_shelf(cx));
    if known {
        add_name(&vault(&tabs, cx), &project, Person, "Boris Ivanov");
        tabs.update(cx, |tabs, cx| tabs.project_names_changed(&project, cx));
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(BEFORE.into()));
    if !stored {
        let view = active(&tabs, cx);
        cx.update(|window, cx| window.focus(&view.read(cx).editor.read(cx).focus_handle(cx), cx));
        draw(cx);
    }
    let mut out = String::new();
    match exit {
        0 => click_toolbar(cx, "primary-share"),
        1 => more(cx, "more-copy-for-ai"),
        2 => cx.dispatch_action(CopyForAi),
        3 => cx.simulate_keystrokes("secondary-shift-c"),
        4 => {
            cx.simulate_keystrokes("secondary-k");
            cx.simulate_input("Copy for AI");
            draw(cx);
            cx.simulate_keystrokes("enter");
        }
        5 => {
            click_toolbar(cx, "header-ask");
            click_toolbar(cx, "ask-copy-for-ai");
        }
        _ => {
            let key = match stored {
                true => ShelfKey::Document(id),
                false => ShelfKey::Tab(tab),
            };
            let dragged = shelf.unwrap().update(cx, |shelf, window, cx| {
                let rows = &shelf.content(cx).documents;
                let row = rows.iter().position(|row| row.key == key).unwrap();
                match exit {
                    6 | 7 => shelf.copy(row, window, cx),
                    _ => shelf.drag(row, window, cx),
                }
                shelf.rows().update(cx, |rows, _| rows.dragged.take())
            });
            if let Some((text, file)) = dragged.unwrap() {
                let name = file.file_name().unwrap().to_string_lossy().into_owned();
                out = [name, text, std::fs::read_to_string(&file).unwrap()].join("\n");
            }
        }
    }
    wait(cx, 800);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    out + copied
        .filter(|copied| copied != BEFORE)
        .as_deref()
        .unwrap_or("")
}

#[gpui::test]
fn every_exit_hands_out_the_document_without_a_name(cx: &mut TestAppContext) {
    for (exit, name) in EXITS.into_iter().enumerate() {
        let out = handed_out(cx, exit, false);
        assert!(out.contains("PERSON_1 wrote to Boris"), "{name}: {out}");
        assert!(
            !out.contains("Anna") && !out.contains("Petrova"),
            "{name}: {out}"
        );
    }
}

#[gpui::test]
fn no_exit_hands_out_a_name_the_project_got_since(cx: &mut TestAppContext) {
    for (exit, name) in EXITS.into_iter().enumerate() {
        assert_eq!(handed_out(cx, exit, true), "", "{name}");
    }
}

/// Without the Vault's check each of them would.
#[gpui::test]
fn only_the_check_keeps_the_name_in(cx: &mut TestAppContext) {
    let _out = mdoc_vault::test_support::NoCheck::new();
    for (exit, name) in EXITS.into_iter().enumerate() {
        let out = handed_out(cx, exit, true);
        assert!(out.contains("Boris Ivanov"), "{name}: {out}");
    }
}
