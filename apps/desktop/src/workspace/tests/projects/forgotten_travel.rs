//! A name forgotten from the names list stays replaced through Undo, Redo
//! and Undo again (#1698; Codex on #1708 and #1715): each travel's render
//! puts its alias back, the document saves Ready, and reopened it keeps
//! the occurrence under the forgotten name.
use super::*;
use mdoc_pii::Category::Person;

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
}

fn text_of(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
}

/// The names its replaced occurrences save under.
fn saved_names(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let saved = view.pii.review().save_names(&text).unwrap();
        saved.applied.iter().map(|a| a.name.name.clone()).collect()
    })
}

fn travel(view: &Entity<DocumentView>, cx: &mut VisualTestContext, undo: bool) {
    view.update_in(cx, |view, window, cx| {
        view.editor.update(cx, |editor, cx| match undo {
            true => editor.undo(&mdoc_editor::Undo, window, cx),
            false => editor.redo(&mdoc_editor::Redo, window, cx),
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_name_forgotten_here_stays_replaced_through_undo_redo_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    // Replaced in the Project: the move's reload starts its history.
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", "Ann met Bob.", &[]);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let start = view.editor.read(cx).text().find("Bob").unwrap();
        view.editor
            .update(cx, |editor, cx| editor.set_selection(start..start + 3, cx));
        view.add_manual_candidate(Some(Person), window, cx);
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    settle(cx);
    assert_eq!(text_of(&view, cx), "Ann met PERSON_1.");
    let bob = view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let id = review.identity_by_alias("PERSON_1").unwrap();
        review.identity(id).unwrap().key.clone()
    });
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &bob, cx)
    });
    settle(cx);

    travel(&view, cx, true);
    assert_eq!(text_of(&view, cx), "Ann met PERSON_1.", "Undo");
    travel(&view, cx, false);
    assert_eq!(text_of(&view, cx), "Ann met PERSON_1.", "Redo");
    assert_eq!(
        saved_names(&view, cx),
        std::slice::from_ref(&bob),
        "Redo knows it"
    );
    travel(&view, cx, true);
    assert_eq!(text_of(&view, cx), "Ann met PERSON_1.", "Undo again");
    assert_eq!(saved_names(&view, cx), std::slice::from_ref(&bob));

    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(tab, window, cx));
    cx.run_until_parked();
    let store = vault(&tabs, cx);
    assert!(store.readiness(document.as_str()).unwrap().is_ready());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    settle(cx);
    let reopened = active(&tabs, cx);
    assert_eq!(text_of(&reopened, cx), "Ann met PERSON_1.");
    assert_eq!(saved_names(&reopened, cx), [bob]);
}
