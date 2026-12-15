//! Covered and hidden words stay out of the text layer that Find, selection
//! and Copy read (`visibility`), and visible ones stay in, on synthetic PDFs
//! built here: the cases agreed with the converter (#1833).

use std::sync::Arc;

use lopdf::{Dictionary, Document as Lopdf, Object, Stream, dictionary};

use crate::{NormRect, PageText, ViewOptions, extract_page_text, open_document};

/// A page's content and annotations; `extra` page entries as given.
#[derive(Default)]
struct Page {
    content: String,
    annots: Vec<Object>,
    extra: Dictionary,
    /// Give each annotation an appearance: a black box with "Overlay" on it.
    overlay: bool,
}

/// A word in 12 pt Helvetica with its baseline at (`x`, `y`), drawn after
/// `before` (a text render mode, a colour).
fn word(x: i64, y: i64, before: &str, text: &str) -> String {
    format!("BT /F1 12 Tf {before} {x} {y} Td ({text}) Tj ET\n")
}

fn numbers(v: &[f64]) -> Object {
    Object::Array(v.iter().map(|&n| Object::Real(n as f32)).collect())
}

/// A 100 × 20 grey image: its left third stripes of ink, its middle third
/// blank paper, its right third solid black.
fn scan() -> Stream {
    let mut pixels = Vec::with_capacity(2000);
    for _ in 0..20 {
        for x in 0..100u32 {
            pixels.push(match x {
                0..33 if (x / 2) % 2 == 0 => 0,
                0..33 => 255,
                33..66 => 255,
                _ => 0,
            });
        }
    }
    Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 100,
        "Height" => 20, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
        pixels,
    )
}

/// Draws [`scan`] over x 50–350, y 100–160 of the page.
const SCAN: &str = "q 300 0 0 60 50 100 cm /Im1 Do Q\n";

/// A font whose lowercase letters draw nothing, as an OCR layer's
/// GlyphLessFont: its glyphs have no outline to take a box from.
fn glyphless(doc: &mut Lopdf) -> Object {
    let empty = doc.add_object(Stream::new(dictionary! {}, b"500 0 d0".to_vec()));
    let mut procs = Dictionary::new();
    let mut differences = vec![Object::Integer(97)];
    for letter in 'a'..='z' {
        let name = letter.to_string().into_bytes();
        procs.set(name.clone(), empty);
        differences.push(Object::Name(name));
    }
    doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type3",
    "FontMatrix" => numbers(&[0.001, 0., 0., 0.001, 0., 0.]),
    "FontBBox" => numbers(&[0., 0., 500., 700.]), "CharProcs" => procs,
    "Encoding" => dictionary! { "Differences" => differences },
    "FirstChar" => 97, "LastChar" => 122,
    "Widths" => numbers(&[500.; 26]), "Resources" => dictionary! {} })
        .into()
}

