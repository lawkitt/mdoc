//! The palette: going to a heading keeps the document's Undo history.
use super::*;

/// Choosing a heading in the palette moves the caret to its line, leaving
/// Undo as it was.
#[gpui::test]
fn palette_goes_to_a_heading(cx: &mut TestAppContext) {
    cx.update(crate::workspace::bind_keys);
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1100.), px(600.)));
    let view = active(&tabs, cx);
    let filler = "Paragraph text.\n\n".repeat(60);
    let text = format!("# Overview\n\n{filler}## Termination clause\n\n{filler}## Fees\n");
    view.update_in(cx, |view, _, cx| {
        view.editor.update(cx, |e, cx| e.set_text(&text, cx));
        view.editor.update(cx, |e, cx| e.set_cursor(text.len(), cx));
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.focus_active(window, cx));
    draw(cx);
    // One typed character is the Undo step to keep.
    cx.simulate_input("x");
    draw(cx);
    cx.simulate_keystrokes("secondary-k");
    draw(cx);
    cx.simulate_input("termination");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    draw(cx);
    let target = text.find("## Termination").unwrap();
    cx.update(|_, cx| assert_eq!(view.read(cx).editor.read(cx).cursor(), target));
    // Undo still removes the typed character and nothing else.
    cx.dispatch_action(mdoc_editor::Undo);
    draw(cx);
    cx.update(|_, cx| assert_eq!(view.read(cx).editor.read(cx).text(), text));
}
