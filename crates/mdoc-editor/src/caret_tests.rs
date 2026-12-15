//! Caret and editing keys, run on any OS through the macOS keymap.
use super::*;
use gpui::Entity;

/// An editor on the macOS keymap, focused on `text` with the caret at `at`,
/// laid out once so wrapped rows are known.
fn mac_editor<'a>(
    cx: &'a mut gpui::TestAppContext,
    text: &str,
    at: usize,
) -> (Entity<EditorState>, &'a mut gpui::VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings(true)));
    let (editor, cx) = cx.add_window_view(EditorState::new);
    editor.update_in(cx, |e, window, cx| {
        e.set_text(text, cx);
        e.set_cursor(at, cx);
        e.focus(window, cx);
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    (editor, cx)
}

fn press(keys: &str, cx: &mut gpui::VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn selection(editor: &Entity<EditorState>, cx: &mut gpui::VisualTestContext) -> Range<usize> {
    editor.read_with(cx, |e, _| e.selected_range.clone())
}

fn text(editor: &Entity<EditorState>, cx: &mut gpui::VisualTestContext) -> String {
    editor.read_with(cx, |e, _| e.text().to_string())
}

#[gpui::test]
fn cmd_moves_and_cmd_backspace_stay_inside_a_table_cell(cx: &mut gpui::TestAppContext) {
    let source = "| one | two |\n| --- | --- |\n| red | blue |";
    let at = source.find("blue").unwrap() + 2;
    let (editor, cx) = mac_editor(cx, source, at);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    press("cmd-left", cx);
    let cell = source.find("blue").unwrap();
    assert_eq!(selection(&editor, cx), cell..cell);
    press("cmd-right", cx);
    assert_eq!(selection(&editor, cx), cell + 4..cell + 4);
    // ⌘⌫ deletes back to the cell's start only, keeping the pipes.
    press("cmd-backspace", cx);
    assert_eq!(
        text(&editor, cx),
        "| one | two |\n| --- | --- |\n| red |  |"
    );
}

#[gpui::test]
fn cmd_backspace_at_a_cell_start_keeps_the_cells(cx: &mut gpui::TestAppContext) {
    let source = "| one | two |\n| --- | --- |\n| red | blue |";
    let at = source.find("blue").unwrap();
    let (editor, cx) = mac_editor(cx, source, at);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    press("cmd-backspace", cx);
    assert_eq!(text(&editor, cx), source);
}

/// A drag to the end of a formatted word takes its hidden closing marker
/// along; formatting it then must nest, not cross the pairs (zorite-editor
/// e473b3c, 69cc960).
#[gpui::test]
fn formatting_a_selection_with_a_dangling_hidden_marker_nests(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    for (source, selected, key, after) in [
        ("a **bold** b", "bold**", "cmd-u", "a **<u>bold</u>** b"),
        (
            "a <u>word</u> b",
            "word</u>",
            "cmd-b",
            "a <u>**word**</u> b",
        ),
        ("a <u>word</u> b", "<u>word", "cmd-i", "a <u>*word*</u> b"),
        ("a **bold** b", "bold** ", "cmd-u", "a **<u>bold</u>** b"),
        (
            "<https://example.com>",
            "<https://example.com>",
            "cmd-b",
            "**<https://example.com>**",
        ),
    ] {
        let start = source.find(selected).unwrap();
        editor.update(cx, |e, cx| {
            e.set_text(source, cx);
            e.set_selection(start..start + selected.len(), cx);
        });
        press(key, cx);
        assert_eq!(text(&editor, cx), after);
    }
}

/// Up from below a code block aims into the box's bottom pad, past the code
/// line's row; it must keep the column, not jump to the line's start
/// (zorite-editor f38fd45).
#[gpui::test]
fn up_from_below_a_code_block_keeps_the_column(cx: &mut gpui::TestAppContext) {
    let source = "```\nabcdefgh\n```\nwxyz";
    let (editor, cx) = mac_editor(cx, source, source.len() - 1);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    press("up", cx);
    let code = source.find("abcdefgh").unwrap();
    let at = selection(&editor, cx).start;
    assert!(
        (code + 1..code + 8).contains(&at),
        "Up landed at {at}, not inside the code line"
    );
}
