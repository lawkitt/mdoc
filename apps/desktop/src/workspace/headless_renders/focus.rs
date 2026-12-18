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
    let names: [(&str, Category); 14] = [
        ("6001842/2026", Category::CaseNumber),
        ("Harrow & Finch Ltd", Category::Organization),
        ("7 Coopers Yard, Bristol BS1 9ZX", Category::Address),
        ("Maya Bennett", Category::Person),
        ("Flat 3, 41 Larch Road, Bristol BS6 9ZY", Category::Address),
        ("14 March 1988", Category::Date),
        ("QQ 12 34 56 C", Category::Identity),
        ("Ms Bennett", Category::Person),
        ("Mia", Category::Person),
        ("Daniel Bennett", Category::Person),
        ("Priya Shah", Category::Person),
        ("Elm Row Legal LLP", Category::Organization),
        ("maya.bennett@example.com", Category::Email),
        ("07700 900461", Category::Phone),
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
    // The agreement as converted from its DOCX, which stays the Original.
    let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/product-media/Settlement agreement.docx");
    let preview = mdoc_import::docx_preview::render_in_process(
        &mdoc_import::docx_preview::read_source(&source).map_err(|e| e.to_string())?,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        crate::document::preview::read_comment_marks,
        Default::default(),
        None,
    )
    .map_err(|e| e.to_string())?;
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.session.source = Some(source.clone());
            v.begin_preview(source.clone());
            v.preview.show();
            v.load_docx(source, preview, window, cx);
            v.preview.hide();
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
            // The agreement's own reading: Ms Bennett and Mia are Maya
            // Bennett, as a user links them; Daniel Bennett stays his own
            // person.
            let review = v.pii.review_mut();
            let identity_of = |review: &mdoc_pii::Review, wording: &str| {
                (review.variants().iter())
                    .find(|x| &*x.original == wording)
                    .map(|x| x.identity)
                    .expect("fixture name")
            };
            let maya = identity_of(review, "Maya Bennett");
            for other in ["Ms Bennett", "Mia"] {
                let other = identity_of(review, other);
                review.merge_identity(other, maya).expect("one person");
            }
            v.pii.set_decision_clock(|| "14:02".into());
            v.pii.add_scan(Default::default());
            v.review_changed(cx);
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.close_replacements(window, cx);
        });
    })?;
    d.settle()?;
    let applied = d.change(|w, _, cx| {
        w.active_view()
            .unwrap()
            .read(cx)
            .editor
            .read(cx)
            .text()
            .to_string()
    })?;
    // A capture's Tab walk types Tab into the text, indenting the line
    // under the caret: each capture takes that back.
    let restore = |d: &mut Driver| {
        let applied = applied.clone();
        d.change(move |w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| {
                for _ in 0..8 {
                    if v.editor.read(cx).text() == applied.as_str() {
                        break;
                    }
                    v.editor.update(cx, |e, cx| e.undo_step(window, cx));
                }
            });
        })
    };
    d.capture_with("focus-text", json!({}))?;
    restore(d)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("focus-for-ai", json!({}))?;
    // Original: the DOCX's pages in place of the text.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.show_reading_view(crate::document::ReadingView::Original, window, cx)
        });
    })?;
    d.capture_with("focus-original", json!({}))?;
    restore(d)?;
    // Compare's menu, then both pairs.
    let on_view =
        |d: &mut Driver, f: fn(&mut DocumentView, &mut Window, &mut Context<DocumentView>)| {
            d.change(|w, window, cx| {
                w.active_view()
                    .unwrap()
                    .update(cx, |v, cx| f(v, window, cx))
            })
        };
    use crate::document::{DocumentView, ReadingView, comparing::Pair};
    use gpui::{Context, Window};
    on_view(d, |v, window, cx| {
        v.show_reading_view(ReadingView::Text, window, cx);
        v.toggle_compare_menu(window, cx);
    })?;
    d.capture_with("compare-menu", json!({}))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.show_pair(Pair::Original, window, cx))?;
    d.capture_with("compare-original", json!({}))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.show_pair(Pair::ForAi, window, cx))?;
    d.capture_with("compare-for-ai", json!({}))?;
    restore(d)?;
    on_view(d, |v, window, cx| v.leave_pair(window, cx))?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.show_reading_view(crate::document::ReadingView::Text, window, cx)
        });
    })?;
    // The outline in the sidebar, the caret moved to Terms from it.
    d.change(|w, window, cx| {
        let view = w.active_view().unwrap();
        let terms = view.update(cx, |v, cx| {
            v.outline = true;
            let text = v.editor.read(cx).text().to_string();
            mdoc_editor::headings(&text)
                .into_iter()
                .find(|h| h.title == "Terms")
                .expect("the agreement has Terms")
                .offset
        });
        w.go_to_heading(terms, window, cx);
    })?;
    d.capture_with("focus-outline", json!({}))?;
    restore(d)?;
    // A link's card, then its address being typed.
    let link = |d: &mut Driver| {
        on_view(d, |v, _, cx| {
            v.editor.update(cx, |e, cx| {
                let at = e.text().find("agreed wording").expect("the words");
                e.set_selection(at..at + "agreed wording".len(), cx);
                e.set_link(None, "example.com/forms/reference", cx);
            })
        })
    };
    link(d)?;
    on_view(d, |v, _, cx| {
        let editor = v.editor.read(cx);
        let link = editor.link_at(editor.selection().start).expect("a link");
        v.show_link(link, cx);
    })?;
    d.capture_with("link-card", json!({}))?;
    restore(d)?;
    link(d)?;
    on_view(d, |v, window, cx| v.edit_link(window, cx))?;
    d.capture_with("link-edit", json!({}))?;
    restore(d)?;
    // Focus: the sidebar steps aside, the text stays where it was.
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    d.capture_with("focus-mode", json!({}))?;
    restore(d)?;
    d.change(|w, window, cx| w.toggle_focus(window, cx))?;
    // The name card on a replaced name, in the body: what it became, where,
    // and the way back.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.close_replacements(window, cx);
            let applied = v.pii.review().applied();
            let maya = (applied.iter())
                .find(|a| a.step.original() == "Maya Bennett")
                .expect("Maya Bennett")
                .step
                .identity;
            // Her first mention in the body, as Ms Bennett.
            let id = (applied.iter())
                .find(|a| a.step.identity == maya && a.step.original() == "Ms Bennett")
                .expect("Ms Bennett")
                .id;
            v.activate_annotation(crate::review::APPLIED_ID | id, window, cx);
        });
    })?;
    d.capture_with("focus-name-card", json!({}))?;
    // Its alias menu: a new alias, then names of its category, the rest
    // behind one row (#1432).
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("alias", window, cx));
    })?;
    d.capture_with("name-card-same-as", json!({}))?;
    // The smallest window, the card open on a long wording: it wraps
    // whole, its controls in.
    let open = |d: &mut Driver, wording: &'static str| {
        d.change(move |w, window, cx| {
            w.active_view().unwrap().update(cx, |v, cx| {
                v.render_card_step("close", window, cx);
                let id = (v.pii.review().applied().iter())
                    .find(|a| a.step.original() == wording)
                    .unwrap_or_else(|| panic!("{wording}"))
                    .id;
                v.activate_annotation(crate::review::APPLIED_ID | id, window, cx);
            });
        })
    };
    open(d, "Flat 3, 41 Larch Road, Bristol BS6 9ZY")?;
    d.resize(720., 480.)?;
    d.capture_with("name-card-narrow", json!({"viewport": [720., 480.]}))?;
    d.resize(1100., 760.)?;
    open(d, "Ms Bennett")?;
    // Keep in all places asks first: what leaves, Cancel or Keep.
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("ask-keep", window, cx));
    })?;
    d.capture_with("name-card-keep-confirm", json!({}))?;
    // Kept as written: the state, the wording AI sees, the way back.
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("keep", window, cx));
    })?;
    d.capture_with("name-card-kept", json!({}))?;
    // For AI at the smallest window with a name kept: its line leads with
    // the state, then what was replaced and kept, and wraps (#1436).
    d.resize(720., 480.)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(true, window, cx));
    })?;
    d.capture_with("for-ai-kept-narrow", json!({"viewport": [720., 480.]}))?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_for_ai(false, window, cx));
    })?;
    d.resize(1100., 760.)?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.render_card_step("undo", window, cx));
    })?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            v.close_pii_popup(&crate::review::PiiClosePopup, window, cx)
        });
    })?;
    // The smallest window: the same text, the header folded.
    d.resize(720., 480.)?;
    d.capture_with("focus-narrow", json!({"viewport": [720., 480.]}))?;
    d.resize(1100., 760.)
}
