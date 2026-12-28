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

/// Marks never show, so no key may leave half of one behind or lose the
/// block it makes (#1436). `|` is the caret, or the two ends of a selection.
#[gpui::test]
fn editing_beside_hidden_marks_keeps_them_whole(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    for (source, keys, after) in [
        ("x [ab](u)| y", "backspace", "x [a](u) y"),
        ("x [a](u)| y", "backspace", "x  y"),
        ("a\\.| b", "backspace", "a b"),
        ("a\n\n## |Title", "backspace", "a\n\nTitle"),
        ("a\n\n## |Title", "enter", "a\n\n\n\n## Title"),
        ("**a|b** c", "enter", "**a**\n\n**b** c"),
        ("x **a|b** c|d", "backspace", "x **a**d"),
        ("**a|b**\n\n## T|itle", "backspace", "**a**itle"),
        ("a|b\n\n```\nx|y\nz\n```", "backspace", "ay\nz"),
        ("a\n\n```\nx|\n```\n\nb", "delete", "a\n\n```\nx\n```\n\nb"),
        ("a **xy** |b", "left z", "a **xyz** b"),
        ("**one|**\n\ntwo", "delete", "**one**two"),
        ("one\n\n**|two**", "backspace", "one**two**"),
        ("[a|b](u)", "right x", "[ab](u)x"),
        ("a `b|c`", "right x", "a `bc`x"),
        ("**[a|b](u)**", "right x", "**[ab](u)x**"),
    ] {
        let from = source.find('|').unwrap();
        let one = source.replacen('|', "", 1);
        let to = one.find('|').unwrap_or(from);
        let clean = one.replacen('|', "", 1);
        editor.update(cx, |e, cx| {
            e.set_text(&clean, cx);
            e.set_selection(from..to, cx);
        });
        press(keys, cx);
        assert_eq!(text(&editor, cx), after, "{source:?} {keys}");
    }
}

/// Clear Formatting keeps the words, links and the format of what is not
/// selected, and leaves no stray mark.
#[gpui::test]
fn clearing_formatting_keeps_the_rest_formatted(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    for (source, after) in [
        ("x **a|b** y", "x ab y"),
        ("**a |b| c**", "**a** b **c**"),
        ("**a *b |c* d| e**", "**a *b*** c d **e**"),
        ("**a|b**\n\n- *c|d*", "**a**b\n\n- c*d*"),
        ("**a [b|c|](u) d**", "**a** [bc](u) **d**"),
        ("a [**b|c**](u)", "a [bc](u)"),
    ] {
        let from = source.find('|').unwrap();
        let one = source.replacen('|', "", 1);
        let to = one.find('|').unwrap_or(from);
        editor.update(cx, |e, cx| {
            e.set_text(one.replacen('|', "", 1), cx);
            e.set_selection(from..to, cx);
        });
        cx.dispatch_action(ClearFormatting);
        assert_eq!(text(&editor, cx), after, "{source:?}");
    }
}

/// A web address pasted over words links them, its marks never cutting
/// another's; over code it is pasted as it is.
#[gpui::test]
fn an_address_pasted_over_words_links_them(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "https://example.com/a(b)".into(),
    ));
    let link = "](https://example.com/a%28b%29)";
    for (source, after) in [
        ("see |the form| now", format!("see [the form{link} now")),
        ("**a|b** c| d", format!("[**ab** c{link} d")),
        ("**a |b| c**", format!("**a [b{link} c**")),
        ("a| [b](u) c|", format!("a [b c{link}")),
        ("a [|b|](u) c", format!("a [b{link} c")),
        ("|a [1] b|", format!("[a &#91;1&#93; b{link}")),
        (
            "```\na |b| c\n```",
            "```\na https://example.com/a(b) c\n```".into(),
        ),
        ("a `|b|` c", "a `https://example.com/a(b)` c".into()),
    ] {
        let from = source.find('|').unwrap();
        let one = source.replacen('|', "", 1);
        let to = one.find('|').unwrap();
        editor.update(cx, |e, cx| {
            e.set_text(one.replacen('|', "", 1), cx);
            e.set_selection(from..to, cx);
        });
        cx.dispatch_action(Paste);
        assert_eq!(text(&editor, cx), after, "{source:?}");
    }
}

