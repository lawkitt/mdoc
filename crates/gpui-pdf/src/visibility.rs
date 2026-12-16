//! **Which glyphs a reader can see**: the rules that keep covered and hidden
//! text out of the text layer (`text`), so Find, selection and Copy never
//! reach a word the page hides and the Markdown leaves out.
//!
//! Text is judged at its own position on the page, so a covered word can
//! stay out while the same word elsewhere stays in. It is left out when:
//!
//! - it is a word a mark covers, judged exactly as the converter judges it
//!   (`text::covered_by_marks`, with its word box and its bounds): under an
//!   unapplied `/Redact` whatever the mark's flags (hiding the mark does not
//!   apply it), an opaque drawn `/Square` with an interior colour, or a drawn
//!   opaque `/Highlight` too dark against the text to read it (PdfCraft's
//!   audit rules). The converter's own fixtures pin this
//!   (`tests/fixtures/visibility`);
//! - it is a mark's own appearance text, or a form field's value whose
//!   widget a mark covers (as the converter judges the field);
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

use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, Stream};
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

/// The luma spread that separates ink from paper (scan noise stays well
/// under it).
const INK_SPREAD: u8 = 64;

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
    /// Device-space boxes the mark paints: its quads, else `/Rect`.
    areas: Vec<Rect>,
    /// The same boxes in the page's user space, where words are judged.
    user: Vec<Rect>,
}

impl MarkArea {
    /// Whether the mark hides what is drawn as `look`, and as `also` when
    /// the same text is drawn a second way (render modes 2 and 6).
    fn hides_both(&self, look: Look, also: Option<Look>) -> bool {
        self.hides(look) && also.is_none_or(|l| self.hides(l))
    }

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
    /// Strokes: neither a cover nor a background, but ink an image under
    /// them does not hold (see [`Self::image_on_top`]).
    lines: Vec<Paint>,
    marks: Vec<MarkArea>,
    /// More than [`MAX_PAINTS`] paints: only the marks judge.
    overflow: bool,
    /// `/Annots` is not an array of dictionaries: the marks read may be
    /// short of the page's.
    malformed: bool,
    /// Past a bound on the marks read: the whole page counts as covered,
    /// as the converter decides.
    covered: bool,
}

