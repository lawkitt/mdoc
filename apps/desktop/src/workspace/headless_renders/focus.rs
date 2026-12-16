//! The Focus workspace on the fictional settlement agreement: names
//! replaced and drawn in their real wording in Text, as they leave in For
//! AI. Detections are the agreement's people, firm and contacts, by hand:
//! no model runs.
use super::{Driver, Result};
use crate::review::PiiApplyAll;
use mdoc_pii::{Category, Detection, Recognizer};
use serde_json::json;

pub(super) const AGREEMENT: &str =
    include_str!("../../../../../docs/product-media/Settlement agreement.md");

/// Every place each fixture name stands, as a detection.
pub(super) fn detections(text: &str) -> Vec<Detection> {
    let names: [(&str, Category); 7] = [
        ("Harrow & Finch Ltd", Category::Organization),
        ("Maya Bennett", Category::Person),
        ("Ms Bennett", Category::Person),
        ("Daniel Bennett", Category::Person),
        ("Priya Shah", Category::Person),
        ("Elm Row Legal LLP", Category::Organization),
        ("maya.bennett@example.com", Category::Email),
    ];
    let mut out: Vec<Detection> = names
        .iter()
        .flat_map(|(name, category)| {
            text.match_indices(name).map(|(at, _)| Detection {
                range: at..at + name.len(),
                category: *category,
                score: 1.,
                recognizer: Recognizer::Model,
            })
        })
        .collect();
    out.sort_by_key(|d| d.range.start);
    out
}

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(AGREEMENT, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let text = v.editor.read(cx).text().to_string();
            v.pii.set_reviewing(true);
            v.pii
                .review_mut()
                .ingest(&text, detections(&text))
                .expect("agreement fixture");
            v.pii.set_decision_clock(|| "14:02".into());
            v.pii.add_scan(Default::default());
            v.review_changed(cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.close_replacements(window, cx);
        });
    })?;
    d.settle()?;
    d.capture_with("focus-text", json!({}))?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("focus-for-ai", json!({}))?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(false, window, cx));
    })
}
