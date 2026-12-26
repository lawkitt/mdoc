//! Saving: a save with proposals pending here, and the session writer and
//! the live views in their own files.
pub(super) mod live_views;
pub(super) mod session_writer;
use super::*;

/// Pending proposals never block a save, and saving never applies them: the
/// file gets the text as it stands and the proposals stay pending.
#[gpui::test]
fn saving_with_pending_proposals_writes_the_text_and_keeps_them(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pending.md");
    let source = "Anna Petrova met Northwind Traders Ltd.";
    std::fs::write(&path, source).unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path.clone()], window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Anna Petrova", mdoc_pii::Category::Person)], cx);
        view.editor.update(cx, |editor, cx| {
            editor.replace_range(source.len()..source.len(), "\n\nA note.", cx)
        });
        view.save_now(cx);
    });
    cx.run_until_parked();
    let document = view.read_with(cx, |view, _| view.session.document.vault.clone().unwrap());
    let vault = cx.update(|_, cx| tabs.read(cx).opened_vault().unwrap());
    assert_eq!(
        vault.document(document.as_str()).unwrap().markdown,
        format!("{source}\n\nA note.")
    );
    view.read_with(cx, |view, _| assert_eq!(view.pii.shown().asked(), 1));
}
