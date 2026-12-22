//! Live views behind the Vault tree: the ninth view's eviction writes the
//! edit first, and only an empty new document is dropped when left
//! (`LiveViews`).
use crate::workspace::saving::live_views::LIMIT;
use crate::workspace::tests::*;
use mdoc_store::document_id::VaultId;

/// Switching away from a plain click must not include the old document
/// when extending and deleting a range in Unfiled (#2060).
#[gpui::test]
fn deleting_a_range_after_switching_keeps_the_previous_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    open_notes(&tabs, cx, dir.path(), &["letter", "notes", "draft"]);
    let vault = vault(&tabs, cx);
    let mut docs = vault.documents_in(None);
    docs.sort_by_key(|d| (std::cmp::Reverse(d.created), d.id.clone()));
    let [previous, current, next] = &docs[..] else {
        unreachable!()
    };
    tabs.update_in(cx, |w, window, cx| {
        w.open_vault_document(VaultId::parse(&current.id).unwrap(), window, cx);
        w.tree.choose(&previous.id);
        w.open_from_tree(VaultId::parse(&previous.id).unwrap(), window, cx);
        w.switch_document(false, window, cx);
        w.confirm_switcher(window, cx);
        window.focus(&w.tree_landing(cx).unwrap(), cx);
        w.tree_extend(1, window, cx);
        w.tree_delete_focused(window, cx);
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(vault.document(&previous.id).is_ok());
    for deleted in [current, next] {
        assert!(matches!(
            vault.document(&deleted.id),
            Err(mdoc_vault::VaultError::NotFound { .. })
        ));
    }
}

fn live(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        w.tabs
            .iter()
            .filter(|tab| !w.is_placeholder(tab, cx))
            .count()
    })
}

#[gpui::test]
fn the_ninth_view_evicts_the_least_recent_after_its_autosave(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    let [first] = open_notes(&tabs, cx, dir.path(), &["first"])[..] else {
        unreachable!()
    };
    let document = document_of(&tabs, first, cx);
    cx.simulate_input("edited ");
    cx.run_until_parked();
    let names: Vec<String> = (2..=LIMIT).map(|i| format!("n{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    open_notes(&tabs, cx, dir.path(), &names);
    assert_eq!(live(&tabs, cx), LIMIT);
    cx.update(|_, cx| assert!(tabs.read(cx).tabs.contains(first), "eight stay"));
    // The ninth: the first, viewed least recently, goes once written.
    open_notes(&tabs, cx, dir.path(), &["ninth"]);
    assert_eq!(live(&tabs, cx), LIMIT);
    cx.update(|_, cx| assert!(!tabs.read(cx).tabs.contains(first)));
    let saved = vault(&tabs, cx).document(&document).unwrap().markdown;
    assert_eq!(saved, "edited first text");
}

#[gpui::test]
fn an_empty_new_document_is_dropped_when_left(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    let [note] = open_notes(&tabs, cx, dir.path(), &["a"])[..] else {
        unreachable!()
    };
    let blank = tabs.update_in(cx, |w, window, cx| w.new_tab(window, cx));
    cx.run_until_parked();
    tabs.update_in(cx, |w, window, cx| w.activate(note, window, cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!tabs.read(cx).tabs.contains(blank)));
    // Typed into, it is a document and stays.
    let typed = tabs.update_in(cx, |w, window, cx| w.new_tab(window, cx));
    cx.run_until_parked();
    cx.simulate_input("words");
    cx.run_until_parked();
    cx.dispatch_action(Close);
    cx.run_until_parked();
    cx.update(|_, cx| assert!(tabs.read(cx).tabs.contains(typed)));
}
