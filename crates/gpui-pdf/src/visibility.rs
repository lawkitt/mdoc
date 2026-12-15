//! **Which glyphs a reader can see**: the rules that keep covered and hidden
//! text out of the text layer (`text`), so Find, selection and Copy never
//! reach a word the page hides and the Markdown leaves out.
//!
//! A glyph is judged at its own position on the page, so a covered word can
//! stay out while the same word elsewhere stays in. It is left out when:
//!
//! - half its box or more lies under an unapplied `/Redact` mark whatever the
//!   mark's flags (hiding the mark does not apply it), an opaque drawn
//!   `/Square` with an interior colour, or a drawn opaque `/Highlight` too
//!   dark against the glyph to read it (pdfcraft's audit rules);
//! - its colour is that of what lies under it (paper, or the topmost earlier
//!   opaque solid fill), or a later opaque solid fill or opaque image holds
//!   its box (pdf-inspector's `hidden_paint.rs`);
//! - it is painted fully transparent, has no size, or lies wholly outside its
//!   clip or the page;
//! - it is invisible (`3 Tr`) and is not verified OCR: a glyph whose spot
//!   shows a drawn image on top, with no visible glyph there, where the page
//!   as drawn shows ink. An invisible glyph alone proves nothing, and nothing
//!   is recognized here. A glyph with no outline to measure (an OCR font, a
//!   Type3 procedure) needs that ink too.
//!
//! These rules are at least as strict as the converter's, because a word the
//! Markdown leaves out must never be copyable from the Original; they may be
//! stricter where paint hides a glyph for certain. When in doubt about what a
//! paint does (an image under text, a pattern, blending, a soft mask, a
//! non-rectangular fill or clip), it neither covers nor sets the background:
//! the converter decides the same way. Optional content the document turns
//! off never reaches the collector, because hayro skips it.

use hayro::hayro_syntax::object::{Array, Dict, Name};
use hayro::hayro_syntax::page::Page;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};

/// Colours within this distance on every 8-bit channel are the same colour
/// (pdf-inspector's `SAME_COLOUR_TOLERANCE`).
const SAME_COLOUR_TOLERANCE: u8 = 6;

/// The share of a glyph's box a mark must hold to hide it (pdfcraft's
/// `WORD_FRACTION`, applied to the glyph).
const COVER_FRACTION: f64 = 0.5;

/// WCAG contrast below which text is unreadable against a highlight
/// (pdfcraft's `COVER_CONTRAST`).
const COVER_CONTRAST: f64 = 3.0;

/// A page painting more than this is judged by its marks only, as the
/// converter judges nothing on it: a paint left out of the log could be the
/// background some text sits on (pdf-inspector's `MAX_PAINTS`).
const MAX_PAINTS: usize = 10_000;

/// Slack, in points, when one box must hold another.
const EPSILON: f64 = 0.01;

/// The unpainted page.
const PAPER: [u8; 3] = [255, 255, 255];

/// What one paint left on the page, in device space.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PaintKind {
    /// An opaque fill of one colour over its whole box.
    Solid([u8; 3]),
    /// An image: opaque over its whole box, or not.
    Image { opaque: bool },
    /// Anything else, which may hold any colour and covers nothing.
    Unknown,
}

#[derive(Clone, Copy, Debug)]
struct Paint {
    area: Rect,
    seq: usize,
    kind: PaintKind,
}

/// How a glyph was drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Look {
    /// Filled or stroked in one known opaque colour.
    Colour([u8; 3]),
    /// Drawn some other way (a pattern, translucent): judged by covers only.
    Other,
    /// `3 Tr`: draws nothing.
    Invisible,
}

/// An annotation that hides what lies under it.
#[derive(Clone, Debug)]
enum Mark {
    /// An unapplied `/Redact`: hides whatever its flags or colour.
    Redact,
    /// An opaque drawn `/Square` with an interior colour.
    Square,
    /// A drawn opaque `/Highlight`, with its colour.
    Highlight([f64; 3]),
}

#[derive(Clone, Debug)]
struct MarkArea {
    mark: Mark,
    /// Device-space boxes the mark paints: a highlight's quads, else `/Rect`.
    areas: Vec<Rect>,
}

impl MarkArea {
    /// Whether the mark hides what is drawn as `look` under it.
    fn hides(&self, look: Look) -> bool {
        match self.mark {
            Mark::Redact | Mark::Square => true,
            Mark::Highlight(rgb) => {
                // Invisible OCR text stands for ink: judge it as black.
                let ink = match look {
                    Look::Colour(c) => c.map(|v| f64::from(v) / 255.),
                    Look::Other | Look::Invisible => [0.; 3],
                };
                contrast(ink, rgb) < COVER_CONTRAST
            }
        }
    }
}