/// A PDF of 400 × 400 `pages`, with Helvetica as `/F1`, [`glyphless`] as
/// `/F2`, [`scan`] as `/Im1`, and zero fill and stroke alphas as `/Clear`
/// and `/ClearStroke`.
fn pdf(pages: Vec<Page>) -> Vec<u8> {
    let mut doc = Lopdf::with_version("1.7");
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1",
    "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let glyphless = glyphless(&mut doc);
    let image = doc.add_object(scan());
    let resources = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font, "F2" => glyphless },
        "XObject" => dictionary! { "Im1" => image },
        "ExtGState" => dictionary! { "Clear" => dictionary! { "ca" => 0 },
            "ClearStroke" => dictionary! { "CA" => 0 } },
    });
    let overlay = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form",
        "BBox" => numbers(&[0., 0., 50., 20.]), "Resources" => resources },
        b"0 g 0 0 50 20 re f 1 g BT /F1 8 Tf 2 6 Td (Overlay) Tj ET".to_vec(),
    ));
    let parent = doc.new_object_id();
    let mut kids = Vec::new();
    for mut page in pages {
        if page.overlay {
            for annot in &mut page.annots {
                if let Object::Dictionary(dict) = annot {
                    dict.set("AP", dictionary! { "N" => overlay });
                }
            }
        }
        let content = doc.add_object(Stream::new(dictionary! {}, page.content.into_bytes()));
        let mut dict = dictionary! {
            "Type" => "Page", "Parent" => parent, "Resources" => resources,
            "MediaBox" => numbers(&[0., 0., 400., 400.]), "Contents" => content,
            "Annots" => page.annots,
        };
        dict.extend(&page.extra);
        kids.push(Object::Reference(doc.add_object(dict)));
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        parent,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => parent });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// An annotation of `subtype` over `rect`, with `more` entries.
fn annot(subtype: &str, rect: [f64; 4], more: Dictionary) -> Object {
    let mut dict =
        dictionary! { "Type" => "Annot", "Subtype" => subtype, "Rect" => numbers(&rect) };
    dict.extend(&more);
    Object::Dictionary(dict)
}

/// Each page's text layer as the viewer reads it, opened under `options`;
/// the source bytes are checked unchanged afterwards.
fn layers_with(bytes: Vec<u8>, options: ViewOptions) -> Vec<PageText> {
    let source = Arc::new(bytes);
    let before = source.as_ref().clone();
    let (doc, _) = open_document(source.clone().into(), None, options).unwrap();
    let pages = (0..doc.pages().len())
        .map(|i| extract_page_text(&doc, i).unwrap())
        .collect();
    assert_eq!(*source, before, "the source bytes never change");
    pages
}

fn layers(bytes: Vec<u8>) -> Vec<PageText> {
    layers_with(bytes, ViewOptions::default())
}

/// The top of each Find hit for `needle` on `page`.
fn hits(page: &PageText, needle: &str) -> Vec<f32> {
    page.find_matches(needle)
        .iter()
        .map(|m| m.first().map_or(-1., |r: &NormRect| r.y))
        .collect()
}

/// "Alice" at baseline 300 under `cover`, and again visible at baseline 200
/// (top near 0.48 of the page).
fn covered_and_visible(content_after: &str, annots: Vec<Object>) -> Vec<u8> {
    pdf(vec![Page {
        content: format!(
            "{}{}{content_after}",
            word(50, 300, "", "Alice"),
            word(50, 200, "", "Alice")
        ),
        annots,
        ..Page::default()
    }])
}

/// The box over the first "Alice".
const OVER_ALICE: [f64; 4] = [45., 295., 95., 315.];

fn only_visible_alice(page: &PageText) -> bool {
    let found = hits(page, "alice");
    found.len() == 1 && found[0] > 0.4
}

#[test]
fn an_unapplied_redaction_hides_whatever_its_flags() {
    for flags in [0, 2, 4, 32, 2 | 4 | 32] {
        let redact = annot("Redact", OVER_ALICE, dictionary! { "F" => flags });
        let page = &layers(covered_and_visible("", vec![redact]))[0];
        assert!(only_visible_alice(page), "flags {flags}");
        assert_eq!(page.text().matches("Alice").count(), 1, "flags {flags}");
    }
}

