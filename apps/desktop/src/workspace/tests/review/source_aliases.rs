//! Replace with alias from a source-pane selection (#1562): offered only
//! where the Markdown holds the text exactly; several places are marked
//! once or all only by the user's pick.
use super::source_copies::{find_names, imported};
use crate::workspace::tests::*;

/// Select the whole Original: the items its right-click menu adds.
fn items(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<gpui_pdf::SelectionItem> {
    let pdf = cx.update(|_, cx| view.read(cx).preview.pdf().cloned().unwrap());
    pdf.update(cx, |pdf, cx| pdf.select_all(cx));
    cx.run_until_parked();
    cx.update(|_, cx| pdf.read(cx).selection_items(cx))
}

/// Choose Replace with alias from the Original's menu.
fn replace(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    let items = items(view, cx);
    assert_eq!(items.len(), 1, "offered");
    assert_eq!(items[0].label.as_ref(), "Replace with alias");
    cx.update(|window, cx| (items[0].run)(window, cx));
    cx.run_until_parked();
}

/// The pending proposals, as the text each covers and where.
fn proposed(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<(String, usize)> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let text = view.editor.read(cx).text();
        (view.pii.review().candidates().iter())
            .map(|c| (text[c.range.clone()].to_owned(), c.range.start))
            .collect()
    })
}

/// Type `typed` at the end of the Markdown and let its edit scan, which
/// finds nothing, settle.
fn type_at_end(view: &Entity<DocumentView>, cx: &mut VisualTestContext, typed: &str) {
    *crate::review::TEST_SCAN.lock().unwrap() = Some(|_| Vec::new());
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let end = editor.read_with(cx, |e, _| e.text().trim_end().len());
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| e.set_selection(end..end, cx));
    cx.simulate_input(typed);
    wait(cx, 1600);
    wait(cx, 1600);
}

/// Done when: a unique place is marked from the Original, and the item is
/// absent once the Markdown no longer holds the text.
#[gpui::test]
fn a_unique_place_is_marked_and_no_place_offers_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = imported(&tabs, cx, dir.path(), "note.pdf", "Ann Lee");
    find_names(&view, cx, &[]);
    assert!(proposed(&view, cx).is_empty());
    let at = cx.update(|_, cx| {
        view.read(cx)
            .editor
            .read(cx)
            .text()
            .find("Ann Lee")
            .unwrap()
    });
    replace(&view, cx);
    assert_eq!(proposed(&view, cx), [("Ann Lee".into(), at)]);

    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    assert!(
        items(&view, cx).is_empty(),
        "the Markdown holds an alias there"
    );
}

/// Done when: repeated text is marked once or throughout only by the
/// user's pick, Cancel changes nothing, and the same name kept elsewhere is
/// not given the picked one's alias (it may be someone else).
#[gpui::test]
fn repeats_are_marked_once_or_all_only_by_choice(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = imported(&tabs, cx, dir.path(), "note.pdf", "Ann Lee");
    find_names(&view, cx, &[]);
    type_at_end(&view, cx, " met Ann Lee.");
    let markdown = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned());
    assert!(
        markdown.trim_end().ends_with("Ann Lee met Ann Lee."),
        "{markdown:?}"
    );
    let (first, second) = (
        markdown.find("Ann Lee").unwrap(),
        markdown.rfind("Ann Lee").unwrap(),
    );

    replace(&view, cx);
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(proposed(&view, cx).is_empty(), "Cancel marks nothing");

    replace(&view, cx);
    cx.simulate_prompt_answer(&format!(
        "2. {}Ann Lee met \u{201c}Ann Lee\u{201d}.",
        &markdown[..first]
    ));
    cx.run_until_parked();
    assert_eq!(
        proposed(&view, cx),
        [("Ann Lee".into(), second)],
        "that one only"
    );
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    let text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| view.read(cx).editor.read(cx).text().trim_end().to_owned())
    };
    assert!(
        text(cx).ends_with("Ann Lee met PERSON_1."),
        "the other stays as written"
    );

    // The first is someone else: marked later, it takes an alias of its own
    // through the popup's assignment to a new identity.
    replace(&view, cx);
    assert_eq!(proposed(&view, cx), [("Ann Lee".into(), first)]);
    view.update(cx, |view, cx| {
        view.split_mention(first..first + "Ann Lee".len(), cx)
    });
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    assert!(text(cx).ends_with("PERSON_2 met PERSON_1."), "{}", text(cx));

    // A new document: All marks every place.
    let view = imported(&tabs, cx, dir.path(), "other.pdf", "Bo Park");
    find_names(&view, cx, &[]);
    type_at_end(&view, cx, " met Bo Park.");
    replace(&view, cx);
    cx.simulate_prompt_answer("All 2");
    cx.run_until_parked();
    assert_eq!(
        proposed(&view, cx)
            .into_iter()
            .map(|(t, _)| t)
            .collect::<Vec<_>>(),
        ["Bo Park", "Bo Park"]
    );
}

/// Done when: a pick made after the text changed under the open dialog
/// marks nothing.
#[gpui::test]
fn a_pick_after_the_text_changed_marks_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = imported(&tabs, cx, dir.path(), "note.pdf", "Ann Lee");
    find_names(&view, cx, &[]);
    type_at_end(&view, cx, " met Ann Lee.");
    let markdown = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned());
    let first = markdown.find("Ann Lee").unwrap();
    replace(&view, cx);
    // Meanwhile the user edits before the places.
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| e.set_selection(first..first, cx));
    cx.simulate_input("Bo ");
    cx.simulate_prompt_answer(&format!(
        "1. {}\u{201c}Ann Lee\u{201d} met Ann Lee.",
        &markdown[..first]
    ));
    cx.run_until_parked();
    assert!(proposed(&view, cx).is_empty(), "nothing marked");
}