/// The paints and marks of one page, in paint order.
pub(crate) struct PaintLog {
    paints: Vec<Paint>,
    marks: Vec<MarkArea>,
    /// More than [`MAX_PAINTS`] paints: only the marks judge.
    overflow: bool,
    /// `/Annots` is not an array of dictionaries: the marks read may be
    /// short of the page's.
    malformed: bool,
}

impl PaintLog {
    /// The log of `page`, its marks read from `/Annots` and mapped to device
    /// space through `initial` (the transform the page is interpreted with).
    pub(crate) fn new(page: &Page<'_>, initial: Affine) -> Self {
        let (marks, malformed) = marks(page, initial);
        Self {
            paints: Vec::new(),
            marks,
            overflow: false,
            malformed,
        }
    }

    pub(crate) fn push(&mut self, area: Rect, seq: usize, kind: PaintKind) {
        if area.is_zero_area() || self.overflow {
            return;
        }
        if self.paints.len() >= MAX_PAINTS {
            self.overflow = true;
            self.paints.clear();
            return;
        }
        self.paints.push(Paint { area, seq, kind });
    }

    /// Whether a glyph drawn at `seq` over `bbox` (device space) as `look`
    /// is hidden by a mark or a paint. Invisible glyphs are judged by covers
    /// here; whether they are OCR is [`Self::image_on_top`] plus the ink check.
    pub(crate) fn hides(&self, bbox: Rect, seq: usize, look: Look) -> bool {
        if self.marked(bbox, look) {
            return true;
        }
        if self.overflow {
            return false;
        }
        // A later opaque paint over the whole glyph.
        let covered = self.paints.iter().any(|p| {
            p.seq > seq
                && matches!(
                    p.kind,
                    PaintKind::Solid(_) | PaintKind::Image { opaque: true }
                )
                && holds(p.area, bbox)
        });
        if covered {
            return true;
        }
        match look {
            Look::Colour(colour) => self.blends_in(bbox, seq, colour),
            Look::Other | Look::Invisible => false,
        }
    }

    /// The glyph's colour is that of what lies under its whole box: the
    /// topmost earlier opaque solid fill holding it, with every paint above
    /// that fill in the glyph's way of the glyph's colour too, or the paper.
    fn blends_in(&self, bbox: Rect, seq: usize, colour: [u8; 3]) -> bool {
        for p in self.paints.iter().rev().filter(|p| p.seq < seq) {
            if !overlaps(p.area, bbox) {
                continue;
            }
            match p.kind {
                PaintKind::Solid(under) if same_colour(under, colour) => {
                    if holds(p.area, bbox) {
                        return true;
                    }
                }
                _ => return false,
            }
        }
        same_colour(PAPER, colour)
    }

    fn marked(&self, bbox: Rect, look: Look) -> bool {
        self.marks
            .iter()
            .any(|m| m.hides(look) && under(&m.areas, &[bbox]) >= COVER_FRACTION)
    }

    /// Whether a mark hides the word whose glyphs have `boxes` and were
    /// drawn as `look`: half its ink area or more lies under the mark (the
    /// converter's unit, so a covered word leaves both texts whole).
    pub(crate) fn marks_word(&self, boxes: &[Rect], look: Look) -> bool {
        self.marks
            .iter()
            .any(|m| m.hides(look) && under(&m.areas, boxes) >= COVER_FRACTION)
    }

    /// The page's marks or paints could not all be read: its text is kept
    /// as the converter keeps it, but a copy touching it is not clean.
    pub(crate) fn uncertain(&self) -> bool {
        self.malformed || self.overflow
    }

    /// Whether what the page shows on top at `bbox` is a drawn image
    /// holding its centre: the topmost paint touching the box is that image,
    /// so ink found there is the image's (an image painted over is not).
    pub(crate) fn image_on_top(&self, bbox: Rect) -> bool {
        self.paints
            .iter()
            .rev()
            .find(|p| overlaps(p.area, bbox))
            .is_some_and(|p| {
                matches!(p.kind, PaintKind::Image { .. }) && p.area.contains(bbox.center())
            })
    }
}