impl PaintLog {
    /// The log of `page`, its marks read from `/Annots` and mapped to device
    /// space through `initial` (the transform the page is interpreted with).
    pub(crate) fn new(page: &Page<'_>, initial: Affine) -> Self {
        let Marks {
            marks,
            malformed,
            covered,
        } = marks(page, initial);
        Self {
            paints: Vec::new(),
            lines: Vec::new(),
            marks,
            overflow: false,
            malformed,
            covered,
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

    /// Log a stroke over `area` drawn at `seq`.
    pub(crate) fn push_line(&mut self, area: Rect, seq: usize) {
        if self.overflow {
            return;
        }
        if self.lines.len() >= MAX_PAINTS {
            self.overflow = true;
            self.paints.clear();
            self.lines.clear();
            return;
        }
        self.lines.push(Paint {
            area,
            seq,
            kind: PaintKind::Unknown,
        });
    }

    /// Whether a glyph drawn at `seq` over `bbox` (device space) as `look`
    /// is hidden by a mark or a paint. Invisible glyphs are judged by covers
    /// here; whether they are OCR is [`Self::image_on_top`] plus the ink check.
    pub(crate) fn hides(&self, bbox: Rect, seq: usize, look: Look) -> bool {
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

    /// Whether a mark hides the word whose glyphs have `boxes` (device
    /// space) and were drawn as `look`: half its ink area or more lies under
    /// the mark. For text the converter does not judge (not upright on the
    /// page), so it is kept out by its ink.
    pub(crate) fn marks_word(&self, boxes: &[Rect], look: Look, also: Option<Look>) -> bool {
        self.marks
            .iter()
            .any(|m| m.hides_both(look, also) && under(&m.areas, boxes) >= COVER_FRACTION)
    }

    /// Whether a mark hides the word whose box (user space, see
    /// `text::run_words`) is `word`: one box of one mark holds half of it or
    /// more, as the converter decides.
    pub(crate) fn covers_word(&self, word: Rect, look: Look, also: Option<Look>) -> bool {
        let size = word.area();
        size > 0.
            && self.marks.iter().any(|m| {
                m.hides_both(look, also)
                    && m.user.iter().any(|a| {
                        let over = a.intersect(word);
                        over.width() > 0.
                            && over.height() > 0.
                            && over.area() >= COVER_FRACTION * size
                    })
            })
    }

    /// Whether a mark that hides text drawn as `look` touches `area` (user
    /// space) at all: how a run that can't be measured is judged.
    pub(crate) fn touches(&self, area: Rect, look: Look, also: Option<Look>) -> bool {
        self.marks
            .iter()
            .any(|m| m.hides_both(look, also) && m.user.iter().any(|&a| overlaps(a, area)))
    }

    /// The page holds more marks than are read: all its text counts as
    /// covered.
    pub(crate) fn page_covered(&self) -> bool {
        self.covered
    }

    /// The page's marks or paints could not all be read: its text is kept
    /// as the converter keeps it, but a copy touching it is not clean.
    pub(crate) fn set_uncertain(&mut self) {
        self.malformed = true;
    }

    pub(crate) fn uncertain(&self) -> bool {
        self.malformed || self.overflow
    }

    /// Whether what the page shows on top at `bbox` is a drawn image
    /// holding its centre: the topmost paint touching the box is that image,
    /// so ink found there is the image's (an image painted over is not).
    /// No stroke drawn after it crosses the box either: a line over blank
    /// paper is ink the image does not hold.
    pub(crate) fn image_on_top(&self, bbox: Rect) -> bool {
        self.paints
            .iter()
            .rev()
            .find(|p| overlaps(p.area, bbox))
            .is_some_and(|p| {
                matches!(p.kind, PaintKind::Image { .. })
                    && p.area.contains(bbox.center())
                    && !self
                        .lines
                        .iter()
                        .any(|l| l.seq > p.seq && overlaps(l.area, bbox))
            })
    }

    /// Whether a mark covers the form field whose widget's `/Rect` (user
    /// space) is `widget`: one box of a mark that hides black text (fields
    /// carry no colour) holds half of it or more, as the converter judges a
    /// field's value. The value's glyphs then all go.
    pub(crate) fn covers_field(&self, widget: Rect) -> bool {
        self.page_covered() || self.covers_word(widget, Look::Colour([0; 3]), None)
    }
}

/// The share of the ink area of `boxes` (glyph boxes) that one of `areas`
/// holds, the most any one does: half under one box, as the converter
/// judges, not under several together. Boxes with no area (a space) count
/// by their centres when nothing else has area.
fn under(areas: &[Rect], boxes: &[Rect]) -> f64 {
    let size: f64 = boxes.iter().map(|b| b.area()).sum();
    if size <= f64::EPSILON {
        let hit = boxes
            .iter()
            .any(|b| areas.iter().any(|a| a.contains(b.center())));
        return if hit { 1. } else { 0. };
    }
    let held = |a: &Rect| -> f64 {
        (boxes.iter())
            .map(|&b| a.intersect(b))
            .filter(|r| r.width() > 0. && r.height() > 0.)
            .map(|r| r.area())
            .sum()
    };
    let most = areas.iter().map(held).fold(0., f64::max);
    (most / size).min(1.)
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
/// annotation from the page, so the marks read the file's flags. The name
/// is drawn at random once a run, so a file can't carry the key itself and
/// turn a cover off with it.
pub(crate) fn original_flags_key() -> &'static [u8] {
    use std::hash::{BuildHasher, Hasher};
    static KEY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let secret = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        format!("MdocOriginalF{secret:016x}").into_bytes()
    })
}

/// The most `/Annots` entries read; a covering one past them covers the
/// whole page (pdf-inspector's bound).
const MAX_ANNOTS: usize = 10_000;

/// The most covering boxes read on a page; past them the whole page is
/// covered.
const MAX_COVER_BOXES: usize = 4_096;

/// The most quads read from one mark; a mark with more covers its `/Rect`.
const MAX_QUADS: usize = 1_000;

/// A page's marks as read from its `/Annots`.
struct Marks {
    marks: Vec<MarkArea>,
    /// An entry could not be read: the page's text is kept, uncertain.
    malformed: bool,
    /// Past a bound: the whole page is covered.
    covered: bool,
}

/// The marks on `page` (see [`Mark`]), in device space through `initial`
/// and in user space. Each entry is read on its own, so one that can't be
/// read leaves the others applied; bounds fail closed.
fn marks(page: &Page<'_>, initial: Affine) -> Marks {
    let raw = page.raw();
    let mut out = Marks {
        marks: Vec::new(),
        malformed: false,
        covered: false,
    };
    let Some(annots) = raw.get::<Array<'_>>(b"Annots") else {
        out.malformed = raw.contains_key(b"Annots");
        return out;
    };
    let xref = page.xref();
    let off = optional_content_off(page);
    let mut boxes = 0;
    for (i, entry) in annots.raw_iter().enumerate() {
        let annot = match entry {
            MaybeRef::Ref(r) => xref.get::<Dict<'_>>(r.into()),
            MaybeRef::NotRef(Object::Dict(d)) => Some(d),
            MaybeRef::NotRef(_) => None,
        };
        let Some(annot) = annot else {
            out.malformed = true;
            continue;
        };
        let Some(subtype) = annot.get::<Name<'_>>(b"Subtype") else {
            continue;
        };
        let covering = matches!(&*subtype, b"Redact" | b"Square" | b"Highlight");
        if i >= MAX_ANNOTS {
            if covering {
                out.covered = true;
                break;
            }
            continue;
        }
        let flags = annot
            .get::<u32>(original_flags_key())
            .or_else(|| annot.get::<u32>(b"F"))
            .unwrap_or(0);
        let drawn = flags & NOT_DRAWN == 0
            && annot
                .get_ref(b"OC")
                .is_none_or(|oc| !off.contains(&(oc.obj_number, oc.gen_number)));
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
        let rect = numbers(&annot, b"Rect")
            .filter(|v| v.len() == 4)
            .map(|v| Rect::new(v[0], v[1], v[2], v[3]).abs());
        let (user, counted) = match mark {
            // A square paints its `/Rect` less its `/RD` margins.
            Mark::Square => match rect {
                Some(rect) => (vec![inset(rect, only_numbers(&annot, b"RD"))], 1),
                None => (Vec::new(), 0),
            },
            // A redaction or highlight marks its quads, when it has any;
            // past the bound, its `/Rect`.
            Mark::Redact | Mark::Highlight(_) => {
                let quads = annot.get::<Array<'_>>(b"QuadPoints");
                let listed = quads.as_ref().map_or(0, |q| q.raw_iter().count());
                if listed / 8 > MAX_QUADS {
                    (rect.into_iter().collect(), usize::from(rect.is_some()))
                } else {
                    let (quads, broken) =
                        quads.map_or((Vec::new(), false), |q| read_quads(&q, xref));
                    out.malformed |= broken;
                    if quads.is_empty() {
                        (rect.into_iter().collect(), usize::from(rect.is_some()))
                    } else {
                        let n = quads.len();
                        (quads, n)
                    }
                }
            }
        };
        if rect.is_none() {
            // A cover whose place can't all be read: the page is not known
            // clean, and what can be read still applies.
            out.malformed = true;
        }
        if user.is_empty() {
            continue;
        }
        boxes += counted;
        if boxes > MAX_COVER_BOXES {
            out.covered = true;
            break;
        }
        let areas = user
            .iter()
            .map(|r| {
                device_box(
                    initial,
                    [
                        Point::new(r.x0, r.y0),
                        Point::new(r.x1, r.y0),
                        Point::new(r.x1, r.y1),
                        Point::new(r.x0, r.y1),
                    ],
                )
            })
            .collect();
        out.marks.push(MarkArea { mark, areas, user });
    }
    out
}