#[test]
fn a_redactions_overlay_text_is_out_with_what_it_covers() {
    let redact = annot(
        "Redact",
        OVER_ALICE,
        dictionary! { "OverlayText" => Object::string_literal("Overlay") },
    );
    let page = &layers(pdf(vec![Page {
        content: format!(
            "{}{}",
            word(50, 300, "", "Alice"),
            word(50, 200, "", "Alice")
        ),
        annots: vec![redact],
        overlay: true,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert!(hits(page, "overlay").is_empty());
}

#[test]
fn an_opaque_filled_square_hides_and_a_see_through_one_does_not() {
    let square = |more: Dictionary| annot("Square", OVER_ALICE, more);
    for (case, more) in [
        ("black", dictionary! { "IC" => numbers(&[0.]) }),
        ("white", dictionary! { "IC" => numbers(&[1., 1., 1.]) }),
        // Any colour hides: an opaque box is a cover (#1833).
        ("red", dictionary! { "IC" => numbers(&[1., 0., 0.]) }),
        (
            "print flag",
            dictionary! { "IC" => numbers(&[0.]), "F" => 4 },
        ),
    ] {
        let page = &layers(covered_and_visible("", vec![square(more)]))[0];
        assert!(only_visible_alice(page), "{case}");
    }
    for (case, more) in [
        (
            "translucent",
            dictionary! { "IC" => numbers(&[0.]), "CA" => 0.5 },
        ),
        ("outline only", dictionary! { "C" => numbers(&[0.]) }),
        ("hidden", dictionary! { "IC" => numbers(&[0.]), "F" => 2 }),
        ("no view", dictionary! { "IC" => numbers(&[0.]), "F" => 32 }),
    ] {
        let page = &layers(covered_and_visible("", vec![square(more)]))[0];
        assert_eq!(hits(page, "alice").len(), 2, "{case}");
    }
}

#[test]
fn a_dark_highlight_hides_only_the_lines_under_its_quads() {
    // Its /Rect spans both lines; its one quad lies over the first.
    let quad = numbers(&[45., 315., 95., 315., 45., 295., 95., 295.]);
    let highlight = |colour: &[f64], more: Dictionary| {
        let mut entries = dictionary! { "C" => numbers(colour), "QuadPoints" => quad.clone() };
        entries.extend(&more);
        annot("Highlight", [45., 195., 95., 315.], entries)
    };
    let page = &layers(covered_and_visible(
        "",
        vec![highlight(&[0., 0., 0.], dictionary! {})],
    ))[0];
    assert!(only_visible_alice(page));
    for (case, colour, more) in [
        ("yellow", [1., 1., 0.], dictionary! {}),
        ("translucent", [0., 0., 0.], dictionary! { "CA" => 0.5 }),
        ("hidden", [0., 0., 0.], dictionary! { "F" => 2 }),
    ] {
        let page = &layers(covered_and_visible("", vec![highlight(&colour, more)]))[0];
        assert_eq!(hits(page, "alice").len(), 2, "{case}");
    }
}

#[test]
fn a_dark_comment_highlight_stays_a_cover_when_the_rail_shows_comments() {
    let highlight = annot(
        "Highlight",
        OVER_ALICE,
        dictionary! { "C" => numbers(&[0.]), "Contents" => Object::string_literal("why") },
    );
    let options = ViewOptions {
        hide_comment_annotations: true,
    };
    let page = &layers_with(covered_and_visible("", vec![highlight]), options)[0];
    assert!(only_visible_alice(page));

    // Red on red: the rail still shows the comment, and the word stays out.
    let red = annot(
        "Highlight",
        [245., 95., 295., 115.],
        dictionary! { "C" => numbers(&[1., 0., 0.]), "Contents" => Object::string_literal("why") },
    );
    let content = format!(
        "{}{}",
        word(50, 200, "", "Alice"),
        word(250, 100, "1 0 0 rg", "Alice")
    );
    let page = &layers_with(
        pdf(vec![Page {
            content,
            annots: vec![red],
            ..Page::default()
        }]),
        options,
    )[0];
    assert!(only_visible_alice(page));
}

#[test]
fn paint_over_text_or_in_its_colour_hides_it() {
    for (case, after) in [
        ("black box drawn later", "0 g 45 295 50 20 re f\n"),
        ("white box drawn later", "1 g 45 295 50 20 re f\n"),
        ("image drawn later", "q 50 0 0 20 45 295 cm /Im1 Do Q\n"),
        (
            "one fill of two boxes",
            "0 g 45 295 50 20 re 200 20 10 10 re f\n",
        ),
    ] {
        let page = &layers(covered_and_visible(after, vec![]))[0];
        assert!(only_visible_alice(page), "{case}");
    }
    let page = &layers(covered_and_visible(&word(50, 100, "1 g", "Alice"), vec![]))[0];
    assert_eq!(hits(page, "alice").len(), 2, "white on the white page");

    let on_black = format!("0 g 45 95 50 20 re f\n{}", word(50, 100, "1 g", "Alice"));
    let page = &layers(covered_and_visible(&on_black, vec![]))[0];
    assert_eq!(hits(page, "alice").len(), 3, "white on a black fill");

    let on_grey = "0.8 g 0 0 400 400 re f\n0 g\n".to_string();
    let page = &layers(pdf(vec![Page {
        content: on_grey + &word(50, 300, "", "Alice"),
        ..Page::default()
    }]))[0];
    assert_eq!(
        hits(page, "alice").len(),
        1,
        "a fill drawn before is a background"
    );
}

#[test]
fn a_partly_covered_word_goes_and_the_rest_of_its_line_stays() {
    // "Partial" spans about x 50–88; the mark holds its first 60 %.
    for (case, extra) in [
        ("upright", dictionary! {}),
        ("turned page", dictionary! { "Rotate" => 90 }),
    ] {
        let page = &layers(pdf(vec![Page {
            content: word(50, 300, "", "Partial Kept"),
            annots: vec![annot("Redact", [45., 295., 73., 315.], dictionary! {})],
            extra,
            ..Page::default()
        }]))[0];
        let letters: String = page.text().split_whitespace().collect();
        assert_eq!(letters, "Kept", "{case}");
    }
}

#[test]
fn stroked_text_is_judged_like_filled_text() {
    for (case, before) in [
        ("transparent stroke", "/ClearStroke gs 1 Tr"),
        ("white stroke on white", "1 G 1 Tr"),
    ] {
        let page = &layers(covered_and_visible(
            &word(250, 100, before, "Alice"),
            vec![],
        ))[0];
        assert_eq!(hits(page, "alice").len(), 2, "{case}");
    }
    let page = &layers(pdf(vec![Page {
        content: word(50, 300, "2 Tr", "Alice"),
        ..Page::default()
    }]))[0];
    assert_eq!(
        hits(page, "alice").len(),
        1,
        "filled and stroked, found once"
    );
}

#[test]
fn text_drawn_at_no_size_or_without_ink_is_out() {
    let content = format!(
        "{}BT /F1 0 Tf 250 300 Td (Alice) Tj ET\nBT /F2 12 Tf 250 100 Td (alice) Tj ET\n",
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
}

#[test]
fn invisible_text_counts_only_over_ink_it_can_stand_for() {
    let invisible = |x, text| word(x, 120, "3 Tr", text);
    let content = format!(
        "{SCAN}{}{}{}{}",
        invisible(60, "Inked"),
        invisible(170, "Blank"),
        invisible(270, "Solid"),
        word(50, 300, "3 Tr", "Nowhere"),
    );
    let page = &layers(pdf(vec![Page {
        content: content.clone(),
        ..Page::default()
    }]))[0];
    assert_eq!(hits(page, "inked").len(), 1, "OCR over ink");
    assert!(hits(page, "blank").is_empty(), "over blank paper");
    assert!(hits(page, "solid").is_empty(), "over a solid block");
    assert!(hits(page, "nowhere").is_empty(), "over no image");

    // An OCR font draws no glyph outlines; its words still find their ink.
    let ocr_font = format!("{SCAN}BT 3 Tr /F2 12 Tf 60 120 Td (ocr) Tj ET\n");
    let page = &layers(pdf(vec![Page {
        content: ocr_font,
        ..Page::default()
    }]))[0];
    assert_eq!(hits(page, "ocr").len(), 1, "OCR in a font without outlines");

    // The scan painted over in white, a rule drawn across where it was.
    let painted_over = format!(
        "{SCAN}1 g 50 100 300 60 re f\n0 g 50 125 300 2 re f\n{}",
        invisible(60, "Inked")
    );
    let page = &layers(pdf(vec![Page {
        content: painted_over,
        ..Page::default()
    }]))[0];
    assert!(
        hits(page, "inked").is_empty(),
        "OCR over a scan painted over"
    );

    let redact = annot("Redact", [55., 110., 130., 140.], dictionary! {});
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![redact],
        ..Page::default()
    }]))[0];
    assert!(hits(page, "inked").is_empty(), "OCR under a redaction");
}

#[test]
fn an_image_only_page_has_no_text() {
    let page = &layers(pdf(vec![Page {
        content: SCAN.into(),
        ..Page::default()
    }]))[0];
    assert!(page.text().trim().is_empty());
}

#[test]
fn a_cover_maps_through_rotation_and_the_crop_box() {
    for (case, extra) in [
        ("rotated", dictionary! { "Rotate" => 90 }),
        (
            "cropped",
            dictionary! { "CropBox" => numbers(&[20., 20., 380., 380.]) },
        ),
        (
            "both",
            dictionary! { "Rotate" => 90, "CropBox" => numbers(&[20., 20., 380., 380.]) },
        ),
    ] {
        let page = &layers(pdf(vec![Page {
            content: format!(
                "{}{}",
                word(50, 300, "", "Alice"),
                word(250, 100, "", "Alice")
            ),
            annots: vec![annot("Redact", OVER_ALICE, dictionary! {})],
            extra,
            ..Page::default()
        }]))[0];
        assert_eq!(hits(page, "alice").len(), 1, "{case}");
    }
}

#[test]
fn a_word_covered_on_one_page_stays_visible_on_the_next() {
    let pages = layers(pdf(vec![
        Page {
            content: word(50, 300, "", "Alice"),
            annots: vec![annot("Redact", OVER_ALICE, dictionary! {})],
            ..Page::default()
        },
        Page {
            content: word(50, 300, "", "Alice"),
            ..Page::default()
        },
    ]));
    assert!(hits(&pages[0], "alice").is_empty());
    assert_eq!(hits(&pages[1], "alice").len(), 1);
}

#[test]
fn malformed_annotations_keep_the_text_and_mark_the_page_uncertain() {
    let page = &layers(pdf(vec![Page {
        content: word(50, 300, "", "Alice"),
        extra: dictionary! { "Annots" => 7 },
        ..Page::default()
    }]))[0];
    assert_eq!(hits(page, "alice").len(), 1);
    assert!(page.is_uncertain());

    let unplaced = annot("Redact", OVER_ALICE, dictionary! {});
    let Object::Dictionary(mut unplaced) = unplaced else {
        unreachable!()
    };
    unplaced.set("Rect", Object::Reference((999, 0)));
    let page = &layers(pdf(vec![Page {
        content: word(50, 300, "", "Alice"),
        annots: vec![Object::Dictionary(unplaced)],
        ..Page::default()
    }]))[0];
    assert!(page.is_uncertain(), "a cover whose place can't be read");
}

#[test]
fn transparent_or_clipped_out_text_is_out() {
    let content = format!(
        "{}q /Clear gs {}Q\nq 0 0 10 10 re W n {}Q\n",
        word(50, 200, "", "Alice"),
        word(50, 300, "", "Alice"),
        word(200, 300, "", "Alice"),
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
}

/// Select All and Copy hand the host the visible text only, page by page;
/// a page that could not be judged makes the copy uncertain;
/// another command first supersedes a Copy still waiting for its pages.
#[gpui::test]
fn select_all_copies_only_what_shows(cx: &mut gpui::TestAppContext) {
    use std::{cell::RefCell, rc::Rc};

    use crate::{PdfEvent, PdfStyle, PdfView, SourceCopy};

    let redact = annot("Redact", OVER_ALICE, Dictionary::new());
    let bytes = |second: Vec<Object>| {
        pdf(vec![
            Page {
                content: format!(
                    "{}{}",
                    word(50, 300, "", "Alice"),
                    word(50, 200, "", "Alice")
                ),
                annots: vec![redact.clone()],
                ..Page::default()
            },
            Page {
                content: word(50, 300, "", "Bob"),
                annots: second,
                ..Page::default()
            },
        ])
    };
    // A cover whose box can't be read: the page is not judged clean.
    let unreadable = annot(
        "Redact",
        [0.; 4],
        dictionary! { "Rect" => Object::Reference((999, 0)) },
    );
    for (second, uncertain) in [(vec![], false), (vec![unreadable], true)] {
        let source = Arc::new(bytes(second));
        let (view, cx) = cx.add_window_view(|_, cx| {
            PdfView::with_options(
                crate::PdfSource::Bytes {
                    bytes: source.clone().into(),
                    password: None,
                },
                Rc::new(PdfStyle::default),
                Rc::new(|| 1.0),
                ViewOptions::default(),
                cx,
            )
        });
        let copies = Rc::new(RefCell::new(Vec::new()));
        let seen = copies.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, event: &PdfEvent, _| {
                if let PdfEvent::Copy(copy) = event {
                    seen.borrow_mut().push(copy.clone());
                }
            })
            .detach()
        });
        cx.run_until_parked();
        // A command run while a Copy waits for its pages supersedes it.
        cx.update(|window, cx| {
            window.focus(&view.read(cx).focus_handle(cx), cx);
            crate::bind_keys(cx);
        });
        view.update(cx, |view, cx| {
            view.select_all(cx);
            view.copy(cx);
        });
        cx.simulate_keystrokes("pagedown");
        cx.run_until_parked();
        assert!(copies.borrow().is_empty(), "superseded");
        view.update(cx, |view, cx| {
            view.select_all(cx);
            view.copy(cx);
        });
        cx.run_until_parked();
        assert_eq!(
            *copies.borrow(),
            [SourceCopy {
                text: "Alice\n\nBob".into(),
                uncertain
            }]
        );
    }
}