/// A copy takes what shows, never a link's hidden address; a paste here
/// brings the formats back.
#[gpui::test]
fn a_copy_takes_what_shows(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    let source = "## Terms\n\nRead [the **draft**](https://example.com/private) 5\\. &amp; `x`\n\n\
                  - one\n- [ ] two\n\n> said\n\n| A | B |\n| --- | --- |\n| **1** | 2 |\n\n\
                  ```sh\nls *\n```\nend";
    let seen =
        "Terms\n\nRead the draft 5. & x\n\n- one\n- [ ] two\n\nsaid\n\nA\tB\n1\t2\n\nls *\nend";
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx);
        e.set_text(source, cx);
        e.set_selection(0..source.len(), cx);
    });
    cx.dispatch_action(Copy);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(seen));
    editor.update(cx, |e, cx| {
        e.set_text("", cx);
        e.set_cursor(0, cx);
    });
    cx.dispatch_action(Paste);
    assert_eq!(text(&editor, cx), source);
}

/// Nothing edits a read-only text, and Indent moves items, never words.
#[gpui::test]
fn commands_keep_text_they_must_not_change(cx: &mut gpui::TestAppContext) {
    let (editor, cx) = mac_editor(cx, "", 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    let mut run = |source: &str, range: Range<usize>, read_only, action: &dyn gpui::Action| {
        editor.update(cx, |e, cx| {
            e.set_read_only(false, cx);
            e.set_text(source, cx);
            e.set_selection(range, cx);
            e.set_read_only(read_only, cx);
        });
        cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
        cx.run_until_parked();
        text(&editor, cx)
    };
    let quote = TurnInto(TurnKind::Quote);
    let actions: [&dyn gpui::Action; 6] =
        [&Backspace, &Delete, &quote, &Indent, &Bold, &InsertDivider];
    for action in actions {
        for source in ["# one\n\n- two", "- one\n\n---\n\ntwo"] {
            assert_eq!(run(source, 2..2, true, action), source, "{}", action.name());
        }
    }
    assert_eq!(run("some words", 0..10, false, &Indent), "some words");
    assert_eq!(run("some words", 0..10, false, &Tab), "some words");
    assert_eq!(run("- a\n- b", 2..7, false, &Indent), "    - a\n    - b");
}

/// A table's commands never break the table, its header or the block a new
/// table goes under.
#[gpui::test]
fn table_commands_keep_what_is_around_them(cx: &mut gpui::TestAppContext) {
    use table_menu::{EditTable, TableAction::*};
    let (editor, cx) = mac_editor(cx, "", 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    let table = "| a | b |\n| --- | --- |\n| 1 | 2 |";
    let new = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |";
    let run =
        |source: &str, at: &str, action: &dyn gpui::Action, cx: &mut gpui::VisualTestContext| {
            editor.update(cx, |e, cx| {
                e.set_text(source, cx);
                e.set_cursor(source.find(at).unwrap(), cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
            cx.run_until_parked();
            text(&editor, cx)
        };
    for source in [table, "```\n1\n```", "1 words"] {
        let after = format!("{source}\n\n{new}\n\n");
        assert_eq!(run(source, "1", &InsertTable, cx), after);
    }
    for action in [DeleteRow, DeleteTable, DeleteColumn] {
        assert_eq!(run("a 1", "1", &EditTable(action), cx), "a 1");
    }
    assert_eq!(run(table, "a", &EditTable(DeleteRow), cx), table);
    let one = "| a |\n| --- |\n| 1 |";
    assert_eq!(run(one, "1", &EditTable(DeleteColumn), cx), one);
    assert_eq!(
        run(table, "1", &EditTable(DeleteColumn), cx),
        "| b |\n| --- |\n| 2 |"
    );
    // A shorter row keeps its cells.
    let uneven = "| a | b |\n| --- | --- |\n| 1 |";
    assert_eq!(
        run(uneven, "b", &EditTable(DeleteColumn), cx),
        "| a |\n| --- |\n| 1 |"
    );
    // An example in a code block is no table, and a new one goes under it.
    let fenced = format!("```\n{table}\n```");
    assert_eq!(run(&fenced, "1", &EditTable(DeleteRow), cx), fenced);
    let after = format!("{fenced}\n\n{new}\n\n");
    assert_eq!(run(&fenced, "1", &InsertTable, cx), after);
    // Over two tables a command has no one table to act on.
    let two = format!("{table}\n\nwords\n\n{table}");
    editor.update(cx, |e, cx| {
        e.set_text(two.clone(), cx);
        e.set_selection(2..two.len() - 3, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.dispatch_action(Box::new(EditTable(DeleteTable)), cx));
    assert_eq!(text(&editor, cx), two);
    // One Undo brings back one row.
    let rows = format!("{table}\n| 3 | 4 |\n| 5 | 6 |");
    let one_less = run(&rows, "1", &EditTable(DeleteRow), cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(EditTable(DeleteRow)), cx));
    cx.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    assert_eq!(text(&editor, cx), one_less);
}

/// Enter and Down in a table put the caret on a character, where typing is
/// safe, and change no text: below a shorter cell, and from the end of a
/// wrapped row.
#[gpui::test]
fn a_caret_moved_in_a_table_stays_on_a_character(cx: &mut gpui::TestAppContext) {
    let wide = "中".repeat(200);
    let source = format!("| A | a |\n| --- | --- |\n| B | 中\n| {wide} | b |");
    let (editor, cx) = mac_editor(cx, &source, 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    let typed = |at: usize, upstream: bool, key: &str, cx: &mut gpui::VisualTestContext| {
        editor.update(cx, |e, cx| {
            e.set_text(&source, cx);
            e.set_cursor(at, cx);
            e.set_upstream(upstream);
            // Down a run of rows at their left edge.
            e.cell_goal = upstream.then(|| (at, e.content_gen, px(0.)));
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        press(key, cx);
        editor.update_in(cx, |e, window, cx| {
            let to = e.cursor_offset();
            assert_eq!(e.text(), source, "{key} from {at}");
            assert!(source.is_char_boundary(to), "{key} from {at} to {to}");
            e.replace_text_in_range(None, "x", window, cx);
        });
    };
    typed(source.find("a |").unwrap() + 1, false, "enter", cx);
    let cell = source.find(&wide).unwrap();
    for at in (cell..cell + wide.len() / 2).step_by("中".len()) {
        typed(at, true, "down", cx);
    }
}

/// #2273: a block moved by its handle stays apart from what it lands beside.
#[gpui::test]
fn a_block_moved_by_its_handle_stays_a_block(cx: &mut gpui::TestAppContext) {
    let table = "| a | b |\n| - | - |\n| 1 | 2 |";
    // The text, the row grabbed, the row before which it is dropped.
    for (was, row, to, is) in [
        (
            "One\n\nTwo\n\nSix\n",
            4,
            0,
            "Six\n\nOne\n\nTwo\n".to_owned(),
        ),
        ("One\n\nTwo\n\nSix\n", 4, 2, "One\n\nSix\n\nTwo\n".into()),
        ("One\n\nTwo\n\nSix\n", 4, 1, "One\n\nSix\n\nTwo\n".into()),
        ("One\n\nTwo\n\nSix\n", 0, 4, "Two\n\nOne\n\nSix\n".into()),
        ("One\n\nTwo\n\nSix\n", 0, 3, "Two\n\nOne\n\nSix\n".into()),
        ("One\n\nTwo\n\nSix\n", 0, 6, "Two\n\nSix\n\nOne\n".into()),
        ("One\n\nTwo\n\nSix", 0, 5, "Two\n\nSix\n\nOne".into()),
        ("One\n\nTwo\n\nSix", 4, 0, "Six\n\nOne\n\nTwo".into()),
        // Only over the empty line beside it, or past the end.
        ("One\n\nTwo\n\nSix", 2, 1, "One\n\nTwo\n\nSix".into()),
        ("One\n\nTwo\n\nSix", 2, 4, "One\n\nTwo\n\nSix".into()),
        ("One\n\nTwo\n", 2, 4, "One\n\nTwo\n".into()),
        // A table, and what it stood between.
        (
            &format!("{table}\n\nOne\nTwo\n"),
            0,
            7,
            format!("One\nTwo\n\n{table}\n"),
        ),
        (
            &format!("One\n{table}\n\nTwo\n"),
            1,
            7,
            format!("One\n\nTwo\n\n{table}\n"),
        ),
        (
            &format!("One\n\n{table}\nTwo\n"),
            2,
            0,
            format!("{table}\n\nOne\n\nTwo\n"),
        ),
        // Items go line by line; a paragraph among them does not.
        ("- a\n- b\n- c\n", 2, 0, "- c\n- a\n- b\n".into()),
        (
            "- a\n  - b\n- c\n\nOne\n",
            0,
            3,
            "- c\n- a\n  - b\n\nOne\n".into(),
        ),
        ("- a\n- b\n\nOne\n", 0, 5, "- b\n\nOne\n\n- a\n".into()),
        ("- a\n- b\n\nOne\n", 3, 1, "- a\n\nOne\n\n- b\n".into()),
        // The lines of one paragraph stay one, whatever they look like.
        (
            "Order\n#123\nDone\n\nOne\n",
            1,
            4,
            "Order\nDone\n\n#123\n\nOne\n".into(),
        ),
        (
            "Ada\nBob\nCy\n\nOne\n",
            2,
            0,
            "Cy\nAda\nBob\n\nOne\n".into(),
        ),
        (
            "Ada\nBob\nCy\n\nOne\n",
            1,
            4,
            "Ada\nCy\n\nBob\n\nOne\n".into(),
        ),
    ] {
        let (editor, cx) = mac_editor(cx, was, 0);
        editor.update(cx, |e, cx| {
            let (first, last) = e.drag_block_rows(row);
            e.line_drag_gen = e.content_gen;
            let to = e.snap_drop_boundary(to);
            e.apply_line_drag(first, last, to, cx);
        });
        assert_eq!(text(&editor, cx), is, "{was:?} {row} to {to}");
        let undo = is != was;
        if undo {
            press("cmd-z", cx);
        }
        assert_eq!(text(&editor, cx), was, "{was:?} {row} to {to}, undone");
    }
}

/// #2275: a new row is typed from its first cell, Tab in the last cell adds
/// one, and Select all takes the cell before the document.
#[gpui::test]
fn a_table_is_filled_and_cleared_by_keyboard(cx: &mut gpui::TestAppContext) {
    use table_menu::{EditTable, TableAction::*};
    let table = "One\n\n| a | b |\n| - | - |\n| 1 | 2 |";
    let at = table.find('2').unwrap();
    let (editor, cx) = mac_editor(cx, table, at);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    press("tab", cx);
    cx.simulate_input("3");
    press("tab", cx);
    cx.simulate_input("4");
    assert_eq!(text(&editor, cx), format!("{table}\n| 3 |  4|"));
    cx.update(|window, cx| window.dispatch_action(Box::new(EditTable(InsertRowBelow)), cx));
    // Select all in an empty cell stays in it.
    press("cmd-a", cx);
    cx.simulate_input("5");
    assert_eq!(text(&editor, cx), format!("{table}\n| 3 |  4|\n| 5|  |"));
    press("cmd-a", cx);
    cx.simulate_input("6");
    assert_eq!(text(&editor, cx), format!("{table}\n| 3 |  4|\n| 6|  |"));
    press("cmd-a cmd-a", cx);
    cx.simulate_input("7");
    assert_eq!(text(&editor, cx), "7");
    // A space typed at a cell's end is still that cell's.
    editor.update(cx, |e, cx| {
        e.set_text(table, cx);
        e.set_cursor(table.find("1").unwrap() + 1, cx);
    });
    cx.run_until_parked();
    cx.simulate_input(" ");
    press("tab", cx);
    cx.simulate_input("9");
    assert!(text(&editor, cx).contains("92 |"), "{}", text(&editor, cx));
    // Everything after an empty cell, too.
    editor.update(cx, |e, cx| {
        e.set_text("One\n\n| a |\n| - |\n|  |", cx);
        e.set_cursor("One\n\n| a |\n| - |\n| ".len(), cx);
    });
    cx.run_until_parked();
    press("cmd-a cmd-a", cx);
    cx.simulate_input("7");
    assert_eq!(text(&editor, cx), "7");
    // From above the table into it: more than the cell already.
    editor.update(cx, |e, cx| {
        e.set_text(table, cx);
        e.set_selection(0..at, cx);
    });
    cx.run_until_parked();
    press("cmd-a", cx);
    cx.simulate_input("8");
    assert_eq!(text(&editor, cx), "8");
}

/// #2274: numbers count again as part of what the user did: one Undo gives
/// back the exact text, and each number is an edit of its own.
#[gpui::test]
fn a_list_counts_again_in_the_same_step(cx: &mut gpui::TestAppContext) {
    let list = "8. a\n9. b\n10. c\n\nOne\n\n3. d\n";
    for (at, keys, is) in [
        (4, "enter", "8. a\n9. \n10. b\n11. c\n\nOne\n\n3. d\n"),
        (4, "enter enter", "8. a\n\n\n9. b\n10. c\n\nOne\n\n3. d\n"),
        (9, "tab", "8. a\n    1. b\n9. c\n\nOne\n\n3. d\n"),
        (9, "tab shift-tab", list),
        (
            4,
            "shift-down shift-down tab",
            "    1. a\n    2. b\n    3. c\n\nOne\n\n3. d\n",
        ),
        (
            9,
            "shift-down tab",
            "8. a\n    1. b\n    2. c\n\nOne\n\n3. d\n",
        ),
        (9, "shift-down tab shift-tab", list),
        // From "a" to the end of "b": its item goes.
        (4, "shift-down backspace", "8. a\n9. c\n\nOne\n\n3. d\n"),
        // Its letter, its number, its line.
        (9, "backspace backspace", "8. a\n\n9. c\n\nOne\n\n3. d\n"),
        (
            9,
            "backspace backspace backspace",
            "8. a\n9. c\n\nOne\n\n3. d\n",
        ),
    ] {
        let (editor, cx) = mac_editor(cx, list, at);
        editor.update(cx, |e, cx| {
            e.set_markdown_style(markdown_syntax::search_style(), cx)
        });
        cx.run_until_parked();
        press(keys, cx);
        assert_eq!(text(&editor, cx), is, "{keys}");
        for _ in 0..keys.split(' ').filter(|key| !key.contains("down")).count() {
            press("cmd-z", cx);
        }
        assert_eq!(text(&editor, cx), list, "{keys}, undone");
    }
    // Text that reads as an item once its number is gone stays as it is; the
    // caret is before its first word, as in any item.
    let year = "1. a\n2. 2026. Бюджет\n3. c";
    let (editor, cx) = mac_editor(cx, year, 8);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    cx.run_until_parked();
    press("backspace", cx);
    assert_eq!(text(&editor, cx), "1. a\n2026. Бюджет\n3. c");
    assert_eq!(selection(&editor, cx), 11..11);
    press("cmd-z", cx);
    assert_eq!(text(&editor, cx), year);
    // Moved by its handle: the row grabbed, and the one it is dropped before.
    for (row, to, is) in [
        (2, 0, "8. c\n9. a\n10. b\n\nOne\n\n3. d\n"),
        (0, 3, "8. b\n9. c\n10. a\n\nOne\n\n3. d\n"),
        (4, 1, "8. a\n\nOne\n\n9. b\n10. c\n\n3. d\n"),
        (0, 5, "8. b\n9. c\n\nOne\n\n3. a\n\n4. d\n"),
    ] {
        let (editor, cx) = mac_editor(cx, list, 0);
        editor.update(cx, |e, cx| {
            e.line_drag_gen = e.content_gen;
            let (first, last) = e.drag_block_rows(row);
            e.apply_line_drag(first, last, to, cx);
        });
        assert_eq!(text(&editor, cx), is, "{row} to {to}");
        // One change, which says where the moved text is now.
        editor.read_with(cx, |e, _| {
            let [change] = &e.last_transaction().unwrap().changes[..] else {
                panic!("{row} to {to}: more than one change");
            };
            for copy in &change.copies {
                let now = copy.to..copy.to + copy.from.len();
                assert_eq!(is[now], list[copy.from.clone()], "{row} to {to}");
            }
            let words = |word: &str| list.find(word).unwrap();
            let copied = |at: usize| change.copies.iter().any(|copy| copy.from.contains(&at));
            assert!(copied(words("a\n")) || row != 0, "{row} to {to}");
        });
        press("cmd-z", cx);
        assert_eq!(text(&editor, cx), list, "{row} to {to}, undone");
    }
    // Delete before an empty line joins the item below, whose number goes.
    let apart = "1. a\n\n2. b\n\n3. c";
    let (editor, cx) = mac_editor(cx, apart, 4);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    cx.run_until_parked();
    press("delete", cx);
    assert_eq!(text(&editor, cx), "1. ab\n\n2. c");
    press("cmd-z", cx);
    assert_eq!(text(&editor, cx), apart);
    // A number that is pasted over items stays as it was written.
    let (editor, cx) = mac_editor(cx, "1. a\n2. b\n3. c", 0);
    editor.update_in(cx, |e, window, cx| {
        e.selected_range = 5..14;
        e.replace_text_in_range(None, "42. d", window, cx);
    });
    assert_eq!(text(&editor, cx), "1. a\n42. d");
}

/// #2267: one press on the selection's pill acts at once, and the second
/// press of a double-click does nothing: on the pill, or on the task's box
/// under it once the pill is gone.
#[gpui::test]
fn a_double_click_on_the_pill_acts_once(cx: &mut gpui::TestAppContext) {
    let lines = "- [ ] Penhallow paid\n- [ ] Penhallow left\n- [ ] Penhallow won\n- [ ] Al signed";
    let (editor, cx) = mac_editor(cx, lines, 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx);
    });
    let done = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = done.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, event, _| {
            let action = matches!(event, EditorEvent::SelectionAction);
            count.set(count.get() + usize::from(action));
        })
        .detach();
    });
    let at = lines.find("Al").unwrap();
    let word = at..at + 2;
    let offer = |offered: bool, cx: &mut gpui::VisualTestContext| {
        let action = offered.then(|| SelectionAction {
            range: word.clone(),
            label: "Replace".into(),
            menu_label: "Replace".into(),
            shortcut: "".into(),
            disabled: None,
            accent: gpui::black(),
            choice: None,
        });
        editor.update(cx, |e, cx| {
            e.set_selection(word.clone(), cx);
            e.set_selection_action(action, cx);
        });
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    };
    let press = |at, click_count, cx: &mut gpui::VisualTestContext| {
        let (button, modifiers) = (gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers,
            button,
            click_count,
            first_mouse: false,
        });
        cx.simulate_mouse_up(at, button, modifiers);
    };

    offer(true, cx);
    let pill = cx.debug_bounds("selection-action-main").expect("the pill");
    let on_task = gpui::point(pill.left() + px(2.), pill.center().y);
    let covered = editor.read_with(cx, |e, _| e.checkbox_at(on_task));
    assert_eq!(covered, Some(2), "{pill:?}");
    for (acted, stays) in [(1, true), (2, false)] {
        offer(true, cx);
        press(on_task, 1, cx);
        assert_eq!(done.get(), acted, "at once");
        offer(stays, cx);
        press(on_task, 2, cx);
        assert_eq!(done.get(), acted, "the second press");
        assert_eq!(text(&editor, cx), lines);
        assert_eq!(selection(&editor, cx), word);
    }
    // The next press there is the task's own.
    press(on_task, 1, cx);
    assert_eq!(
        text(&editor, cx),
        lines.replace("- [ ] Penhallow won", "- [x] Penhallow won")
    );
}

/// #2267: a click on the line between two cells goes into the cell on its
/// side and writes nothing; only a drag sets the column's width.
#[gpui::test]
fn a_click_between_two_cells_goes_into_one(cx: &mut gpui::TestAppContext) {
    let table = "Before.\n\n| aa | bb |\n| --- | --- |\n| cc | dd |\n";
    let (editor, cx) = mac_editor(cx, table, 0);
    editor.update(cx, |e, cx| {
        e.set_markdown_style(markdown_syntax::search_style(), cx)
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    };
    draw(cx);
    // The table shows its lines' handles while the pointer is over it.
    let cell = editor.read_with(cx, |e, _| {
        let row = e.row_col(table.find("cc").unwrap()).0;
        let bounds = e.last_bounds.unwrap();
        point(
            bounds.left() + px(20.),
            bounds.top() + e.line_tops[row] + e.line_h(row) / 2.,
        )
    });
    cx.simulate_mouse_move(cell, None, Default::default());
    draw(cx);
    let line = editor.read_with(cx, |e, _| {
        let (band, ..) = e
            .table_col_resize_rects
            .iter()
            .find(|one| one.2 == 0)
            .unwrap();
        point(band.center().x, cell.y)
    });
    for (x, word) in [(px(-1.), "cc"), (px(1.), "dd")] {
        editor.update(cx, |e, cx| e.set_cursor(0, cx));
        draw(cx);
        cx.simulate_click(line + point(x, px(0.)), Default::default());
        draw(cx);
        assert_eq!(text(&editor, cx), table);
        let caret = selection(&editor, cx);
        let at = table.find(word).unwrap();
        assert!(
            caret.is_empty() && (at..=at + 2).contains(&caret.start),
            "{word}: {caret:?}"
        );
    }
    let to = line + point(px(40.), px(0.));
    cx.simulate_mouse_down(line, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Default::default());
    assert!(text(&editor, cx).contains("cols="));
}
