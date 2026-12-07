//! A name forgotten from the names list keeps its replaced occurrences
//! through Undo and Redo (#1698; Codex on #1708): a Redo past its
//! replacement knows the occurrence again, so a travel's render can keep
//! it replaced and the document saves it under that name.
use super::*;
use mdoc_pii::Category::Person;

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
}

/// The text and its replaced occurrences' aliases as the review tracks them.
fn shown(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> (String, Vec<String>) {
    view.read_with(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let replaced = (view.pii.review().applied().iter())
            .map(|applied| text[applied.range.clone()].to_string())
            .collect();
        (text, replaced)
    })
}

#[gpui::test]
fn a_name_forgotten_here_is_known_again_after_undo_and_redo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    // Marked and replaced in the Project: the move's reload starts its
    // history.
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", "Ann met Bob.", &[]);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = view_of(&tabs, cx, tab);
    for words in ["Ann", "Bob"] {
        view.update_in(cx, |view, window, cx| {
            let start = view.editor.read(cx).text().find(words).unwrap();
            view.editor.update(cx, |editor, cx| {
                editor.set_selection(start..start + words.len(), cx)
            });
            view.add_manual_candidate(Some(Person), window, cx);
        });
        cx.run_until_parked();
    }
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    settle(cx);
    let both = || {
        (
            "PERSON_1 met PERSON_2.".to_string(),
            vec!["PERSON_1".to_string(), "PERSON_2".to_string()],
        )
    };
    assert_eq!(shown(&view, cx), both());
    let bob = view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let id = review.identity_by_alias("PERSON_2").unwrap();
        review.identity(id).unwrap().key.clone()
    });
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_identity(&project, &bob, cx)
    });
    settle(cx);

    // Undo back past the replacement (the move into the Project is a
    // step too). The desktop on the wave renders no forgotten name after
    // a travel yet; a2 does (`render_after_travel`).
    for _ in 0..4 {
        if shown(&view, cx).0 == "Ann met Bob." {
            break;
        }
        view.update_in(cx, |view, window, cx| {
            view.editor
                .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
        });
        cx.run_until_parked();
    }
    assert_eq!(shown(&view, cx).0, "Ann met Bob.");
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.redo(&mdoc_editor::Redo, window, cx))
    });
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), both(), "Redo knows Bob's occurrence");

    // Side by Side shows its alias in the original too (Codex on #1715).
    view.update_in(cx, |view, window, cx| view.toggle_compare(window, cx));
    cx.run_until_parked();
    let original = cx.update(|_, cx| {
        let view = view.read(cx);
        view.compare.as_ref().unwrap().original_text().to_owned()
    });
    assert_eq!(original, "Ann met PERSON_2.");
}
