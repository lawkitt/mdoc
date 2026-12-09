//! Live views behind the Vault tree: the ninth view's eviction writes the
//! edit first, and only an empty new document is dropped when left
//! (`LiveViews`).
use crate::workspace::saving::live_views::LIMIT;
use crate::workspace::tests::*;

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
