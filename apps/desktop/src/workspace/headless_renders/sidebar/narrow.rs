//! Narrow windows: long names sharing their start, truncated in
//! the middle; a sidebar dragged wide; and the minimum window, where the
//! sidebar collapses by itself until the user expands it (ADR 0027).
use crate::document::DocumentView;
use crate::workspace::headless_renders::{Driver, HEIGHT, Result, WIDTH};
use gpui::Entity;
use serde_json::json;
use std::path::Path;

const NAMES: [&str; 3] = [
    "Settlement agreement Smith v Jones draft 2.md",
    "Settlement agreement Smith v Jones draft 3.md",
    "Settlement agreement Smith v Jones final.md",
];

pub(in crate::workspace::headless_renders) fn scenes(
    d: &mut Driver,
    view: &Entity<DocumentView>,
    folder: &Path,
) -> Result<()> {
    let mut paths = Vec::new();
    for name in NAMES {
        let path = folder.join(name);
        std::fs::write(
            &path,
            "# Settlement agreement\n\nThe parties agree as follows.\n",
        )
        .map_err(|e| e.to_string())?;
        paths.push(path);
    }
    d.change(|w, window, cx| {
        w.drop_files(&gpui::ExternalPaths(paths.into()), window, cx);
    })?;
    d.settle()?;
    d.resize(1000., 700.)?;
    d.change(|w, window, cx| {
        w.sidebar.restore(true, Some(true));
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    d.capture_with(
        "narrow-sidebar-names",
        json!({"viewport": [1000., 700.], "sidebar_expanded": true, "sidebar_width": 240.}),
    )?;
    // As if the edge were dragged to its widest; dragging is a GUI check.
    d.change(|w, _, cx| {
        w.sidebar.restore_width(Some(320));
        cx.notify();
    })?;
    d.capture_with(
        "sidebar-wide",
        json!({"viewport": [1000., 700.], "sidebar_width": 320.}),
    )?;
    d.change(|w, _, cx| {
        w.sidebar.restore_width(None);
        cx.notify();
    })?;
    // The minimum window with Replacements open: the sidebar collapses by
    // itself and gives the editor its width.
    // The fixture document, live still or opened again from the tree.
    let document = d.change(|_, _, cx| view.read(cx).session.document.id())?;
    let Some(mdoc_store::document_id::DocumentId::Vault(document)) = document else {
        return Err("the fixture is a Vault document".into());
    };
    d.change(|w, window, cx| w.open_vault_document(document, window, cx))?;
    d.settle()?;
    // Each capture walks Tab into the editor. Keep that walk from
    // indenting the agreement between the rail and overlay pictures.
    let (editor, read_only) = d.change(|w, window, cx| {
        let view = w.active_view().expect("the fixture document");
        let editor = view.read(cx).editor.clone();
        let read_only = editor.read(cx).is_read_only();
        editor.update(cx, |e, cx| e.set_read_only(true, cx));
        view.update(cx, |v, cx| {
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
        });
        window.focus(&w.window.focus, cx);
        (editor, read_only)
    })?;
    d.resize(720., 480.)?;
    d.capture_with(
        "narrow-minimum",
        json!({"viewport": [720., 480.], "sidebar_expanded": false}),
    )?;
    // Expanded by the user at that size, it stays open.
    d.change(|_, window, cx| {
        window.dispatch_action(Box::new(crate::workspace::ToggleSidebar), cx)
    })?;
    d.capture_with(
        "narrow-minimum-sidebar",
        json!({"viewport": [720., 480.], "sidebar_expanded": true, "sidebar_width": 240.}),
    )?;
    d.resize(WIDTH, HEIGHT)?;
    // Explicit compact, then the active document's temporary Library.
    // Both keep exactly the same space for the reader and Inspector.
    d.change(|w, window, cx| {
        w.sidebar.restore(false, Some(false));
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    d.capture_with("sidebar-compact", json!({"sidebar_expanded": false}))?;
    // Settings returns to the editor. F6 through the Inspector enters
    // the current document in its Project, even from compact (#1452).
    d.change(|w, window, cx| {
        w.focus_active(window, cx);
        w.show_settings(window, cx);
    })?;
    d.settle()?;
    for key in ["escape", "f6", "f6"] {
        d.key(key)?;
        d.settle()?;
    }
    d.capture_with("sidebar-temporary", json!({"sidebar_expanded": false}))?;
    // At minimum height, use the overflow and reach Projects by keyboard.
    d.change(|w, window, cx| {
        w.sidebar.dismiss();
        let view = w.active_view().expect("the fixture document");
        view.update(cx, |v, cx| v.toggle_replacements_panel(window, cx));
        window.focus(&w.window.focus, cx);
    })?;
    d.resize(720., 480.)?;
    d.capture_with("sidebar-compact-short", json!({"viewport":[720.,480.]}))?;
    d.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
    for key in ["tab", "down", "down"] {
        d.key(key)?;
        d.settle()?;
    }
    // GPUI activates a focused button on key-up. Driver::key sends only
    // the key-down that dispatches an action.
    d.cx.update_window(d.window, |_, window, cx| {
        let keystroke =
            gpui::Keystroke::parse_with_os("enter", cx.platform_info().os).expect("Enter");
        window.dispatch_keystroke(keystroke.clone(), cx);
        window.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
    })
    .map_err(|e| e.to_string())?;
    d.capture_with("sidebar-projects-short", json!({"viewport":[720.,480.]}))?;
    d.change(|w, window, cx| {
        editor.update(cx, |e, cx| e.set_read_only(read_only, cx));
        w.sidebar.restore(true, Some(true));
        let view = w.active_view().expect("the fixture document");
        view.update(cx, |v, cx| v.toggle_replacements_panel(window, cx));
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    d.resize(WIDTH, HEIGHT)
}
