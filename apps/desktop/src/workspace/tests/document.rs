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
