//! Working by keyboard alone (#2251).
use super::*;

/// A double-click on the title bar zooms the window; what is typed next
/// still goes to the text.
#[cfg(not(target_os = "windows"))] // The system handles the click there.
#[gpui::test]
fn typing_goes_on_after_a_double_click_on_the_title_bar(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| crate::bind_app_keys(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    draw(cx);
    cx.simulate_input("One");
    draw(cx);
    let bar = cx.debug_bounds("document-toolbar").unwrap();
    let at = gpui::point(bar.center().x, bar.top() + px(3.));
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers: Default::default(),
            button: gpui::MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position: at,
            modifiers: Default::default(),
            button: gpui::MouseButton::Left,
            click_count,
        });
    }
    draw(cx);
    cx.simulate_input(" two");
    let view = active(&tabs, cx);
    let text = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_string());
    assert_eq!(text, "One two");
}

/// Move to… opens on a Project, typing goes to the one it names, and Return
/// moves the document there.
#[gpui::test]
fn a_document_moves_to_the_project_typed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| crate::bind_app_keys(cx));
    let mut projects = Vec::new();
    for name in ["Alder", "Birch", "Cedar"] {
        let file = format!("{name}.md");
        let names = [("Anna Petrova", mdoc_pii::Category::Person)];
        let text = format!("Anna Petrova wrote to {name}.");
        let tab = open_applied(&tabs, cx, dir.path(), &file, &text, &names);
        projects.push(new_project(&tabs, cx, tab));
    }
    let names = [("Boris Ivanov", mdoc_pii::Category::Person)];
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Boris Ivanov wrote.",
        &names,
    );
    wait(cx, 800);
    move_tab(&tabs, cx, tab, None);
    assert_eq!(project_of_tab(&tabs, cx, tab), None);
    key(cx, "left"); // By keyboard, so it opens on a Project.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_move_menu_under_more(tab, window, cx)
    });
    draw(cx);
    draw(cx);
    // The Return that opened it, held or pressed twice, chooses nothing.
    let press = |is_held, cx: &mut VisualTestContext| {
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        wait(cx, 800);
        assert_eq!(project_of_tab(&tabs, cx, tab), None);
    };
    press(false, cx);
    press(true, cx);
    cx.simulate_input("ce");
    draw(cx);
    key(cx, "enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    wait(cx, 800);
    assert_eq!(project_of_tab(&tabs, cx, tab).as_ref(), Some(&projects[2]));
}

/// Search knows the document's menu, and a command comes before a document
/// that only has its word somewhere.
#[gpui::test]
fn a_command_typed_in_search_is_the_one_that_runs(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| {
        crate::bind_app_keys(cx);
        crate::workspace::bind_keys(cx)
    });
    let names = [("Anna Petrova", mdoc_pii::Category::Person)];
    for (file, text) in [
        ("Order draft copy.md", "Anna Petrova ordered."),
        ("letter.md", "# Move to\n\nAnna Petrova wrote."),
    ] {
        open_applied(&tabs, cx, dir.path(), file, text, &names);
    }
    wait(cx, 800);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    wait(cx, 800);
    // From the sidebar, whose keys don't reach the document.
    tabs.update_in(cx, |tabs, window, cx| {
        window.focus(tabs.focus_regions.sidebar(), cx)
    });
    draw(cx);
    key(cx, "secondary-k");
    cx.simulate_input("copy");
    key(cx, "enter");
    wait(cx, 800);
    assert_eq!(cx.update(|_, cx| tabs.read(cx).tabs.active()), tab);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let copied = copied.unwrap();
    assert!(
        copied.ends_with(" wrote.") && !copied.contains("Anna"),
        "{copied}"
    );
    key(cx, "secondary-k");
    cx.simulate_input("move to");
    key(cx, "enter");
    wait(cx, 800);
    assert!(cx.debug_bounds("document-context-menu").is_some());
    // Nor does one move a document that Settings covers.
    tabs.update_in(cx, |tabs, window, cx| tabs.show_settings(window, cx));
    draw(cx);
    key(cx, "secondary-k");
    cx.simulate_input("move to unfiled");
    key(cx, "enter");
    wait(cx, 800);
    assert_eq!(project_of_tab(&tabs, cx, tab), Some(project));
}

/// #2267: opened with the mouse, Move to… stands on a Project too, and takes
/// letters, arrows and Return.
#[gpui::test]
fn move_to_opened_with_the_mouse_takes_the_keys(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.update(|_, cx| crate::bind_app_keys(cx));
    for name in ["Alder", "Birch"] {
        let file = format!("{name}.md");
        let names = [("Anna Petrova", mdoc_pii::Category::Person)];
        let text = format!("Anna Petrova wrote to {name}.");
        let tab = open_applied(&tabs, cx, dir.path(), &file, &text, &names);
        new_project(&tabs, cx, tab);
    }
    let names = [("Boris Ivanov", mdoc_pii::Category::Person)];
    let text = "Boris Ivanov wrote.";
    let tab = open_applied(&tabs, cx, dir.path(), "letter.md", text, &names);
    wait(cx, 800);
    let order = tabs.read_with(cx, |tabs, _| {
        let projects = tabs.projects.summaries().into_iter();
        projects.map(|project| project.id).collect::<Vec<_>>()
    });
    for (keys, to) in [("enter", 0), ("down enter", 1)] {
        move_tab(&tabs, cx, tab, None);
        wait(cx, 800);
        assert_eq!(project_of_tab(&tabs, cx, tab), None);
        tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
        more(cx, "more-move");
        draw(cx);
        wait(cx, 800);
        for pressed in keys.split(' ') {
            key(cx, pressed);
            cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse(pressed).unwrap(),
            });
        }
        wait(cx, 800);
        let now = project_of_tab(&tabs, cx, tab);
        assert_eq!(now.as_ref(), Some(&order[to]), "{keys}");
    }
}
