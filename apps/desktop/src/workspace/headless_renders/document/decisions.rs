//! What you did: the decision history and travelling back.
use crate::workspace::headless_renders::{Driver, Result};
use crate::{
    document::DocumentView,
    review::{KeepThis, PiiClosePopup, shown::Kind},
};
use gpui::Entity;
use serde_json::json;

/// Undo one replacement, then keep the proposal, as two explicit decisions.
pub(in crate::workspace::headless_renders) fn scenes(
    d: &mut Driver,
    view: &Entity<DocumentView>,
) -> Result<()> {
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let first = v.pii.shown().all(Kind::Replaced).next();
            let id = first.expect("a replaced name").id;
            v.activate_annotation(id, window, cx);
        })
    })?;
    d.settle()?;
    d.change(|_, window, cx| window.dispatch_action(Box::new(KeepThis), cx))?;
    d.settle()?;
    d.change(|_, window, cx| window.dispatch_action(Box::new(KeepThis), cx))?;
    d.settle()?;
    let last = d.change(|_, _, cx| {
        let v = view.read(cx);
        v.pii
            .decisions()
            .rows(&v.editor.read(cx).history_path())
            .count()
            - 1
    })?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.close_pii_popup(&PiiClosePopup, window, cx);
            v.travel_to_decision(last - 1, window, cx);
            v.open_decision_history(window, cx);
        })
    })?;
    // Apply, Undo replacement, then Keep, travelled back one: counts only,
    // never labels.
    d.capture_with(
        "decision-history",
        json!({
            "decision_history": true,
            "decisions": {"done": 2, "undone": 1, "past_limit": 0},
        }),
    )?;
    d.change(|_, window, cx| {
        let menu = view.read(cx).history.menu.clone();
        window.focus(&menu, cx);
    })?;
    d.settle()?;
    d.key("tab")?;
    let row = d.change(|_, window, cx| window.focused(cx).expect("first decision"))?;
    d.focus_pair("decision-row", row)?;
    d.key("escape")?;
    d.settle()?;
    d.change(|_, window, cx| {
        let more = &view.read(cx).more_focus;
        assert!(
            more.is_rendered(window) && more.is_focused(window),
            "Escape returns to More"
        );
    })?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.travel_to_decision(last, window, cx);
        })
    })?;
    d.settle()?;
    Ok(())
}
