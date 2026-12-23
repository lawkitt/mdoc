//! A refused Copy for AI: the "Not copied" notice with each step
//! ("Replace 2 and copy", "Review", "Find names") and with none (excluded
//! from AI, still checking), beside Replies. The shelf's rows are in `shelf`.
use super::{Driver, Result};
use crate::{document::Inspector, review::refusal::Refusal, shelf::Readiness};
use mdoc_pii::{Category, Detection, Recognizer};
use mdoc_session::leaving::{InTextCause, WrittenOutRemedy};

const TEXT: &str = "Anna Petrova wrote to Boris Ivanov about the lease.";

/// A new tab holding [`TEXT`], its two names proposed and not applied, or
/// with `applied` the first applied; the Replies tab showing.
fn document(d: &mut Driver, propose: bool, applied: bool) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(TEXT, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            if propose {
                let detections = ["Anna Petrova", "Boris Ivanov"]
                    .iter()
                    .filter(|name| !applied || **name == "Anna Petrova")
                    .map(|name| {
                        let start = TEXT.find(name).unwrap();
                        Detection {
                            range: start..start + name.len(),
                            category: Category::Person,
                            score: 1.,
                            recognizer: Recognizer::Model,
                        }
                    })
                    .collect();
                v.pii
                    .review_mut()
                    .ingest(TEXT, detections)
                    .expect("refusal fixture");
                v.review_changed(cx);
            }
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            if applied {
                // The finds stand for a scan's (#1821).
                v.pii.add_scan(Default::default());
                v.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
            }
            v.inspector = Inspector::Share;
            cx.notify();
        });
    })?;
    d.settle()
}

/// Show `refusal` on the active tab and capture it as `name`.
fn refused(d: &mut Driver, name: &str, refusal: Refusal) -> Result<()> {
    d.change(|w, _, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.copy_for_ai_refused(refusal, cx));
    })?;
    d.capture(name)
}

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    // Names proposed but none replaced yet.
    document(d, true, false)?;
    d.capture("replies-no-aliases")?;
    refused(
        d,
        "copy-refused-replace",
        Refusal::of(Readiness::LeftToReview(2), true, false),
    )?;
    // Never scanned: "Find names".
    document(d, false, false)?;
    refused(
        d,
        "copy-refused-find-names",
        Refusal::of(Readiness::NotReviewed, false, false),
    )?;
    // A completed scan with nothing proposed has no names to replace.
    d.change(|w, _, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.copy_refusal = None;
            v.pii.add_scan(Default::default());
            cx.notify();
        })
    })?;
    d.capture("replies-no-matches")?;
    // Applied, refused by the Vault's check: "Review", or no step.
    document(d, true, true)?;
    refused(
        d,
        "copy-refused-known-name",
        Refusal::of(Readiness::NamesNotReplaced(1), true, false),
    )?;
    refused(
        d,
        "copy-refused-changed",
        Refusal::of(Readiness::ChangedSinceReview, true, false),
    )?;
    refused(
        d,
        "copy-refused-not-reviewed",
        Refusal::of(Readiness::NotReviewed, true, false),
    )?;
    refused(d, "copy-refused-excluded", Refusal::excluded())?;
    refused(
        d,
        "copy-refused-checking",
        Refusal::of(Readiness::Checking, true, false),
    )?;
    // One name already replaced, another still pending in the same document.
    use mdoc_store::settings::InterfaceSize;
    crate::ui::tokens::set_interface_size(InterfaceSize::Large);
    super::languages::select(d, "ru")?;
    d.resize(720., 480.)?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.copy_refusal = None;
            let text = v.editor.read(cx).text().to_owned();
            let name = "Boris Ivanov";
            let start = text.find(name).unwrap();
            v.pii
                .review_mut()
                .add_manual(&text, start..start + name.len(), Category::Person)
                .unwrap();
            v.review_changed(cx);
            v.show_replies(window, cx);
        })
    })?;
    d.capture_with(
        "replies-mixed-large-ru",
        serde_json::json!({"viewport":[720.,480.]}),
    )?;
    crate::ui::tokens::set_interface_size(InterfaceSize::Default);
    super::languages::select(d, "en")?;
    d.resize(super::WIDTH, super::HEIGHT)?;
    // A known name where no alias can stand (#2024): what to change.
    for (name, text, wording, cause) in [
        (
            "copy-refused-formatting",
            "**Dee of 12 Harbour Street**, Leeds signed the lease.",
            "12 Harbour Street, Leeds",
            InTextCause::Formatting,
        ),
        (
            "copy-refused-footnote",
            "Dee signed the lease.[^Lee]\n\n[^Lee]: Before two witnesses.",
            "Lee",
            InTextCause::FootnoteLabel,
        ),
    ] {
        d.change(|w, window, cx| {
            w.new_tab(window, cx);
            w.active_view().unwrap().update(cx, |v, cx| {
                v.editor.update(cx, |e, cx| e.set_text(text, cx));
                if !v.replacements_open() {
                    v.toggle_replacements_panel(window, cx);
                }
                v.inspector = Inspector::Share;
                cx.notify();
            });
        })?;
        d.settle()?;
        let wording = wording.into();
        let known = Refusal::of(Readiness::NamesNotReplaced(1), true, false);
        let remedy = WrittenOutRemedy::EditText { wording, cause };
        refused(d, name, known.naming(Some(remedy)))?;
    }
    Ok(())
}
