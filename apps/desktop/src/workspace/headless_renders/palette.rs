//! The window's overlays: the command palette and the keyboard shortcuts
//! sheet.
use super::{Driver, Result};
use serde_json::json;

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| w.open_palette(window, cx))?;
    d.capture_with("command-palette", json!({"palette": true}))?;
    // Tab may leave a popover's key context. Reset state explicitly between
    // scenes rather than assuming Escape still reaches the previous overlay.
    d.change(|w, window, cx| w.close_palette(window, cx))?;
    super::languages::document(d)?;
    // Search on the visible German label in a document, with its shortcut.
    super::languages::select(d, "de")?;
    d.change(|w, window, cx| {
        w.open_palette(window, cx);
        w.palette_query_for_render("speichern", cx);
    })?;
    d.capture_with("language-save-de", json!({"palette":true}))?;
    d.change(|w, window, cx| w.close_palette(window, cx))?;
    super::languages::select(d, "en")?;
    // The keyboard shortcuts sheet, opened by its key as people do.
    d.key(if cfg!(target_os = "macos") {
        "cmd-/"
    } else {
        "ctrl-/"
    })?;
    d.capture_with("keyboard-shortcuts", json!({"shortcuts": true}))?;
    d.change(|w, window, cx| w.close_shortcuts(window, cx))?;
    Ok(())
}
