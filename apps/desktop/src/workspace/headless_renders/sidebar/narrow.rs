//! Narrow windows: long names sharing their start, truncated in
//! the middle; a sidebar dragged wide; and the minimum window, where the
//! sidebar collapses by itself until the user expands it (ADR 0027).
use crate::document::DocumentView;
use crate::workspace::headless_renders::{Driver, HEIGHT, Result, WIDTH};
use gpui::Entity;
use serde_json::json;
use std::path::Path;

const NAMES: [&str; 3] = [
    "Vergleichsvereinbarung zwischen Smith und Jones zur Aufteilung des Nachlasses – Entwurf 2.md",
    "Vergleichsvereinbarung zwischen Smith und Jones zur Aufteilung des Nachlasses – Entwurf 3.md",
    "Vergleichsvereinbarung zwischen Smith und Jones zur Aufteilung des Nachlasses – Endfassung.md",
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
            "# Vergleichsvereinbarung\n\nDie Parteien vereinbaren Folgendes.\n",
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
    // A translated title row, a long file name and the focused heading
    // after opening Outline from a hidden sidebar.
    super::super::languages::select(d, "de")?;
    d.resize(720., 480.)?;
    d.change(|w, window, cx| w.focus_active(window, cx))?;
    d.settle()?;
    d.key(if cfg!(target_os = "macos") {
        "cmd-shift-o"
    } else {
        "ctrl-shift-o"
    })?;
    d.capture_with("outline-narrow-de", json!({"viewport": [720., 480.]}))?;
    d.change(|w, window, cx| {
        w.toggle_outline(window, cx);
        w.toggle_sidebar(window, cx);
    })?;
    super::super::languages::select(d, "en")?;
    d.resize(1000., 700.)?;
    // The minimum window with Replacements open: the sidebar collapses by
    // itself and gives the editor its width.
    // The fixture document, live still or opened again from the tree.
    let document = d.change(|_, _, cx| view.read(cx).session.document.id())?;
    let Some(mdoc_store::document_id::DocumentId::Vault(document)) = document else {
        return Err("the fixture is a Vault document".into());
    };
    d.change(|w, window, cx| w.open_vault_document(document, window, cx))?;
    d.settle()?;
    d.change(|w, window, cx| {
        let view = w.active_view().expect("the fixture document");
        view.update(cx, |v, cx| {
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
        });
        window.focus(&w.window.focus, cx);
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
    // Hidden by the user at full width: nothing stays at the window's edge,
    // and the toggle and ‹ › keep their places in the title row (#1436).
    d.change(|w, _, cx| {
        w.sidebar.restore(false, Some(false));
        cx.notify();
    })?;
    d.settle()?;
    d.capture_with("sidebar-hidden", json!({"sidebar_expanded": false}))?;
    d.change(|w, _, cx| {
        w.sidebar.restore(true, Some(true));
        cx.notify();
    })?;
    d.settle()
}