/// Quads of `n` small boxes in the page's far corner, away from any word.
fn far_quads(n: usize) -> Object {
    let quad = [380., 390., 390., 390., 380., 380., 390., 380.];
    numbers(&quad.repeat(n))
}

/// Past the bounds on what is read, marks fail closed as the converter's
/// do: a mark with more quads than are read covers its `/Rect`, and a page
/// with more covering boxes, or a covering mark past the entries read, is
/// covered whole.
#[test]
fn marks_past_the_bounds_cover() {
    let quads = |n| {
        annot(
            "Redact",
            OVER_ALICE,
            dictionary! { "QuadPoints" => far_quads(n) },
        )
    };
    let page = &layers(covered_and_visible("", vec![quads(1000)]))[0];
    assert_eq!(hits(page, "alice").len(), 2, "1,000 quads are read");
    let page = &layers(covered_and_visible("", vec![quads(1001)]))[0];
    assert!(only_visible_alice(page), "past them, the /Rect");

    let far = [380., 380., 390., 390.];
    let many: Vec<Object> = (0..5)
        .map(|_| {
            annot(
                "Redact",
                far,
                dictionary! { "QuadPoints" => far_quads(1000) },
            )
        })
        .collect();
    let page = &layers(covered_and_visible("", many))[0];
    assert!(hits(page, "alice").is_empty(), "past 4,096 boxes, the page");

    let mut annots: Vec<Object> = (0..10_000)
        .map(|_| annot("Link", far, Dictionary::new()))
        .collect();
    annots.push(annot("Redact", far, Dictionary::new()));
    let page = &layers(covered_and_visible("", annots))[0];
    assert!(
        hits(page, "alice").is_empty(),
        "a cover past 10,000 entries"
    );
}

