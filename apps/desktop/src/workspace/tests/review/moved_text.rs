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

/// The text with each name's own wording back in its place.
fn real(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = view.read(cx);
        let mut text = view.editor.read(cx).text().to_owned();
        for name in view.pii.review().applied().iter().rev() {
            assert_eq!(text[name.range.clone()], *name.step.after);
            text.replace_range(name.range.clone(), name.step.original());
        }
        text
    })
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
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| {
        let row = e.text().rfind("| ---").unwrap() + "| --- | --- |\n| ".len();
        e.set_cursor(row, cx);
    });
    draw(cx);
    cx.dispatch_action(mdoc_editor::EditTable(
        mdoc_editor::TableAction::DuplicateRow,
    ));
    let row = "| Anna Petrova | Northwind Traders Ltd |\n";
    let doubled = format!("{TEXT}{row}");
    assert_eq!(real(&view, cx), doubled);
    editor.update_in(cx, |e, window, cx| e.undo_step(window, cx));
    assert_eq!(real(&view, cx), TEXT);
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(real(&view, cx), doubled);
    cx.simulate_keystrokes("secondary-z");

    // Drag the first paragraph below the third, then a paragraph back up.
    let drag = |words: &str, below: &str, cx: &mut VisualTestContext| {
        draw(cx);
        let (from, to) = editor.read_with(cx, |e, _| {
            let text = e.painted_bounds().unwrap();
            let at = |words: &str| {
                let place = e.local_offset_bounds(e.text().find(words).unwrap());
                text.origin.y + place.unwrap().center().y
            };
            let x = text.left() - px(15.);
            (
                gpui::point(x, at(words)),
                gpui::point(x, at(below) + px(30.)),
            )
        });
        let none = gpui::Modifiers::none();
        cx.simulate_mouse_move(from, None, none);
        draw(cx);
        cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
        draw(cx);
        cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
        draw(cx);
        cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
        draw(cx);
        real(&view, cx)
    };
    let moved = drag(" met ", " pays.", cx);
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
    let back = drag(" met ", "The terms", cx);
    assert_ne!(back, moved);
    assert_eq!(back.matches("Anna Petrova").count(), 2, "{back}");
    assert_eq!(back.matches("Northwind Traders Ltd").count(), 3, "{back}");
}