/// The share of the ink area of `boxes` (glyph boxes) that `areas` hold,
/// each box's overlaps summed and capped at the box. Boxes with no area (a
/// space) count by their centres when nothing else has area.
fn under(areas: &[Rect], boxes: &[Rect]) -> f64 {
    let size: f64 = boxes.iter().map(|b| b.area()).sum();
    if size <= f64::EPSILON {
        let hit = boxes
            .iter()
            .any(|b| areas.iter().any(|a| a.contains(b.center())));
        return if hit { 1. } else { 0. };
    }
    let covered: f64 = boxes
        .iter()
        .map(|&b| {
            let over: f64 = areas
                .iter()
                .map(|a| a.intersect(b))
                .filter(|r| r.width() > 0. && r.height() > 0.)
                .map(|r| r.area())
                .sum();
            over.min(b.area())
        })
        .sum();
    (covered / size).min(1.)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

fn holds(outer: Rect, inner: Rect) -> bool {
    outer.x0 <= inner.x0 + EPSILON
        && outer.y0 <= inner.y0 + EPSILON
        && outer.x1 >= inner.x1 - EPSILON
        && outer.y1 >= inner.y1 - EPSILON
}

fn same_colour(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter()
        .zip(b)
        .all(|(&x, y)| x.abs_diff(y) <= SAME_COLOUR_TOLERANCE)
}

/// The most subpaths one fill may have for its rectangles to be read one by
/// one (pdf-inspector's `MAX_SUBPATHS`); a fill with more is unknown.
const MAX_SUBPATHS: usize = 64;

/// What filling `path` under `transform` paints, in device space: the
/// axis-aligned rectangles among its subpaths that no other subpath touches
/// (so no fill rule cuts a hole in them), and the box of everything else.
pub(crate) fn fill_shapes(path: &BezPath, transform: Affine) -> (Vec<Rect>, Option<Rect>) {
    let mut subpaths: Vec<BezPath> = Vec::new();
    for el in path.elements() {
        if matches!(el, PathEl::MoveTo(_)) || subpaths.is_empty() {
            subpaths.push(BezPath::new());
        }
        subpaths.last_mut().expect("pushed above").push(*el);
    }
    let whole = || (transform * path.clone()).bounding_box();
    if subpaths.len() > MAX_SUBPATHS {
        return (Vec::new(), Some(whole()));
    }
    let boxes: Vec<Rect> = subpaths
        .iter()
        .map(|sp| (transform * sp.clone()).bounding_box())
        .collect();
    let mut rects = Vec::new();
    let mut rest: Option<Rect> = None;
    for (i, sp) in subpaths.iter().enumerate() {
        let alone = !boxes
            .iter()
            .enumerate()
            .any(|(j, &b)| j != i && overlaps(b.inflate(-EPSILON, -EPSILON), boxes[i]));
        match as_rect(sp, transform) {
            Some(r) if alone => rects.push(r),
            _ if boxes[i].area() > 0. => rest = Some(rest.map_or(boxes[i], |r| r.union(boxes[i]))),
            _ => {}
        }
    }
    (rects, rest)
}

/// `path` under `transform` as the device-space rectangle it fills, when it
/// is one axis-aligned rectangle; `None` for any other shape.
pub(crate) fn as_rect(path: &BezPath, transform: Affine) -> Option<Rect> {
    let mut corners: Vec<Point> = Vec::with_capacity(5);
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) if corners.is_empty() => corners.push(transform * p),
            PathEl::LineTo(p) => corners.push(transform * p),
            PathEl::ClosePath => {}
            _ => return None,
        }
    }
    if corners.len() == 5 && corners[4].distance(corners[0]) < EPSILON {
        corners.pop();
    }
    if corners.len() != 4 {
        return None;
    }
    let axis = |a: Point, b: Point| (a.x - b.x).abs() < EPSILON || (a.y - b.y).abs() < EPSILON;
    let edges_on_axes = (0..4).all(|i| axis(corners[i], corners[(i + 1) % 4]));
    let bbox = corners
        .iter()
        .fold(Rect::from_points(corners[0], corners[0]), |r, &p| {
            r.union_pt(p)
        });
    (edges_on_axes && bbox.area() > 0.).then_some(bbox)
}

/// WCAG 2.x relative luminance of an sRGB triple (0..1 components).
pub(crate) fn luminance(rgb: [f64; 3]) -> f64 {
    let lin = rgb.map(|c| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]
}

/// WCAG contrast ratio between two sRGB colours: 1 (same) to 21.
fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (l1, l2) = (luminance(a), luminance(b));
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Whether a highlight in `rgb` hides black text under it: the comment
/// fix-up keeps such a highlight drawn, because it is a cover.
pub(crate) fn hides_ink(rgb: [f64; 3]) -> bool {
    contrast([0.; 3], rgb) < COVER_CONTRAST
}

/// Annotation flags 2 and 6 (PDF 32000-1, 12.5.3): not drawn.
const NOT_DRAWN: u32 = (1 << 1) | (1 << 5);

/// Where the display fix-up keeps an annotation's own `/F` when it hides the
/// annotation from the page, so the marks read the file's flags.
pub(crate) const ORIGINAL_FLAGS: &[u8] = b"MdocOriginalF";