/// The boxes around each quad of `/QuadPoints` (`quads`, at most
/// [`MAX_QUADS`] of them): each group of eight entries read on its own, as
/// the converter reads them, so one that is not eight finite numbers is
/// left out and the rest still apply. True as well when one was left out.
fn read_quads(quads: &Array<'_>, xref: &hayro::hayro_syntax::xref::XRef) -> (Vec<Rect>, bool) {
    let values: Vec<Option<f64>> = quads
        .raw_iter()
        .map(|entry| match entry {
            MaybeRef::Ref(r) => xref.get::<f64>(r.into()),
            MaybeRef::NotRef(Object::Number(n)) => Some(n.as_f64()),
            MaybeRef::NotRef(_) => None,
        })
        .map(|v| v.filter(|v| v.is_finite()))
        .collect();
    let mut broken = !values.len().is_multiple_of(8);
    let mut out = Vec::new();
    for group in values.as_chunks::<8>().0 {
        let Some(c) = group.iter().copied().collect::<Option<Vec<f64>>>() else {
            broken = true;
            continue;
        };
        let quad = [2, 4, 6]
            .iter()
            .fold(Rect::from_points((c[0], c[1]), (c[0], c[1])), |r, &i| {
                r.union_pt(Point::new(c[i], c[i + 1]))
            });
        if quad.width() > 0. && quad.height() > 0. {
            out.push(quad);
        }
    }
    (out, broken)
}

