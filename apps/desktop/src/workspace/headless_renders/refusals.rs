//! A refused Copy for AI: the "Not copied" notice with each step
//! ("Replace 2 and copy", "Review", "Find names") and with none (excluded
//! from AI, still checking), beside Replies. The shelf's rows are in `shelf`.
use super::{Driver, Result};
use crate::{document::Inspector, review::refusal::Refusal};
use mdoc_pii::{Category, wordings::InTextCause};
use mdoc_session::open::NotReady;

const TEXT: &str = "Anna Petrova wrote to Boris Ivanov about the lease.";

/// A new tab holding [`TEXT`], its two names proposed and not applied, or
/// with `applied` the first applied; the Replies tab showing.
fn document(d: &mut Driver, propose: bool, applied: bool) -> Result<()> {
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(TEXT.into(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            if propose {
                let names = [
                    ("Anna Petrova", Category::Person),
                    ("Boris Ivanov", Category::Person),
                ];
                v.scan_names(&names[..if applied { 1 } else { 2 }], cx);
            }
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            if applied {
                v.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
            }
            v.inspector = Inspector::Share;
            cx.notify();
        });
    })?;
    d.settle()
}

fn not_ready(why: NotReady) -> Refusal {
    Refusal::NotReady { why, title: None }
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
        not_ready(NotReady::Undecided {
            names: 2,
            proposals: 2,
        }),
    )?;
    // Never scanned: "Find names".
    document(d, false, false)?;
    refused(
        d,
        "copy-refused-find-names",
        not_ready(NotReady::NotScanned),
    )?;
    // A completed scan with nothing proposed has no names to replace.
    d.change(|w, _, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.copy_refusal = None;
            v.scan_found(Vec::new(), cx);
        })
    })?;
    d.capture("replies-no-matches")?;
    // Replaced, and still refused: "Review", or no step.
    document(d, true, true)?;
    refused(
        d,
        "copy-refused-kept",
        not_ready(NotReady::Kept {
            wording: "Boris Ivanov".into(),
        }),
    )?;
    refused(
        d,
        "copy-refused-unreadable",
        Refusal::NotReady {
            why: NotReady::Unreadable { id: "0".repeat(32) },
            title: Some("Witness statement".into()),
        },
    )?;
    refused(d, "copy-refused-excluded", Refusal::excluded())?;
    refused(d, "copy-refused-checking", Refusal::Checking)?;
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
            let range = start..start + name.len();
            v.act(cx, |open, vault| open.point(vault, range, Category::Person))
                .expect("pointed at");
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
                v.put_text(text.into(), cx);
                if !v.replacements_open() {
                    v.toggle_replacements_panel(window, cx);
                }
                v.inspector = Inspector::Share;
                cx.notify();
            });
        })?;
        d.settle()?;
        let wording = wording.into();
        refused(
            d,
            name,
            not_ready(NotReady::ChangeInText { wording, cause }),
        )?;
    }
    Ok(())
}