/// The marks on `page` (see [`Mark`]), in device space, and whether its
/// `/Annots` was malformed (not an array, or an entry that is no dictionary).
fn marks(page: &Page<'_>, initial: Affine) -> (Vec<MarkArea>, bool) {
    let raw = page.raw();
    let Some(annots) = raw.get::<Array<'_>>(b"Annots") else {
        return (Vec::new(), raw.contains_key(b"Annots"));
    };
    let mut malformed = annots.iter::<Dict<'_>>().count() != annots.raw_iter().count();
    let mut out = Vec::new();
    for annot in annots.iter::<Dict<'_>>() {
        let Some(subtype) = annot.get::<Name<'_>>(b"Subtype") else {
            continue;
        };
        let flags = annot
            .get::<u32>(ORIGINAL_FLAGS)
            .or_else(|| annot.get::<u32>(b"F"))
            .unwrap_or(0);
        let drawn = flags & NOT_DRAWN == 0;
        let opaque = annot.get::<f64>(b"CA").is_none_or(|a| a >= 1.0);
        let mark = match &*subtype {
            b"Redact" => Mark::Redact,
            b"Square" if drawn && opaque && colour(&annot, b"IC").is_some() => Mark::Square,
            b"Highlight" if drawn && opaque => match colour(&annot, b"C") {
                Some(rgb) => Mark::Highlight(rgb),
                None => continue,
            },
            _ => continue,
        };
        let Some(rect) = numbers(&annot, b"Rect")
            .filter(|v| v.len() == 4)
            .map(|v| Rect::new(v[0], v[1], v[2], v[3]).abs())
        else {
            // A cover whose place can't be read: the page is not known clean.
            malformed = true;
            continue;
        };
        let quads = matches!(mark, Mark::Highlight(_))
            .then(|| numbers(&annot, b"QuadPoints"))
            .flatten()
            .filter(|q| !q.is_empty() && q.len() % 8 == 0);
        let areas = match quads {
            Some(q) => q
                .chunks(8)
                .map(|c| {
                    let pts = [0, 2, 4, 6].map(|i| Point::new(c[i], c[i + 1]));
                    device_box(initial, pts)
                })
                .collect(),
            None => vec![device_box(
                initial,
                [
                    Point::new(rect.x0, rect.y0),
                    Point::new(rect.x1, rect.y0),
                    Point::new(rect.x1, rect.y1),
                    Point::new(rect.x0, rect.y1),
                ],
            )],
        };
        out.push(MarkArea { mark, areas });
    }
    (out, malformed)
}

/// The device-space box holding the user-space points `pts`.
fn device_box(initial: Affine, pts: [Point; 4]) -> Rect {
    let pts = pts.map(|p| initial * p);
    pts[1..]
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |r, &p| r.union_pt(p))
}

fn numbers(dict: &Dict<'_>, key: &[u8]) -> Option<Vec<f64>> {
    let values: Vec<f64> = dict.get::<Array<'_>>(key)?.iter::<f64>().collect();
    values.iter().all(|v| v.is_finite()).then_some(values)
}

/// An annotation colour (`/C`, `/IC`) as sRGB, CMYK converted roughly.
fn colour(dict: &Dict<'_>, key: &[u8]) -> Option<[f64; 3]> {
    let rgb = match numbers(dict, key)?.as_slice() {
        [g] => [*g, *g, *g],
        [r, g, b] => [*r, *g, *b],
        [c, m, y, k] => [
            (1. - c) * (1. - k),
            (1. - m) * (1. - k),
            (1. - y) * (1. - k),
        ],
        _ => return None,
    };
    Some(rgb.map(|v| v.clamp(0., 1.)))
}

/// Whether the page as drawn shows ink in `bbox` (device space, page
/// points): the luma `pixels` (`w` × `h`, drawn at `scale`) under it hold
/// both dark and light, not blank paper and not one solid block.
pub(crate) fn shows_ink(pixels: &[u8], w: u32, h: u32, scale: f64, bbox: Rect) -> bool {
    /// The luma spread that separates ink from paper (scan noise stays well
    /// under it).
    const INK_SPREAD: u8 = 64;
    let to_px = |v: f64, max: u32| ((v * scale).max(0.) as u32).min(max);
    let (x0, x1) = (to_px(bbox.x0, w), to_px(bbox.x1.ceil(), w));
    let (y0, y1) = (to_px(bbox.y0, h), to_px(bbox.y1.ceil(), h));
    let (mut lo, mut hi) = (u8::MAX, u8::MIN);
    for y in y0..y1 {
        let row = &pixels[(y * w) as usize..((y + 1) * w) as usize];
        for &v in &row[x0 as usize..x1 as usize] {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    hi.saturating_sub(lo) >= INK_SPREAD
}
