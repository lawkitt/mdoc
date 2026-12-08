//! A name forgotten from the names list while its document stays open
//! leaves every surface (#1732, P2 4 on the desktop): the wording a
//! selected mention reads, the decision labels and the hidden-field chooser
//! show its alias, never the in-memory original.
use super::*;
use mdoc_pii::Category::Person;
use std::sync::Arc;

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn a_forgotten_name_shows_its_alias_on_every_surface(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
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
    let shown = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            let strings = |w: Vec<Arc<str>>| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
            let review = view.pii.review();
            let chooser: Vec<String> = (review.applied().iter())
                .filter_map(|a| view.hidden_applied_label(a.id))
                .collect();
            (
                strings(view.applied_wordings_shown(cx)),
                strings(view.applied_labels()),
                chooser,
            )
        })
    };
    assert_eq!(
        shown(cx),
        (
            vec!["Bob".into(); 2],
            vec!["Bob".into(); 2],
            vec!["Person · Bob".into()]
        ),
        "before"
    );
    let bob = view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let id = crate::names::called(review, "PERSON_1").unwrap();
        review.identity(id).unwrap().key.clone()
    });

    tabs.update(cx, |tabs, cx| tabs.forget_project_group(&project, &bob, cx));
    settle(cx);

    // The panel drops a forgotten name's row, so no popup opens on it; the
    // wording a selected mention reads, the labels and the chooser show its
    // alias.
    let (selected, labels, chooser) = shown(cx);
    assert_eq!(selected, ["PERSON_1"], "a selected mention's wording");
    assert_eq!(labels, ["PERSON_1"; 2], "the decision labels");
    assert_eq!(chooser, ["Person · PERSON_1"], "the hidden-field chooser");
}
