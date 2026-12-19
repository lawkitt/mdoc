//! Text the editor copies or moves keeps its names: a duplicated table row
//! and a paragraph dragged by its handle.
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

const TEXT: &str = "Anna Petrova met Northwind Traders Ltd.

The terms follow.

Northwind Traders Ltd pays.

| Who | For |
| --- | --- |
| Anna Petrova | Northwind Traders Ltd |
";

/// The text as Text draws it.
fn real(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    draw(cx);
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let editor = view.editor.read(cx);
        editor.display_text(0..editor.text().len())
    })
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        (cx.executor()).advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
    }
}

/// Duplicate the table row at `words`.
fn duplicate(view: &Entity<DocumentView>, words: &str, cx: &mut VisualTestContext) {
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| {
        let row = e.text().find(words).unwrap();
        e.set_cursor(row, cx);
    });
    draw(cx);
    cx.dispatch_action(mdoc_editor::EditTable(
        mdoc_editor::TableAction::DuplicateRow,
    ));
}

/// Drag the paragraph holding `words` by its handle, to `down` from the
/// middle of the one holding `by`.
fn drag(
    view: &Entity<DocumentView>,
    words: &str,
    by: &str,
    down: f32,
    cx: &mut VisualTestContext,
) -> String {
    draw(cx);
    let (from, to) = view.read_with(cx, |view, cx| {
        let e = view.editor.read(cx);
        let text = e.painted_bounds().unwrap();
        let at = |words: &str| {
            let place = e.local_offset_bounds(e.text().find(words).unwrap());
            text.origin.y + place.unwrap().center().y
        };
        let x = text.left() - px(15.);
        (gpui::point(x, at(words)), gpui::point(x, at(by) + px(down)))
    });
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_move(from, None, none);
    draw(cx);
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
    draw(cx);
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
    draw(cx);
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
    real(view, cx)
}

/// Keep the proposal at the first `words`.
fn keep(view: &Entity<DocumentView>, words: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find(words).unwrap();
        let review = view.pii.review_mut();
        let range = start..start + words.len();
        let id = (review.add_manual(&text, range.clone(), Person)).unwrap();
        review.keep(id, Some(range));
        view.review_changed(cx);
    });
    settle(cx);
}

fn to_review(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, _| view.pii.review().remaining())
}

#[gpui::test]
fn a_duplicated_row_and_a_dragged_paragraph_keep_their_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "contract.md",
        TEXT,
        &[
            ("Anna Petrova", Person),
            ("Northwind Traders Ltd", Organization),
        ],
    );
    let view = active(&tabs, cx);
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let replaced = editor.read_with(cx, |e, _| e.text().to_owned());
    assert!(!replaced.contains("Anna") && !replaced.contains("Northwind"));
    assert_eq!(real(&view, cx), TEXT);

    // Duplicate the row with names.
    let alias = replaced.rfind("| ---").unwrap() + "| --- | --- |\n| ".len();
    let row = replaced[alias..].lines().next().unwrap();
    duplicate(&view, row, cx);
    let row = "| Anna Petrova | Northwind Traders Ltd |\n";
    let doubled = format!("{TEXT}{row}");
    assert_eq!(real(&view, cx), doubled);
    editor.update_in(cx, |e, window, cx| e.undo_step(window, cx));
    assert_eq!(real(&view, cx), TEXT);
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(real(&view, cx), doubled);
    cx.simulate_keystrokes("secondary-z");

    // Drag the first paragraph below the third, then a paragraph back up.
    let moved = drag(&view, " met ", " pays.", 30., cx);
    assert_ne!(moved, TEXT);
    let place = |text: &str, words: &str| text.find(words).unwrap();
    assert!(
        place(&moved, "met Northwind Traders Ltd.") > place(&moved, "Northwind Traders Ltd pays.")
    );
    assert_eq!(moved.matches("Anna Petrova").count(), 2, "{moved}");
    assert_eq!(moved.matches("Northwind Traders Ltd").count(), 3, "{moved}");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(real(&view, cx), TEXT);
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(real(&view, cx), moved);
    // Up: the moved paragraph, to the second line's place.
    let back = drag(&view, " met ", "The terms", 30., cx);
    assert_ne!(back, moved);
    assert_eq!(back.matches("Anna Petrova").count(), 2, "{back}");
    assert_eq!(back.matches("Northwind Traders Ltd").count(), 3, "{back}");
}

/// A Keep goes with its own occurrence: moved, it stays kept; duplicated,
/// the copy is asked about.
#[gpui::test]
fn a_keep_moves_with_its_name_but_is_not_doubled(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "First.\n\nBoris Ivanov signed.\n\n| Who |\n| --- |\n| Anna Petrova |\n";
    open_applied(&tabs, cx, dir.path(), "kept.md", text, &[]);
    let view = active(&tabs, cx);
    keep(&view, "Boris Ivanov", cx);
    keep(&view, "Anna Petrova", cx);
    assert_eq!(to_review(&view, cx), 0);

    let moved = drag(&view, " signed.", "First.", -30., cx);
    assert!(moved.starts_with("Boris Ivanov signed."), "{moved}");
    settle(cx);
    assert_eq!(to_review(&view, cx), 0, "moved");

    duplicate(&view, "Anna Petrova", cx);
    settle(cx);
    assert_eq!(real(&view, cx).matches("Anna Petrova").count(), 2);
    assert_eq!(to_review(&view, cx), 1, "the copy");
}

/// Undo of a move, after its name was forgotten, puts the paragraph back
/// and changes no other text.
#[gpui::test]
fn undo_of_a_move_after_forget_leaves_other_text_alone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Jane Doe Foundation paid.\n\nJane Doe signed.";
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", text, &[]);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    keep(&view, "Jane Doe", cx);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    settle(cx);
    let replaced = "Jane Doe Foundation paid.\n\nPERSON_1 signed.";
    let content = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(content(cx), replaced);
    let jane = view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let id = crate::names::called(review, "PERSON_1").unwrap();
        review.identity(id).unwrap().key.clone()
    });
    drag(&view, " signed.", "Foundation", -30., cx);
    assert!(content(cx).starts_with("PERSON_1 signed."));
    tabs.update(cx, |tabs, cx| {
        tabs.forget_project_group(&project, &jane, cx)
    });
    settle(cx);
    view.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |e, cx| e.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    assert_eq!(content(cx), replaced);
}