/// What drew an annotation appearance's glyphs (see [`drawn_annotations`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AnnotKind {
    /// A `/Redact`, `/Square` or `/Highlight`: none of its own text is the
    /// page's, covering or not (as the converter decides).
    Cover,
    /// A form field's widget, with its `/Rect` in user space: its value is
    /// out whole when a mark covers the field ([`PaintLog::covers_field`]).
    Widget(Rect),
    /// Any other annotation.
    Other,
}

/// An annotation hayro draws: its `/Rect` in device space, what it is, and
/// whether its appearance may still be skipped (it is in optional content).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawnAnnot {
    pub(crate) device: Rect,
    pub(crate) kind: AnnotKind,
    pub(crate) may_skip: bool,
}

/// The appearance hayro draws for `annot`, resolved as hayro resolves it
/// (`/AP /N`, or its `/AS` state, or `Off`), when hayro can draw it.
fn appearance<'a>(annot: &Dict<'a>) -> Option<Stream<'a>> {
    let stream = match annot.get::<Dict<'_>>(b"AP")?.get::<Object<'_>>(b"N")? {
        Object::Stream(stream) => Some(stream),
        Object::Dict(states) => annot
            .get::<Name<'_>>(b"AS")
            .and_then(|state| states.get::<Stream<'_>>(&*state))
            .or_else(|| states.get::<Stream<'_>>(b"Off")),
        _ => None,
    }?;
    (stream.decoded_data().is_ok() && stream.dict().get::<[f32; 4]>(b"BBox").is_some())
        .then_some(stream)
}

/// The annotations hayro draws on `page`, in the order it draws them (its
/// `/Annots` read as hayro reads them, those with a flag that hides them or
/// no appearance it can draw left out), each with its `/Rect` in device
/// space through `initial`: an appearance is clipped to exactly that box,
/// so its glyphs are told by it.
pub(crate) fn drawn_annotations(page: &Page<'_>, initial: Affine) -> Vec<DrawnAnnot> {
    let Some(annots) = page.raw().get::<Array<'_>>(b"Annots") else {
        return Vec::new();
    };
    annots
        .iter::<Dict<'_>>()
        .filter(|a| a.get::<u32>(b"F").unwrap_or(0) & NOT_DRAWN == 0)
        .filter_map(|a| {
            let may_skip = appearance(&a)?.dict().contains_key(b"OC");
            let v = numbers(&a, b"Rect").filter(|v| v.len() == 4)?;
            let user = Rect::new(v[0], v[1], v[2], v[3]).abs();
            let kind = match a.get::<Name<'_>>(b"Subtype").as_deref() {
                Some(b"Redact" | b"Square" | b"Highlight") => AnnotKind::Cover,
                Some(b"Widget") => AnnotKind::Widget(user),
                _ => AnnotKind::Other,
            };
            let device = device_box(
                initial,
                [
                    Point::new(user.x0, user.y0),
                    Point::new(user.x1, user.y0),
                    Point::new(user.x1, user.y1),
                    Point::new(user.x0, user.y1),
                ],
            );
            Some(DrawnAnnot {
                device,
                kind,
                may_skip,
            })
        })
        .collect()
}

