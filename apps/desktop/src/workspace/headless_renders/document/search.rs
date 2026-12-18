//! Markdown find and replace.
use crate::workspace::headless_renders::{Driver, Result};
use crate::{document::DocumentView, document::search_session::CloseMarkdownSearch};
use gpui::Entity;
use serde_json::json;

pub(in crate::workspace::headless_renders) fn scenes(
    d: &mut Driver,
    view: &Entity<DocumentView>,
) -> Result<()> {
    d.change(|_, window, cx| view.update(cx, |v, cx| v.open_markdown_search(true, window, cx)))?;
    // One option on, one off.
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.toggle_markdown_match_case(
                &crate::document::search_session::ToggleMarkdownMatchCase,
                window,
                cx,
            )
        })
    })?;
    d.capture_with("find-replace", json!({"find_replace": true}))?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.close_markdown_search(&CloseMarkdownSearch, window, cx)
        })
    })?;
    Ok(())
}
