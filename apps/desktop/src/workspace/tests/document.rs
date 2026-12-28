//! The document view through the window: decision history, imports and
//! notes, each in its own file.
pub(super) mod decision_history;
pub(super) mod import_flow;
pub(super) mod notes;

use super::*;
use crate::document::ReadingView;

#[gpui::test]
fn document_views_by_keyboard(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    let view = active(&tabs, cx);
    cx.simulate_input("A letter");
    click_toolbar(cx, "header-more");
    key(cx, "escape");
    for (tabs, press, expected) in [
        ("tab tab", "enter", ReadingView::ForAi),
        ("shift-tab", "space", ReadingView::Text),
    ] {
        key(cx, tabs);
        cx.simulate_keystrokes(press);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(press).unwrap(),
        });
        cx.run_until_parked();
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.reading_view()), expected);
    }
}

/// #2267: a click on the blank page beside the text goes to that line, and
/// what is typed next goes there.
#[gpui::test]
fn a_click_beside_the_text_goes_to_its_line(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = active(&tabs, cx);
    cx.simulate_input("One.\nTwo.\nThree.");
    for (right, is) in [
        (true, "One.\nTwo.X\nThree."),
        (false, "One.\nXTwo.X\nThree."),
    ] {
        draw(cx);
        let text = view.read_with(cx, |view, cx| {
            view.editor.read(cx).painted_bounds().unwrap()
        });
        let x = match right {
            true => text.right() + px(30.),
            false => text.left() - px(30.),
        };
        cx.simulate_click(gpui::point(x, text.center().y), Default::default());
        draw(cx);
        cx.simulate_input("X");
        let now = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned());
        assert_eq!(now, is);
    }
}

/// #2267: For AI takes no typing, but Undo and Redo work on what was
/// replaced there.
#[gpui::test]
fn undo_and_redo_work_on_for_ai(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    let view = active(&tabs, cx);
    cx.simulate_input("Anna Petrova left.");
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&[("Anna Petrova", mdoc_pii::Category::Person)], cx);
        view.show_reading_view(ReadingView::ForAi, window, cx);
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
    });
    let text = |cx: &mut VisualTestContext| {
        wait(cx, 800);
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(text(cx), "PERSON_1 left.");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(cx), "Anna Petrova left.");
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(text(cx), "PERSON_1 left.");
}