/// `rect` less the `/RD` margins `rd`, when they are four non-negative
/// numbers that leave a box; `rect` otherwise. They are the left, top,
/// right and bottom differences, in that order (ISO 32000-1, Table 180), as
/// the converter reads them.
fn inset(rect: Rect, rd: Option<Vec<f64>>) -> Rect {
    let Some(&[l, t, r, b]) = rd.as_deref() else {
        return rect;
    };
    if [l, t, r, b].iter().any(|v| *v < 0.) {
        return rect;
    }
    let inner = Rect::new(rect.x0 + l, rect.y0 + b, rect.x1 - r, rect.y1 - t);
    if inner.width() > 0. && inner.height() > 0. {
        inner
    } else {
        rect
    }
}

/// The optional content groups `page`'s document turns off by default
/// (`/OCProperties /D`), as object numbers.
fn optional_content_off(page: &Page<'_>) -> Vec<(u32, i32)> {
    let xref = page.xref();
    let Some(config) = xref
        .get::<Dict<'_>>(xref.root_id())
        .and_then(|root| root.get::<Dict<'_>>(b"OCProperties"))
        .and_then(|oc| oc.get::<Dict<'_>>(b"D"))
    else {
        return Vec::new();
    };
    let refs = |key: &[u8]| -> Vec<(u32, i32)> {
        config
            .get::<Array<'_>>(key)
            .map(|a| {
                a.raw_iter()
                    .filter_map(|e| match e {
                        MaybeRef::Ref(r) => Some((r.obj_number, r.gen_number)),
                        MaybeRef::NotRef(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let base_off = config
        .get::<Name<'_>>(b"BaseState")
        .is_some_and(|b| &*b == b"OFF");
    if base_off {
        // Every group is off but those turned on; the groups themselves are
        // listed in `/OCGs`, which the off set needs.
        let on = refs(b"ON");
        let all = xref
            .get::<Dict<'_>>(xref.root_id())
            .and_then(|root| root.get::<Dict<'_>>(b"OCProperties"))
            .and_then(|oc| oc.get::<Array<'_>>(b"OCGs"))
            .map(|a| {
                a.raw_iter()
                    .filter_map(|e| match e {
                        MaybeRef::Ref(r) => Some((r.obj_number, r.gen_number)),
                        MaybeRef::NotRef(_) => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        all.into_iter().filter(|g| !on.contains(g)).collect()
    } else {
        refs(b"OFF")
    }
}

/// The device-space box holding the user-space points `pts`.
fn device_box(initial: Affine, pts: [Point; 4]) -> Rect {
    let pts = pts.map(|p| initial * p);
    pts[1..]
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |r, &p| r.union_pt(p))
}

/// [`numbers`] when every entry is one: `None` for an array holding
/// anything else (`[0 0 0 20 null]`), as the converter reads `/RD`.
fn only_numbers(dict: &Dict<'_>, key: &[u8]) -> Option<Vec<f64>> {
    let entries = dict.get::<Array<'_>>(key)?.raw_iter().count();
    numbers(dict, key).filter(|values| values.len() == entries)
}

fn numbers(dict: &Dict<'_>, key: &[u8]) -> Option<Vec<f64>> {
    let values: Vec<f64> = dict.get::<Array<'_>>(key)?.iter::<f64>().collect();
    values.iter().all(|v| v.is_finite()).then_some(values)
}

/// An annotation colour (`/C`, `/IC`) as sRGB.
fn colour(dict: &Dict<'_>, key: &[u8]) -> Option<[f64; 3]> {
    annotation_rgb(&numbers(dict, key)?)
}

/// An annotation colour's components as sRGB, converted as the converter
/// converts them: each clamped to 0..1, CMYK by the specification's
/// subtraction, and rounded to 8 bits. `None` for any other count.
pub(crate) fn annotation_rgb(values: &[f64]) -> Option<[f64; 3]> {
    let v: Vec<f64> = values.iter().map(|v| v.clamp(0., 1.)).collect();
    let rgb = match v[..] {
        [g] => [g, g, g],
        [r, g, b] => [r, g, b],
        [c, m, y, k] => [
            1. - (c + k).min(1.),
            1. - (m + k).min(1.),
            1. - (y + k).min(1.),
        ],
        _ => return None,
    };
    Some(rgb.map(|v| (v * 255.).round() / 255.))
}

/// Whether the page as drawn shows ink in `bbox` (device space, page
/// points): the luma `pixels` (`w` × `h`, drawn at `scale`) under it hold
/// both dark and light, not blank paper and not one solid block.
pub(crate) fn shows_ink(pixels: &[u8], w: u32, h: u32, scale: f64, bbox: Rect) -> bool {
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

/// An invisible glyph with no outline (an OCR layer's GlyphLessFont, a
/// Type3 procedure): it stands for letters a scan holds under its em box.
pub(crate) struct StandIn {
    /// Its em frame: ems along and up its baseline to device space (page
    /// points).
    pub(crate) frame: Affine,
    /// Where it stands along its baseline, and up it, in ems.
    pub(crate) along: (f64, f64),
    pub(crate) up: (f64, f64),
    /// The part of the page its clip shows (device space).
    pub(crate) shown: Rect,
}

/// Which glyphs of one word of [`StandIn`]s the page as drawn shows letters
/// under. It reads the luma `pixels` (`w` × `h`, drawn at `scale`) along lines
/// parallel to the word's baseline, a pixel apart, so a turned or skewed page
/// reads as upright. A glyph needs dark and light along one of its own lines.
/// A word of more than one glyph also needs dark, then light, then dark
/// again along one line across it: letters leave paper between their
/// strokes. A bar burned into the scan over the word is one dark run
/// whatever paper lies above, below or beside it (#1875). A word of one
/// glyph, which may be one stroke, needs only its own ink.
pub(crate) fn shows_letters(
    pixels: &[u8],
    w: u32,
    h: u32,
    scale: f64,
    word: &[StandIn],
) -> Vec<bool> {
    /// The most samples along one glyph's line, or lines up it.
    const MAX_SAMPLES: f64 = 1024.;
    let (w, h) = (w as usize, h as usize);
    // How many samples a pixel apart `len` ems along `axis` takes.
    let count = |g: &StandIn, axis: Point, len: f64| {
        let px = (g.frame * axis - g.frame * Point::ORIGIN).hypot() * len * scale;
        px.ceil().clamp(1., MAX_SAMPLES) as usize
    };
    let sample = |g: &StandIn, u: f64, v: f64| {
        let p = g.frame * Point::new(u, v);
        let (x, y) = (p.x * scale, p.y * scale);
        (g.shown.contains(p) && x >= 0. && y >= 0. && (x as usize) < w && (y as usize) < h)
            .then(|| pixels[y as usize * w + x as usize])
    };
    let lines = word
        .iter()
        .map(|g| count(g, Point::new(0., 1.), g.up.1 - g.up.0))
        .max()
        .unwrap_or(0);
    let mut own = vec![false; word.len()];
    let mut letters = word.len() == 1;
    let mut line = Vec::new();
    for i in 0..lines {
        let at = (i as f64 + 0.5) / lines as f64;
        line.clear();
        for (g, own) in word.iter().zip(&mut own) {
            let v = g.up.0 + at * (g.up.1 - g.up.0);
            let n = count(g, Point::new(1., 0.), g.along.1 - g.along.0);
            let start = line.len();
            line.extend((0..n).filter_map(|j| {
                let u = g.along.0 + (j as f64 + 0.5) / n as f64 * (g.along.1 - g.along.0);
                sample(g, u, v)
            }));
            let mine = &line[start..];
            if let (Some(lo), Some(hi)) = (mine.iter().min(), mine.iter().max()) {
                *own |= hi.saturating_sub(*lo) >= INK_SPREAD;
            }
        }
        letters = letters || paper_between(&line);
    }
    own.into_iter().map(|own| own && letters).collect()
}

/// Whether `line` holds a light sample with darker ink on each side of it.
fn paper_between(line: &[u8]) -> bool {
    let mut after = vec![u8::MAX; line.len() + 1];
    for j in (0..line.len()).rev() {
        after[j] = after[j + 1].min(line[j]);
    }
    let mut before = u8::MAX;
    line.iter().zip(&after[1..]).any(|(&v, &next)| {
        let light = v.saturating_sub(before) >= INK_SPREAD && v.saturating_sub(next) >= INK_SPREAD;
        before = before.min(v);
        light
    })
}