/// How often `word` stands on `page` as itself: its Find hits less those
/// inside the longer `listed` words holding it.
fn standing(page: &PageText, word: &str, listed: &[&str]) -> usize {
    let inside: usize = listed
        .iter()
        .filter(|v| **v != word && v.contains(word))
        .map(|v| page.find_matches(v).len() * v.matches(word).count())
        .sum();
    page.find_matches(word).len().saturating_sub(inside)
}

/// The converter's own fixtures and oracle (`tests/fixtures/visibility`,
/// from pdf-inspector): on every page the text layer holds each word the
/// Markdown holds, as often, and none it leaves out.
#[test]
fn the_text_layer_holds_the_converters_words() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/visibility");
    let oracle: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let fixtures = oracle["fixtures"].as_array().unwrap();
    let mut listed: Vec<&str> = fixtures
        .iter()
        .map(|f| f["file"].as_str().unwrap())
        .collect();
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".pdf"))
        .collect();
    listed.sort_unstable();
    on_disk.sort_unstable();
    assert_eq!(listed, on_disk, "every fixture is in the oracle");
    let strings = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap().to_owned())
            .collect()
    };
    let mut wrong = Vec::new();
    let mut leftovers: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
    for fixture in fixtures {
        let file = fixture["file"].as_str().unwrap();
        let pages = layers(std::fs::read(dir.join(file)).unwrap());
        for want in fixture["pages"].as_array().unwrap() {
            let n = want["page"].as_u64().unwrap() as usize;
            let (mut words_in, mut words_out) = (strings(&want["in"]), strings(&want["out"]));
            // Case 7: the converter reads this scan with OCR, which reads
            // every layer word (pdf-inspector#29); the viewer keeps them
            // over the scan's ink.
            if file == "invisible_ocr_layer.pdf" {
                words_in.append(&mut words_out);
            }
            let all: Vec<&str> = words_in
                .iter()
                .chain(&words_out)
                .map(String::as_str)
                .collect();
            let page = &pages[n - 1];
            for word in &words_in {
                let (has, wants) = (
                    standing(page, word, &all),
                    words_in.iter().filter(|w| *w == word).count(),
                );
                if has != wants {
                    wrong.push(format!("{file} p{n}: {word} {has}×, wants {wants}×"));
                }
            }
            for word in &words_out {
                if standing(page, word, &all) > 0 {
                    wrong.push(format!("{file} p{n}: {word} must be out"));
                }
            }
            // Nor any piece of one: what is left once the words kept are
            // taken out holds no part of a word left out, the fixtures'
            // shared paragraph aside (below).
            let mut rest = page.text();
            let mut kept: Vec<&String> = words_in.iter().collect();
            kept.sort_by_key(|w| std::cmp::Reverse(w.len()));
            for word in kept {
                rest = rest.replace(word.as_str(), " ");
            }
            let pieces: Vec<String> = rest
                .split_whitespace()
                .filter(|p| p.len() >= 4)
                .map(str::to_owned)
                .collect();
            if !pieces.is_empty() {
                leftovers.push((format!("{file} p{n}"), pieces, words_out.clone()));
            }
        }
    }
    // Every page with text carries the same plain paragraph: its words
    // stand on all of them, and a piece of a hidden word on one.
    let shared: Vec<&String> = leftovers[0]
        .1
        .iter()
        .filter(|w| leftovers.iter().all(|(_, pieces, _)| pieces.contains(w)))
        .collect();
    for (page, pieces, words_out) in &leftovers {
        for piece in pieces.iter().filter(|p| !shared.contains(p)) {
            if words_out.iter().any(|w| w.contains(piece.as_str())) {
                wrong.push(format!("{page}: {piece:?} is part of a word left out"));
            }
        }
    }
    wrong.dedup();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
