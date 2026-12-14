//! Staying in the menu bar, macOS: a window hidden there keeps its unsaved
//! edit, and Quit writes it.
#![cfg(target_os = "macos")]

use crate::shelf::menu_bar;
use crate::workspace::tests::*;

/// The workspace window is gone: the app quit.
fn quit(cx: &mut VisualTestContext) -> bool {
    cx.cx.read(|cx| {
        cx.windows()
            .iter()
            .all(|w| w.downcast::<Workspace>().is_none())
    })
}

#[gpui::test]
fn quitting_while_hidden_writes_the_edit_and_quits(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_input("unsaved text");
    cx.run_until_parked();
    let vault = cx.update(|_, cx| tabs.read(cx).opened_vault().unwrap());
    let handle = cx.window_handle().downcast::<Workspace>().unwrap();
    cx.cx.update(|cx| menu_bar::install(handle, true, true, cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.close_requested(window, cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| menu_bar::window_hidden(cx)));
    // The shelf's Quit and ⌘Q dispatch Quit.
    cx.dispatch_action(Quit);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(quit(cx));
    let summary = &vault.documents()[0];
    assert_eq!(
        vault.document(&summary.id).unwrap().markdown,
        "unsaved text"
    );
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn with_the_item_on_closing_hides_the_window_and_keeps_every_tab(cx: &mut TestAppContext) {
    let (tabs, cx) = unsaved(cx);
    install(&tabs, true, cx);
    assert!(cx.update(|_, cx| menu_bar::keeps_running(cx)));
    tabs.update_in(cx, |tabs, window, cx| tabs.close_requested(window, cx));
    cx.run_until_parked();
    // No question and no quit: the tab and its text stay in memory.
    assert!(!cx.has_pending_prompt());
    assert!(cx.update(|_, cx| menu_bar::window_hidden(cx)));
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(!tabs.quit_flow.quitting());
        let view = tabs.active_view().unwrap();
        assert_eq!(view.read(cx).editor.read(cx).text(), "unsaved text");
    });

    // The item opens the shelf; a second click closes it.
    cx.cx.update(menu_bar::item_clicked);
    cx.run_until_parked();
    assert!(shelf_open(cx));
    cx.cx.update(menu_bar::item_clicked);
    cx.run_until_parked();
    assert!(!shelf_open(cx));

    // Activating the window by any path brings mdoc back.
    cx.cx.update(|cx| menu_bar::reveal(cx, |_, _, _| {}));
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| menu_bar::window_hidden(cx)));
}

/// Review of #280: Quit when windows close whose setting cannot be saved
/// does not quit (the next launch would bring the item back with no note):
/// the window shows and says so.
#[cfg(target_os = "macos")]
#[gpui::test]
fn quit_when_windows_close_that_cannot_save_shows_the_window(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("not-a-directory");
    std::fs::write(&blocked, "preserve").unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    install_noting(&tabs, true, false, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.close_requested(window, cx));
    cx.run_until_parked();
    let shown = note(cx).unwrap();
    // The settings file cannot be written from here on.
    tabs.update(cx, |tabs, _| {
        tabs.window.preferences.borrow_mut().path = Some(blocked.join("settings.json"))
    });
    shown
        .update(cx, |view, window, cx| {
            view.quit_when_windows_close(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| tabs.read(cx).quit_flow.quitting()));
    assert!(!cx.update(|_, cx| menu_bar::window_hidden(cx)));
    assert!(!cx.update(|_, cx| menu_bar::keeps_running(cx)));
    assert!(cx.update(|_, cx| {
        tabs.read(cx)
            .notices
            .message()
            .is_some_and(|text| text.contains("Could not save"))
    }),);
}

fn install_noting(
    tabs: &Entity<Workspace>,
    enabled: bool,
    note_shown: bool,
    cx: &mut VisualTestContext,
) {
    let handle = cx.window_handle().downcast::<Workspace>().unwrap();
    let _ = tabs;
    cx.cx
        .update(|cx| menu_bar::install(handle, enabled, note_shown, cx));
}

fn install(tabs: &Entity<Workspace>, enabled: bool, cx: &mut VisualTestContext) {
    install_noting(tabs, enabled, true, cx);
}

#[cfg(target_os = "macos")]
fn note(
    cx: &mut VisualTestContext,
) -> Option<gpui::WindowHandle<crate::shelf::shelf_ui::NoteView>> {
    cx.update(|_, cx| {
        cx.windows()
            .iter()
            .find_map(|window| window.downcast::<crate::shelf::shelf_ui::NoteView>())
    })
}

#[cfg(target_os = "macos")]
fn shelf_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        cx.windows().iter().any(|window| {
            window
                .downcast::<crate::shelf::shelf_ui::ShelfView>()
                .is_some()
        })
    })
}

fn unsaved(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_input("unsaved text");
    cx.run_until_parked();
    (tabs, cx)
}

/// Review of #1806: GPUI opens windows from a task, so a shelf still opening
/// when the item or the companion preview turns on must not land after.
#[gpui::test]
fn a_shelf_still_opening_closes_with_the_item_or_the_companion(cx: &mut TestAppContext) {
    let (tabs, cx) = unsaved(cx);
    install(&tabs, true, cx);
    cx.cx.update(menu_bar::item_clicked);
    cx.cx.update(|cx| menu_bar::set_enabled(false, cx));
    cx.run_until_parked();
    assert!(!shelf_open(cx));

    cx.cx.update(|cx| menu_bar::set_enabled(true, cx));
    cx.cx.update(menu_bar::item_clicked);
    cx.cx.update(|cx| menu_bar::set_companion(true, cx));
    cx.run_until_parked();
    assert!(!shelf_open(cx));
    // A shelf it closed leaves the item a click away from the companion.
    cx.cx.update(menu_bar::item_clicked);
    cx.run_until_parked();
    assert!(!shelf_open(cx));
}
