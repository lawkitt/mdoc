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
    /// Appearances: the annotation at each index drawn by a form of that
    /// box and content (Helvetica as `/F1`).
    appearances: Vec<(usize, [f64; 4], String)>,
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

/// A Type3 font whose "A" and "B" paint their boxes: "A" 1000 units wide,
/// "B" 200.
fn blocks(doc: &mut Lopdf) -> Object {
    let mut procs = Dictionary::new();
    for (name, proc) in [
        ("A", "1000 0 d0 0 0 1000 700 re f"),
        ("B", "200 0 d0 0 0 200 700 re f"),
    ] {
        let stream = Stream::new(dictionary! {}, proc.as_bytes().to_vec());
        procs.set(name, doc.add_object(stream));
    }
    doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type3",
    "FontMatrix" => numbers(&[0.001, 0., 0., 0.001, 0., 0.]),
    "FontBBox" => numbers(&[0., 0., 1000., 700.]), "CharProcs" => procs,
    "Encoding" => dictionary! { "Differences" => vec![65.into(), "A".into(), "B".into()] },
    "FirstChar" => 65, "LastChar" => 66,
    "Widths" => numbers(&[1000., 200.]), "Resources" => dictionary! {} })
        .into()
}

/// A PDF of 400 × 400 `pages`, with Helvetica as `/F1`, [`glyphless`] as
/// `/F2`, Times as `/F3`, [`blocks`] as `/F4`, Liberation Sans embedded
/// with "0" its width and "1" none as `/F5`, [`scan`] as `/Im1`, zero fill and stroke alphas as `/Clear`
/// and `/ClearStroke`, and half fill alpha as `/Half`.
fn pdf(pages: Vec<Page>) -> Vec<u8> {
    let mut doc = Lopdf::with_version("1.7");
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1",
    "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let glyphless = glyphless(&mut doc);
    let blocks = blocks(&mut doc);
    let sans = include_bytes!("../../../resources/fonts/LiberationSans-Regular.ttf");
    let sans = doc.add_object(Stream::new(dictionary! {}, sans.to_vec()));
    let zero = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "TrueType",
    "BaseFont" => "LiberationSans", "FirstChar" => 48, "LastChar" => 49,
    "Widths" => numbers(&[556., 0.]), "Encoding" => "WinAnsiEncoding",
    "FontDescriptor" => dictionary! {
        "Type" => "FontDescriptor", "FontName" => "LiberationSans", "Flags" => 32,
        "FontBBox" => numbers(&[-203., -303., 1050., 910.]), "ItalicAngle" => 0,
        "Ascent" => 905, "Descent" => -212, "CapHeight" => 716, "StemV" => 80,
        "FontFile2" => sans } });
    let times = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1",
    "BaseFont" => "Times-Roman", "Encoding" => "WinAnsiEncoding" });
    let image = doc.add_object(scan());
    let resources = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font, "F2" => glyphless, "F3" => times, "F4" => blocks,
            "F5" => zero },
        "XObject" => dictionary! { "Im1" => image },
        "ExtGState" => dictionary! { "Clear" => dictionary! { "ca" => 0 },
            "ClearStroke" => dictionary! { "CA" => 0 }, "Half" => dictionary! { "ca" => 0.5 } },
    });
    let parent = doc.new_object_id();
    let mut kids = Vec::new();
    for mut page in pages {
        for (i, bbox, content) in std::mem::take(&mut page.appearances) {
            let form = doc.add_object(Stream::new(
                dictionary! { "Type" => "XObject", "Subtype" => "Form",
                "BBox" => numbers(&bbox), "Resources" => resources },
                content.into_bytes(),
            ));
            if let Object::Dictionary(dict) = &mut page.annots[i] {
                dict.set("AP", dictionary! { "N" => form });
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
fn a_marks_own_text_is_never_the_pages() {
    // A redaction whose /Rect spans both lines, one quad over the first;
    // its appearance draws "Overlay" inside the /Rect but outside the quad.
    let quad = numbers(&[45., 315., 95., 315., 45., 295., 95., 295.]);
    let redact = annot(
        "Redact",
        [45., 195., 300., 315.],
        dictionary! { "QuadPoints" => quad, "OverlayText" => Object::string_literal("Overlay") },
    );
    let page = &layers(pdf(vec![Page {
        content: format!(
            "{}{}",
            word(50, 300, "", "Alice"),
            word(50, 200, "", "Alice")
        ),
        annots: vec![redact],
        appearances: vec![(
            0,
            [0., 0., 255., 120.],
            "0 g 0 100 50 20 re f BT /F1 8 Tf 150 60 Td (Overlay) Tj ET".into(),
        )],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert!(hits(page, "overlay").is_empty());
}

#[test]
fn a_covered_fields_whole_value_is_out() {
    // The mark holds 60 % of the widget, not the value drawn at its left.
    let widget = annot(
        "Widget",
        [50., 290., 250., 310.],
        dictionary! { "FT" => "Tx", "V" => Object::string_literal("Alice") },
    );
    let redact = annot("Redact", [130., 290., 250., 310.], dictionary! {});
    let page = &layers(pdf(vec![Page {
        content: word(50, 200, "", "Alice"),
        annots: vec![widget, redact],
        appearances: vec![(
            0,
            [0., 0., 200., 20.],
            "BT /F1 12 Tf 2 5 Td (Alice) Tj ET".into(),
        )],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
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

/// Select All and Copy hand the host the visible text only, page by page:
/// no covered word, an embedded OCR word only over its scan's ink; a page
/// that could not be judged (a cover it can't place, more paints than it
/// judges) makes the copy uncertain; another command first supersedes a
/// Copy still waiting for its pages.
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
    // OCR over the scan's ink is verified; over its blank paper, rejected.
    let ocr = pdf(vec![Page {
        content: format!(
            "{SCAN}{}{}",
            word(60, 120, "3 Tr", "Inked"),
            word(170, 120, "3 Tr", "Blank")
        ),
        ..Page::default()
    }]);
    // Past the paints judged, a word painted over keeps its text.
    let overflow = pdf(vec![Page {
        content: format!(
            "{}{}1 g 45 295 50 20 re f\n",
            "0 g 0 0 1 1 re f\n".repeat(10_001),
            word(50, 300, "", "Alice")
        ),
        ..Page::default()
    }]);
    for (case, source, text, uncertain) in [
        ("covered", bytes(vec![]), "Alice\n\nBob", false),
        (
            "unplaced cover",
            bytes(vec![unreadable]),
            "Alice\n\nBob",
            true,
        ),
        ("OCR", ocr, "Inked", false),
        ("paint overflow", overflow, "Alice", true),
    ] {
        let source = Arc::new(source);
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
        assert!(copies.borrow().is_empty(), "{case}: superseded");
        view.update(cx, |view, cx| {
            view.select_all(cx);
            view.copy(cx);
        });
        cx.run_until_parked();
        assert_eq!(
            *copies.borrow(),
            [SourceCopy {
                text: text.into(),
                document: text.into(),
                uncertain
            }],
            "{case}"
        );
    }
}

#[test]
fn a_redactions_quads_cover_when_its_rect_cant_be_read() {
    let quad = numbers(&[45., 315., 95., 315., 45., 295., 95., 295.]);
    let Object::Dictionary(mut redact) =
        annot("Redact", OVER_ALICE, dictionary! { "QuadPoints" => quad })
    else {
        unreachable!()
    };
    redact.set("Rect", Object::Reference((999, 0)));
    let page = &layers(covered_and_visible("", vec![Object::Dictionary(redact)]))[0];
    assert!(only_visible_alice(page));
    assert!(page.is_uncertain());
}

#[test]
fn a_squares_margins_leave_the_box_it_paints() {
    // /RD is left, top, right, bottom: a bottom margin of 20 leaves the
    // upper half painted, over the name; the lower half, where the other
    // order would paint, shows its word.
    let square = annot(
        "Square",
        [40., 100., 150., 140.],
        dictionary! { "IC" => numbers(&[0.]), "RD" => numbers(&[0., 0., 0., 20.]) },
    );
    let page = &layers(pdf(vec![Page {
        content: format!(
            "{}{}{}",
            word(50, 125, "", "Alice"),
            word(50, 104, "", "Amber"),
            word(50, 200, "", "Alice")
        ),
        annots: vec![square],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert_eq!(hits(page, "amber").len(), 1);
}

#[test]
fn a_file_cant_turn_a_cover_off_with_mdocs_own_key() {
    let square = || {
        annot(
            "Square",
            OVER_ALICE,
            dictionary! { "IC" => numbers(&[0.]), "F" => 0, "MdocOriginalF" => 2 },
        )
    };
    for hide_comment_annotations in [false, true] {
        let options = ViewOptions {
            hide_comment_annotations,
        };
        let page = &layers_with(covered_and_visible("", vec![square()]), options)[0];
        assert!(
            only_visible_alice(page),
            "comments hidden: {hide_comment_annotations}"
        );
    }
}

#[test]
fn a_cmyk_highlight_is_judged_in_the_converters_colour() {
    // Grey-brown in CMYK: contrast with black about 2.5 by the converter's
    // conversion, so it hides black text.
    let highlight = annot(
        "Highlight",
        OVER_ALICE,
        dictionary! { "C" => numbers(&[0.25, 0.25, 0.25, 0.45]) },
    );
    let page = &layers(covered_and_visible("", vec![highlight]))[0];
    assert!(only_visible_alice(page));
}

#[test]
fn a_squeezed_run_touching_a_redaction_is_out() {
    // At 20 % horizontal scale the run is too narrow to place its words:
    // a redaction over its first quarter takes it whole.
    let redact = annot("Redact", [49., 297., 51.5, 312.], dictionary! {});
    let content = format!(
        "BT /F1 12 Tf 20 Tz 50 300 Td (Alice) Tj ET\n{}",
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![redact],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
}

#[test]
fn a_line_over_a_blank_scan_is_no_ink_for_its_ocr() {
    let content = format!(
        "{SCAN}0 G 2 w 160 124 m 240 124 l S\n{}",
        word(170, 120, "3 Tr", "BLANK")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(hits(page, "blank").is_empty());
}

#[test]
fn a_separate_stroke_does_not_bring_back_hidden_text() {
    // White on white, then a different word stroked in black at the same
    // place: the first stays hidden, the second shows.
    let content = format!(
        "{}{}{}",
        word(50, 300, "1 g", "Alice"),
        word(50, 300, "1 Tr 0 G", "Amber"),
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert_eq!(hits(page, "amber").len(), 1);
}

#[test]
fn an_actual_text_span_is_covered_whole() {
    // The redaction holds 60 % of the span: all of "Smith" too.
    let redact = annot("Redact", [48., 295., 86., 315.], dictionary! {});
    let content = format!(
        "/Span <</ActualText (Alice Smith)>> BDC {}EMC\n{}",
        word(50, 300, "", "Alice Smith"),
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![redact],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert!(hits(page, "smith").is_empty());
}

#[test]
fn a_tj_gap_splits_what_a_redaction_judges() {
    // One `TJ`, its second word ten ems on: the redaction over the first
    // takes it, and the second stays.
    let redact = annot("Redact", OVER_ALICE, dictionary! {});
    let content = format!(
        "BT /F1 12 Tf 50 300 Td [(Alice) -10000 (Kept)] TJ ET\n{}",
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![redact],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert_eq!(hits(page, "kept").len(), 1);
}

#[test]
fn a_redactions_good_quads_cover_beside_broken_ones() {
    let quad = [45., 315., 95., 315., 45., 295., 95., 295.];
    let trailing: Vec<Object> = quad
        .iter()
        .chain(&[1.])
        .map(|&n| Object::Real(n as f32))
        .collect();
    let mut leading: Vec<Object> = vec![Object::Name(b"x".to_vec())];
    leading.extend(quad[1..].iter().map(|&n| Object::Real(n as f32)));
    leading.extend(quad.iter().map(|&n| Object::Real(n as f32)));
    for (case, quads) in [
        ("a trailing number", trailing),
        ("a broken quad first", leading),
    ] {
        let Object::Dictionary(mut redact) =
            annot("Redact", OVER_ALICE, dictionary! { "QuadPoints" => quads })
        else {
            unreachable!()
        };
        redact.set("Rect", Object::Reference((999, 0)));
        let page = &layers(covered_and_visible("", vec![Object::Dictionary(redact)]))[0];
        assert!(only_visible_alice(page), "{case}");
        assert!(page.is_uncertain(), "{case}");
    }
}

#[test]
fn translucent_text_is_judged_by_its_colour() {
    // White at half opacity on white paper.
    let content = format!(
        "q /Half gs {}Q\n{}",
        word(50, 300, "1 g", "Alice"),
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page), "white on white");

    // Red at half opacity under an opaque red highlight.
    let highlight = annot(
        "Highlight",
        OVER_ALICE,
        dictionary! { "C" => numbers(&[1., 0., 0.]) },
    );
    let content = format!(
        "q /Half gs {}Q\n{}",
        word(50, 300, "1 0 0 rg", "Alice"),
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![highlight],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page), "red under red");
}

#[test]
fn a_clipped_word_painted_over_where_it_shows_is_out() {
    // Clipped to a strip, then the whole strip painted over.
    let content = format!(
        "q 0 300 400 4 re W n {}Q\n0 g 0 300 400 4 re f\n{}",
        word(50, 300, "", "Alice"),
        word(50, 200, "", "Alice")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
}

#[test]
fn glyphs_that_paint_nothing_need_a_scan_under_them() {
    // Visible glyphs that draw nothing, across a black rule on paper.
    let content = "0 g 50 203 300 2 re f\nBT /F2 12 Tf 60 200 Td (alice) Tj ET\n";
    let page = &layers(pdf(vec![Page {
        content: content.into(),
        ..Page::default()
    }]))[0];
    assert!(hits(page, "alice").is_empty());
}

#[test]
fn a_skipped_appearance_does_not_take_a_redactions_place() {
    // A link whose appearance can't be drawn, then a redaction with the
    // same /Rect, whose own text lies outside its quad.
    let rect = [45., 195., 300., 315.];
    let link = annot(
        "Link",
        rect,
        dictionary! { "AP" => dictionary! { "N" => Object::Reference((999, 0)) } },
    );
    let quad = numbers(&[45., 315., 95., 315., 45., 295., 95., 295.]);
    let redact = annot("Redact", rect, dictionary! { "QuadPoints" => quad });
    let page = &layers(pdf(vec![Page {
        content: format!(
            "{}{}",
            word(50, 300, "", "Alice"),
            word(50, 200, "", "Alice")
        ),
        annots: vec![link, redact],
        appearances: vec![(
            1,
            [0., 0., 255., 120.],
            "BT /F1 8 Tf 150 60 Td (Overlay) Tj ET".into(),
        )],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert!(hits(page, "overlay").is_empty());
}

#[test]
fn a_frame_around_a_scan_leaves_its_ocr() {
    let content = format!(
        "{SCAN}0 G 1 w 45 95 310 70 re S\n{}",
        word(60, 120, "3 Tr", "Inked")
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert_eq!(hits(page, "inked").len(), 1);
}

#[test]
fn filled_and_stroked_text_partly_clipped_is_found_once() {
    let content = "q 0 0 80 400 re W n BT /F1 12 Tf 2 Tr 50 300 Td (Alice Bob) Tj ET Q\n";
    let page = &layers(pdf(vec![Page {
        content: content.into(),
        ..Page::default()
    }]))[0];
    assert_eq!(hits(page, "alice").len(), 1);
    assert!(hits(page, "bob").is_empty());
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

/// The paragraph under every text page's cases (pdf-inspector's
/// `examples/annotation_cover_fixtures.rs` at 73308d07, `FILLER`).
const FILLER: [&str; 10] = [
    "This paragraph of ordinary visible text keeps every fixture page a text page.",
    "It carries enough characters for the detector to read the page as text,",
    "even when the page also draws a picture somewhere above it.",
    "None of these lines is ever hidden, covered or drawn in a pale colour.",
    "They sit well below the band where each fixture draws its own cases.",
    "A page that draws an image needs ten text operators to count as text,",
    "so the paragraph runs on for a few more lines than it otherwise would.",
    "Each line is a separate show operator in plain black Helvetica.",
    "The words themselves carry no meaning beyond filling the page.",
    "This is the last line of the paragraph.",
];

/// The letters and digits of `text`, lowercased and sorted: words, as the
/// oracle lists them, not their case or the punctuation beside them.
fn letters(text: &str) -> Vec<char> {
    let mut out: Vec<char> = (text.chars())
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    out.sort_unstable();
    out
}

/// How often `word` stands on `page` as a word of its own: its text split
/// where a character is neither a letter nor a digit, case aside, as the
/// oracle splits the Markdown. (Find reads letters across spaces, so a run
/// of one letter over two words would count twice.)
fn standing(page: &PageText, word: &str) -> usize {
    (page.text())
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.to_lowercase() == word)
        .count()
}

/// Whether Find reaches `word` on `page` outside the longer `listed` words
/// holding it.
fn found(page: &PageText, word: &str, listed: &[&str]) -> bool {
    let inside: usize = listed
        .iter()
        .filter(|v| **v != word && v.contains(word))
        .map(|v| page.find_matches(v).len() * v.matches(word).count())
        .sum();
    page.find_matches(word).len() > inside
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
    let filler = letters(&FILLER.concat());
    let mut wrong = Vec::new();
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
                    standing(page, word),
                    words_in.iter().filter(|w| *w == word).count(),
                );
                if has != wants {
                    wrong.push(format!("{file} p{n}: {word} {has}×, wants {wants}×"));
                }
            }
            for word in &words_out {
                if found(page, word, &all) {
                    wrong.push(format!("{file} p{n}: {word} must be out"));
                }
            }
            // Nor any piece of one: once the words kept are taken out,
            // what is left is the generator's paragraph, letter for letter,
            // or nothing (counted, so it holds however the text joins).
            let mut rest = letters(&page.text());
            for c in letters(&words_in.concat()) {
                if let Some(at) = rest.iter().position(|&r| r == c) {
                    rest.remove(at);
                }
            }
            if !rest.is_empty() && rest != filler {
                let extra: String = {
                    let mut extra = rest.clone();
                    for c in &filler {
                        if let Some(at) = extra.iter().position(|r| r == c) {
                            extra.remove(at);
                        }
                    }
                    extra.into_iter().collect()
                };
                wrong.push(format!("{file} p{n}: left over {extra:?}"));
            }
        }
    }
    wrong.dedup();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A drag from a body line onto a footer drawn before the body selects down
/// to the footer, not back up to the page's first line; the page's text
/// reads header, body, footer.
#[test]
fn a_footer_drawn_first_reads_and_selects_at_the_page_foot() {
    let content = format!(
        "{}{}{}{}{}",
        word(50, 380, "", "Header"),
        word(50, 20, "", "Footer"),
        word(50, 300, "", "Alpha"),
        word(50, 280, "", "Bravo"),
        word(50, 260, "", "Charlie"),
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "Header\nAlpha\nBravo\nCharlie\nFooter");
    // Pressed just before "Bravo", released past the end of "Footer".
    let from = page.offset_at(crate::NormPoint { x: 0.12, y: 0.29 });
    let to = page.offset_at(crate::NormPoint { x: 0.3, y: 0.94 });
    assert_eq!(
        page.text_in(from.min(to)..from.max(to)),
        "Bravo\nCharlie\nFooter"
    );
}

/// An apostrophe drawn high on its line stays in its word.
#[test]
fn an_apostrophe_high_on_the_line_stays_in_its_word() {
    let page = &layers(pdf(vec![Page {
        content: "BT /F3 12 Tf 50 300 Td (the party\\222s own) Tj ET\n".into(),
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "the party\u{2019}s own");
}

/// Two columns side by side read as drawn: a column's last line is no
/// footer, so a drag down the left column never takes the right one.
#[test]
fn a_columns_last_line_keeps_its_place() {
    let content = format!(
        "{}{}{}{}{}",
        word(50, 300, "", "Left1"),
        word(50, 280, "", "Left2"),
        word(50, 260, "", "Left3"),
        word(220, 300, "", "Right1"),
        word(220, 280, "", "Right2"),
    );
    let page = &layers(pdf(vec![Page {
        content,
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "Left1\nLeft2\nLeft3\nRight1\nRight2");
}

/// On a turned page a drag along a word takes it whole: the side of a glyph
/// a point lies on is read along its baseline.
#[test]
fn a_drag_along_a_turned_word_takes_it_whole() {
    let page = &layers(pdf(vec![Page {
        content: word(50, 300, "", "Alpha"),
        extra: dictionary! { "Rotate" => 90 },
        ..Page::default()
    }]))[0];
    // The word runs down the page; its glyphs' middles lie near x 0.76.
    let word = page.find_matches("Alpha")[0][0];
    let before = crate::NormPoint {
        x: 0.765,
        y: word.y - 0.01,
    };
    let after = crate::NormPoint {
        x: 0.752,
        y: word.y + word.h + 0.01,
    };
    assert_eq!(
        page.text_in(page.offset_at(before)..page.offset_at(after)),
        "Alpha"
    );
}

/// A word joined to a covered one in one token ("Account:1234" with only
/// "1234" under a redaction, less than half the token) keeps its uncovered
/// glyphs, drawn in one run or as OCR over a scan's ink (#1850).
#[test]
fn a_covered_word_joined_to_an_uncovered_one_keeps_the_rest() {
    // The scan's fine stripes of ink under x 60–160: drawn twice, narrowed.
    let ink = "q 150 0 0 60 60 100 cm /Im1 Do Q\nq 150 0 0 60 110 100 cm /Im1 Do Q\n";
    // In 12 pt Helvetica "Account:" is 46.7 wide, then 6.7 a digit.
    let content = format!(
        "{ink}{}{}",
        word(50, 300, "", "Account:1234"),
        // Last: the render mode lasts past `ET`.
        word(62, 120, "3 Tr", "Account:1234"),
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots: vec![
            annot("Redact", [99., 295., 126., 315.], Dictionary::new()),
            annot("Redact", [111., 115., 138., 135.], Dictionary::new()),
        ],
        ..Page::default()
    }]))[0];
    // The OCR colon lies over a blank stripe: no ink, so not there either
    // way.
    assert_eq!(page.text(), "Account:\nAccount");
}

/// A box over part of a word takes the glyphs it holds half of, and leaves
/// the rest; a sliver under half of every glyph leaves the word.
#[test]
fn a_grazing_box_takes_only_the_glyphs_under_it() {
    // "beta" in 12 pt Helvetica: b 50–56.7, e to 63.3, t to 66.7, a to
    // 73.4, each glyph over its own width.
    for (case, right, kept) in [("over \"be\"", 60.5, "ta"), ("a sliver", 52., "beta")] {
        let page = &layers(pdf(vec![Page {
            content: word(50, 300, "", "beta"),
            annots: vec![annot("Redact", [45., 295., right, 315.], Dictionary::new())],
            ..Page::default()
        }]))[0];
        assert_eq!(page.text(), kept, "{case}");
    }
}

/// In a proportional font each glyph is judged where it stands: a box over
/// the digits after wide letters takes the digits, and the narrow letters
/// after them stay (#1851 review).
#[test]
fn a_box_over_proportional_glyphs_takes_those_it_holds() {
    // 12 pt Helvetica: eight W to 140.6, the digits to 167.3, then the i.
    let page = &layers(pdf(vec![Page {
        content: word(50, 300, "", "WWWWWWWW1234iiiiiiii"),
        annots: vec![annot("Redact", [140., 295., 168., 315.], Dictionary::new())],
        ..Page::default()
    }]))[0];
    assert!(hits(page, "1234").is_empty(), "{:?}", page.text());
    assert!(
        !page.text().contains(['1', '2', '3', '4']),
        "{:?}",
        page.text()
    );
    assert_eq!(hits(page, "wwwwwwww").len(), 1);
    assert_eq!(hits(page, "iiiiiiii").len(), 1);
}

/// An `/ActualText` span goes whole when any glyph of it is covered or
/// hidden, wherever its glyphs stand: its text can't be told apart by glyph
/// (#1851 review).
#[test]
fn an_actual_text_span_goes_whole_when_any_glyph_is_out() {
    // "Account:" on one line and "1234" on another, one span; the digits
    // covered, or drawn white on the paper.
    let span = |digits: &str| {
        format!(
            // First: the fill colour lasts past `ET`.
            "{}/Span <</ActualText (Account:1234)>> BDC {}{}EMC\n",
            word(50, 200, "", "Alice"),
            word(50, 300, "", "Account:"),
            word(100, 260, digits, "1234"),
        )
    };
    let redact = annot("Redact", [99., 255., 128., 275.], Dictionary::new());
    for (case, content, annots) in [
        ("covered", span(""), vec![redact]),
        ("hidden", span("1 g"), vec![]),
    ] {
        let page = &layers(pdf(vec![Page {
            content,
            annots,
            ..Page::default()
        }]))[0];
        assert_eq!(page.text(), "Alice", "{case}");
    }
}

/// `/RD` holding anything but four numbers is no margin: the square covers
/// its whole `/Rect`, as the converter reads it (#1851 review).
#[test]
fn a_squares_malformed_margins_cover_its_whole_box() {
    let rd = Object::Array(vec![0.into(), 0.into(), 0.into(), 20.into(), Object::Null]);
    let square = annot(
        "Square",
        [40., 100., 150., 140.],
        dictionary! { "IC" => numbers(&[0.]), "RD" => rd },
    );
    let page = &layers(pdf(vec![Page {
        content: format!(
            "{}{}{}",
            word(50, 125, "", "Alice"),
            word(50, 104, "", "Amber"),
            word(50, 200, "", "Alice")
        ),
        annots: vec![square],
        ..Page::default()
    }]))[0];
    assert!(only_visible_alice(page));
    assert!(hits(page, "amber").is_empty());
}

/// Turned text goes by one box of a mark holding half its ink, not by
/// several together (case 6, #1833): two equal quads over a third of a
/// glyph each leave it (#1851 review).
#[test]
fn turned_text_goes_by_one_box_not_several() {
    // "W" turned a quarter: its ink up from (300, 300), 11.3 along.
    let quad = [280., 303.6, 320., 303.6, 280., 300., 320., 300.];
    let quads = numbers(&[quad, quad].concat());
    let page = &layers(pdf(vec![Page {
        content: "BT /F1 12 Tf 0 1 -1 0 300 300 Tm (W) Tj ET\n".into(),
        annots: vec![annot(
            "Redact",
            [280., 300., 320., 303.6],
            dictionary! { "QuadPoints" => quads },
        )],
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "W");
}

/// "Alice", then `inside` as one `/ActualText` span of "Account:1234":
/// the page's text, with `annots`.
fn span_text(inside: &str, annots: Vec<Object>) -> String {
    let content = format!(
        // First: colours and render modes last past `ET`.
        "{}/Span <</ActualText (Account:1234)>> BDC {inside}EMC\n",
        word(50, 100, "", "Alice"),
    );
    let page = &layers(pdf(vec![Page {
        content,
        annots,
        ..Page::default()
    }]))[0];
    page.text()
}

/// Each glyph of an `/ActualText` span is judged on its own, as drawn
/// (orientation, colour), and so is never judged over the blank between
/// its lines; any glyph out takes the span (#1851 review).
#[test]
fn a_spans_glyphs_are_each_judged_as_drawn() {
    let redact = |rect| annot("Redact", rect, Dictionary::new());
    // Its digits turned a quarter, up from (200, 120), under a redaction.
    let turned = "BT /F1 12 Tf 50 300 Td (Account:) Tj ET \
        BT /F1 12 Tf 0 1 -1 0 200 120 Tm (1234) Tj ET ";
    assert_eq!(
        span_text(turned, vec![redact([185., 119., 202., 149.])]),
        "Alice"
    );
    // Turned, a red label and black digits, a black highlight over the
    // digits only: it hides them, so the span goes.
    let quad = numbers(&[185., 188., 202., 188., 185., 159., 202., 159.]);
    let highlight = annot(
        "Highlight",
        [185., 159., 202., 188.],
        dictionary! { "C" => numbers(&[0., 0., 0.]), "QuadPoints" => quad },
    );
    let colours = "BT /F1 12 Tf 1 0 0 rg 0 1 -1 0 200 100 Tm (Account:) Tj ET \
        BT /F1 12 Tf 0 g 0 1 -1 0 200 160 Tm (1234) Tj ET ";
    assert_eq!(span_text(colours, vec![highlight]), "Alice");
    // Two lines, a redaction over the blank between them only: it covers
    // no glyph, so the span stays.
    let lines = "BT /F1 12 Tf 50 300 Td (Account:) Tj ET \
        BT /F1 12 Tf 100 200 Td (1234) Tj ET ";
    let text = span_text(lines, vec![redact([45., 220., 135., 290.])]);
    assert!(
        text.contains("Account:") && text.contains("1234"),
        "{text:?}"
    );
}

/// A span with a glyph never drawn (clipped out) goes whole: what it
/// stands for can't be told apart by glyph (#1851 review).
#[test]
fn a_span_with_a_glyph_clipped_out_goes_whole() {
    let clipped = "q 0 0 400 250 re W n \
        BT /F1 12 Tf 50 200 Td (Account:) Tj ET \
        BT /F1 12 Tf 50 300 Td (1234) Tj ET Q ";
    assert_eq!(span_text(clipped, vec![]), "Alice");
}

/// A glyph whose font gives it no advance is judged over its drawn
/// bounds: a box over it takes it (#1851 review).
#[test]
fn a_glyph_without_an_advance_is_judged_where_it_draws() {
    // `/F5`, "1" no wide but drawn whole: "00001" draws its "1" from 76.7,
    // its ink over about 77.9–81.0.
    let page = &layers(pdf(vec![Page {
        content: "BT /F5 12 Tf 50 300 Td (00001) Tj ET\n".into(),
        annots: vec![annot("Redact", [77.5, 295., 81.5, 315.], Dictionary::new())],
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "0000");
}

/// A Type3 glyph is judged over its font's own width: a tight box over a
/// narrow last glyph takes it (#1851 review).
#[test]
fn a_type3_glyph_is_judged_over_its_own_width() {
    // [`blocks`]: A 12 wide at 12 pt, then B 2.4, over x 62–64.4.
    let page = &layers(pdf(vec![Page {
        content: "BT /F4 12 Tf 50 300 Td (AB) Tj ET\n".into(),
        annots: vec![annot("Redact", [62., 295., 64.4, 315.], Dictionary::new())],
        ..Page::default()
    }]))[0];
    assert_eq!(page.text(), "A");
}
