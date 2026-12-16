//! **Text layer**: pull a page's text and per-glyph rectangles out of the PDF
//! by running a custom [`hayro`] [`Device`] over it — no rasterization, no
//! heavyweight PDF library (only `kurbo` geometry, already in hayro's tree).
//!
//! Only the glyphs a reader can see enter it (`visibility`): Find, selection
//! and Copy read nothing else, so covered or hidden text never reaches them.
//!
//! Find-in-PDF matches against it and draws boxes over the returned rectangles,
//! all in **normalized** (0..1) page coordinates, so they are independent of
//! zoom and display DPI. Matching ignores whitespace, so a query survives the
//! small spacing quirks of PDF text extraction.

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, RenderContent, SoftMask, TransformExt,
    interpret_page,
};
use std::ops::Range;

use hayro::hayro_syntax::object::Dict;
use kurbo::{Affine, BezPath, Point, Rect, Shape};

use crate::Document;
use crate::visibility::{
    AnnotKind, DrawnAnnot, Look, PaintKind, PaintLog, StandIn, as_rect, drawn_annotations,
    fill_shapes, shows_ink, shows_letters,
};

/// A point in normalized page coordinates (0..1, origin at the top-left), as
/// [`NormRect`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormPoint {
    pub x: f32,
    pub y: f32,
}

/// A rectangle in normalized page coordinates: each component is a fraction (0..1) of
/// the page's width/height, origin at the top-left. Resolution- and zoom-independent,
/// so a host maps it to the on-screen page rect at paint time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    fn right(&self) -> f32 {
        self.x + self.w
    }
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// One extracted glyph cluster: its text (usually one char; a ligature may be
/// several) and its bounding rect on the page.
struct Run {
    text: String,
    rect: NormRect,
    /// Its box in points, turned so its baseline runs left to right: lines
    /// and gaps are measured here, so a turned page reads as lines.
    upright: Rect,
    /// The way its baseline runs, in `rect`'s units scaled back to points:
    /// which side of it a point lies on.
    along: (f32, f32),
    /// Glyphs left out (see `visibility`) were drawn just before this one, so
    /// a match never joins the words on either side of them.
    gap_before: bool,
    /// It starts a show operator drawn a space or more past the pen of the
    /// one before: a word break even with no space glyph between.
    space_before: bool,
}

/// A glyph as drawn, before `visibility` judges it: device-space box, its
/// place in paint order, and how it was drawn.
struct Candidate {
    text: String,
    bbox: Rect,
    /// The part of `bbox` its clip lets show: what paint and ink are judged
    /// over (marks judge the glyph as drawn).
    shown: Rect,
    seq: usize,
    look: Look,
    /// How the same glyph was drawn a second time (fill, then stroke, in
    /// render modes 2 and 6): it shows if either drawing does.
    also: Option<Look>,
    /// Its box came from its outline; without one (an OCR font, a Type3
    /// procedure) it is an estimate, and ink must show there.
    outlined: bool,
    /// The angle of its baseline in device space, so words are told apart
    /// along it on a turned page or in turned text.
    angle: f64,
    /// The show operator (`Tj`, `TJ`, …) that drew it: the converter's text
    /// run, whose words marks are judged by.
    run: usize,
    /// Its pen origin and em axes (along and up the baseline, an em long) in
    /// the page's user space, where marks and words are compared.
    origin: Point,
    along: kurbo::Vec2,
    up: kurbo::Vec2,
    /// Its em frame: ems along and up its baseline to device space, where
    /// the page as drawn is read for the letters a glyph without an outline
    /// stands for.
    frame: Affine,
    /// How far the pen moves after it, in ems.
    advance: f64,
    /// Where along its baseline it stands, from and to, in ems from its pen
    /// origin: over its advance, or its drawn bounds where the advance
    /// can't place it (zero, unknown). Never empty.
    extent: (f64, f64),
    /// The annotation whose appearance drew it; `None` on the page itself.
    annot: Option<AnnotKind>,
    /// The `/ActualText` span it lies in: the converter's one word.
    span: Option<usize>,
}

/// An open transparency group: whether it draws opaque (full opacity, no
/// soft mask, normal blending), whether it draws nothing at all, and
/// whether what it draws keeps its own colour (no soft mask, normal
/// blending, at any opacity).
#[derive(Clone, Copy)]
struct Group {
    opaque: bool,
    nothing: bool,
    keeps_colour: bool,
}

/// A glyph as a run draws it: its transform and its text.
type DrawnGlyph = (Affine, Option<String>);

/// A clip in force: the box holding it, and whether it is exactly that box.
#[derive(Clone, Copy)]
struct Clip {
    bbox: Rect,
    exact: bool,
}

/// A device that records each glyph's unicode text and box, and logs what the
/// page paints so `visibility` can leave out the glyphs a reader can't see.
struct Collector {
    candidates: Vec<Candidate>,
    log: PaintLog,
    /// Paint order of the next glyph or paint.
    seq: usize,
    clips: Vec<Clip>,
    /// Open transparency groups: whether each draws opaque (full opacity,
    /// no soft mask, normal blending) and whether it draws nothing at all.
    groups: Vec<Group>,
    /// The glyph run just filled: each glyph's transform and text, and the
    /// candidate it became (if it was recorded), so the stroke hayro draws
    /// next for the same run joins it instead of repeating its text. Any
    /// other drawing in between clears it.
    last_fill: Option<(Vec<DrawnGlyph>, Vec<Option<usize>>)>,
    /// Device space back to the page's user space.
    to_user: Affine,
    /// The show operator being recorded.
    run: usize,
    /// The page's drawn annotations ([`drawn_annotations`]) while their
    /// appearances are interpreted, the next one to match, and the one
    /// being drawn.
    annots: Option<Vec<DrawnAnnot>>,
    next_annot: usize,
    drawing: Option<AnnotKind>,
    /// Open marked content: the `/ActualText` span each lies in.
    marked: Vec<Option<usize>>,
    spans: usize,
    /// The `/ActualText` spans a glyph of which was never drawn (clipped
    /// out, drawn at no size): they go whole.
    lost: std::collections::HashSet<usize>,
}

impl Collector {
    fn clip(&self) -> Clip {
        *self.clips.last().expect("the page clip is never popped")
    }

    fn groups_opaque(&self) -> bool {
        self.groups.iter().all(|g| g.opaque)
    }

    fn draws_nothing(&self) -> bool {
        self.groups.iter().any(|g| g.nothing)
    }

    /// The annotation whose appearance is clipped to exactly `bbox`
    /// (device space), the next in drawing order: hayro clips each
    /// appearance to its `/Rect`.
    fn annotation_at(&mut self, bbox: Rect) -> AnnotKind {
        let Some(annots) = &self.annots else {
            return AnnotKind::Other;
        };
        let same = |a: Rect| {
            (a.x0 - bbox.x0).abs() < 0.5
                && (a.y0 - bbox.y0).abs() < 0.5
                && (a.x1 - bbox.x1).abs() < 0.5
                && (a.y1 - bbox.y1).abs() < 0.5
        };
        let Some(i) = (self.next_annot..annots.len()).find(|&i| same(annots[i].device)) else {
            return AnnotKind::Other;
        };
        self.next_annot = i + 1;
        if !annots[i].may_skip {
            return annots[i].kind;
        }
        // It may have been skipped, and this be a later one with the same
        // box: the strictest of them, and the page is not known clean.
        let kinds: Vec<AnnotKind> = annots[i..]
            .iter()
            .filter(|a| same(a.device))
            .map(|a| a.kind)
            .collect();
        if kinds.iter().any(|k| *k != kinds[0]) {
            self.log.set_uncertain();
        }
        kinds
            .iter()
            .copied()
            .find(|k| *k == AnnotKind::Cover)
            .or_else(|| {
                kinds
                    .iter()
                    .copied()
                    .find(|k| matches!(k, AnnotKind::Widget(_)))
            })
            .unwrap_or(AnnotKind::Other)
    }

    fn next_seq(&mut self) -> usize {
        self.seq += 1;
        self.seq
    }

    /// What a paint over `shape` (device space; exactly `exact` when it is an
    /// axis-aligned rectangle) leaves, cut to the clip.
    fn log(&mut self, shape: Rect, exact: bool, opaque: bool, kind: PaintKind) {
        let clip = self.clip();
        let area = shape.intersect(clip.bbox);
        if area.width() <= 0. || area.height() <= 0. {
            return;
        }
        let certain = exact && clip.exact && opaque;
        let kind = match kind {
            PaintKind::Solid(_) if !certain => PaintKind::Unknown,
            PaintKind::Image { .. } => PaintKind::Image { opaque: certain },
            kind => kind,
        };
        let seq = self.next_seq();
        self.log.push(area, seq, kind);
    }
}

fn opaque_props(props: &DrawProps<'_>) -> bool {
    props.soft_mask.is_none() && matches!(props.blend_mode, BlendMode::Normal)
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, draw_mode: &DrawMode) {
        self.last_fill = None;
        if matches!(draw_mode, DrawMode::Invisible) || self.draws_nothing() {
            return;
        }
        // Strokes are lines: neither a background nor a cover (as the
        // converter judges them), but ink no image under them holds.
        if let DrawMode::Stroke(stroke) | DrawMode::FillAndStroke(_, stroke) = draw_mode {
            // Each segment on its own, so a frame around a scan is not
            // ink over all of it.
            let width = f64::from(stroke.line_width) * props.transform.determinant().abs().sqrt();
            let clip = self.clip().bbox;
            let seq = self.next_seq();
            for segment in (props.transform * path.clone()).segments() {
                let area = segment
                    .bounding_box()
                    .inflate(width / 2. + 0.5, width / 2. + 0.5)
                    .intersect(clip);
                self.log.push_line(area, seq);
            }
            if matches!(draw_mode, DrawMode::Stroke(_)) {
                return;
            }
        }
        let (kind, opaque) = match &props.paint {
            Paint::Color(c) => {
                let [r, g, b, a] = c.to_rgba().to_rgba8();
                (PaintKind::Solid([r, g, b]), a == u8::MAX)
            }
            Paint::Pattern(_) => (PaintKind::Unknown, false),
        };
        let opaque = opaque && opaque_props(&props) && self.groups_opaque();
        let (rects, rest) = fill_shapes(path, props.transform);
        for rect in rects {
            self.log(rect, true, opaque, kind);
        }
        if let Some(rest) = rest {
            self.log(rest, false, opaque, kind);
        }
    }

    fn push_clip_path(&mut self, clip_path: &ClipPath) {
        // An appearance stream's own clip, at the top of the annotations.
        if self.annots.is_some() && self.clips.len() == 1 {
            self.drawing = Some(self.annotation_at(clip_path.path.bounding_box()));
        }
        let parent = self.clip();
        let own = as_rect(&clip_path.path, Affine::IDENTITY);
        let bbox = own
            .unwrap_or_else(|| clip_path.path.bounding_box())
            .intersect(parent.bbox);
        self.clips.push(Clip {
            bbox,
            exact: parent.exact && own.is_some(),
        });
    }

    fn pop_clip(&mut self) {
        if self.clips.len() > 1 {
            self.clips.pop();
        }
        if self.clips.len() == 1 {
            self.drawing = None;
        }
    }

    fn begin_marked_content(&mut self, _tag: &[u8], properties: Option<&Dict<'_>>) {
        // A span the producer gave its text: the converter's one word. An
        // outer span holds the inner ones.
        let outer = self.marked.last().copied().flatten();
        let span = outer.or_else(|| {
            properties
                .is_some_and(|p| p.contains_key(b"ActualText"))
                .then(|| {
                    self.spans += 1;
                    self.spans
                })
        });
        self.marked.push(span);
    }

    fn end_marked_content(&mut self) {
        self.marked.pop();
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend: BlendMode,
    ) {
        let keeps_colour = mask.is_none() && matches!(blend, BlendMode::Normal);
        self.groups.push(Group {
            opaque: keeps_colour && opacity >= 1.0,
            nothing: opacity <= 0.0,
            keeps_colour,
        });
    }

    fn pop_transparency_group(&mut self) {
        self.groups.pop();
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.last_fill = None;
        if self.draws_nothing() {
            return;
        }
        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
        let unit = Rect::new(0., 0., w, h).to_path(0.1);
        let shape = (props.transform * unit.clone()).bounding_box();
        let exact = as_rect(&unit, props.transform).is_some();
        let opaque = match &image {
            Image::Raster(raster) => {
                let dict = raster.stream().dict();
                !dict.contains_key(b"SMask") && !dict.contains_key(b"Mask")
            }
            // A stencil paints only where its mask is set.
            Image::Stencil(_) => false,
        } && props.soft_mask.is_none()
            && matches!(props.blend_mode, BlendMode::Normal)
            && self.groups_opaque();
        self.log(shape, exact, opaque, PaintKind::Image { opaque });
    }

    fn draw_glyph_run(
        &mut self,
        glyph_run: &GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        draw_mode: &DrawMode,
    ) {
        let fill = self.last_fill.take();
        // A glyph in a group drawn at zero opacity is never seen.
        if self.draws_nothing() {
            return;
        }
        // A colour blended normally shows itself where it lands, at any
        // opacity: it is judged by it (as the converter judges it).
        let look = match (draw_mode, &props.paint) {
            (DrawMode::Invisible, _) => Look::Invisible,
            (_, Paint::Color(c)) => {
                let [r, g, b, a] = c.to_rgba().to_rgba8();
                if a == 0 {
                    return;
                }
                if opaque_props(&props) && self.groups.iter().all(|g| g.keeps_colour) {
                    Look::Colour([r, g, b])
                } else {
                    Look::Other
                }
            }
            (_, Paint::Pattern(_)) => Look::Other,
        };
        let glyphs = glyph_run.glyphs();
        let drawn: Vec<DrawnGlyph> = glyphs
            .iter()
            .map(|g| (props.transform * g.transform(), unicode(g)))
            .collect();
        // The stroke of a run just filled: the same glyphs at the same
        // places, drawn again.
        if matches!(draw_mode, DrawMode::Stroke(_))
            && let Some((filled, recorded)) = fill
            && filled == drawn
        {
            for i in recorded.into_iter().flatten() {
                self.candidates[i].also = Some(look);
            }
            return;
        }
        self.run += 1;
        let mut recorded = Vec::with_capacity(glyphs.len());
        for (i, glyph) in glyphs.iter().enumerate() {
            let m = props.transform * glyph.transform();
            // The pen's advance to the next glyph, in glyph space, for a
            // glyph with no outline to take a box from.
            let advance = glyphs
                .get(i + 1)
                .map(|next| {
                    (m.inverse()
                        * (props.transform * next.transform())
                            .translation()
                            .to_point())
                    .x
                })
                .filter(|a| *a > 0. && *a < 4. * EM)
                .unwrap_or(EM / 2.);
            // A Type3 procedure that paints nothing draws an invisible
            // glyph: it is judged as invisible text is.
            let look = match &**glyph {
                Glyph::Type3(t)
                    if look != Look::Invisible
                        && !paints(t, props.transform, glyph.transform(), &props.paint) =>
                {
                    Look::Invisible
                }
                _ => look,
            };
            let before = self.candidates.len();
            self.record_glyph(glyph, m, look, advance);
            recorded.push((self.candidates.len() > before).then_some(before));
        }
        self.last_fill = (matches!(draw_mode, DrawMode::Fill(_)) && !glyphs.is_empty())
            .then_some((drawn, recorded));
    }
}

impl Collector {
    /// A glyph of the open `/ActualText` span was never drawn: the span
    /// goes whole.
    fn lose_span(&mut self) {
        if let Some(span) = self.marked.last().copied().flatten() {
            self.lost.insert(span);
        }
    }

    /// Record one glyph whose glyph space maps to device space through `m`,
    /// `advance` glyph units wide.
    fn record_glyph(&mut self, glyph: &Glyph<'_>, m: Affine, look: Look, advance: f64) {
        // No unicode: can't match against a quote; skip.
        let Some(text) = unicode(glyph) else {
            return;
        };
        // A zero-width space, word joiner or BOM draws nothing and means
        // nothing (mdoc's DOCX comment marks carry a zero-width space): find and
        // copy skip it. ZWNJ and ZWJ shape words, so they stay.
        if text
            .chars()
            .all(|c| matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}'))
        {
            return;
        }
        let x_axis = m * Point::new(EM, 0.) - m * Point::ORIGIN;
        let angle = x_axis.y.atan2(x_axis.x);
        let user = self.to_user * m;
        let origin = user * Point::ORIGIN;
        let (along, up) = (
            user * Point::new(EM, 0.) - origin,
            user * Point::new(0., EM) - origin,
        );
        // The font's own advance, else the pen's move to the next glyph.
        let width = match glyph {
            Glyph::Outline(o) => o.advance_width(),
            Glyph::Type3(t) => t.advance_width(),
        }
        .map(f64::from)
        .filter(|a| a.is_finite() && *a >= 0.);
        let pen = width.unwrap_or(advance) / EM;
        let outline = match glyph {
            Glyph::Outline(o) => Some(o.outline().bounding_box()),
            Glyph::Type3(_) => None,
        }
        .filter(|b| b.area() > 0.);
        // A glyph with no outline (an OCR layer's GlyphLessFont, a Type3
        // procedure) stands for the em box its advance spans.
        let spans = width.filter(|w| *w > 0.).unwrap_or(advance);
        let extent = match (width.filter(|w| *w > 0.), outline) {
            (Some(w), _) => (0., w / EM),
            (None, Some(b)) => (b.x0 / EM, b.x1 / EM),
            (None, None) => (0., spans / EM),
        };
        // On-page bbox: the glyph outline transformed by `m` (the run's transform
        // times the glyph's own, mirroring hayro's renderer). Device space here is
        // page points with a top-left origin (we run at scale 1 with
        // `initial_transform(true)`).
        // Keep the PDF's own whitespace glyphs (normalized to one space): they mark
        // real word boundaries, so words aren't run together and — crucially — a font's
        // intra-word letter-spacing isn't mistaken for a space. They have no outline,
        // so use a thin box at the pen origin.
        let (text, bbox, outlined) = if text.chars().all(char::is_whitespace) {
            let p = m.translation();
            (
                " ".to_string(),
                Rect::new(p.x, p.y, p.x + 1.0, p.y + 1.0),
                true,
            )
        } else {
            let gb = outline.unwrap_or(Rect::new(0., EM_BOX.0 * EM, spans, EM_BOX.1 * EM));
            // Transform the glyph-space bbox corners by `m`, take their extent.
            let corners = [
                m * Point::new(gb.x0, gb.y0),
                m * Point::new(gb.x1, gb.y0),
                m * Point::new(gb.x1, gb.y1),
                m * Point::new(gb.x0, gb.y1),
            ];
            let bbox = corners[1..]
                .iter()
                .fold(Rect::from_points(corners[0], corners[0]), |r, &p| {
                    r.union_pt(p)
                });
            // Drawn at no size (`0 Tf`, a flattened matrix): nothing shows.
            if !(bbox.width() > MIN_SIDE && bbox.height() > MIN_SIDE) {
                self.lose_span();
                return;
            }
            (text, bbox, outline.is_some())
        };
        // Wholly outside its clip (the page's included): never drawn.
        let clip = self.clip().bbox;
        let inside = clip.intersect(bbox);
        let clipped = inside.width() <= 0. || inside.height() <= 0.;
        if clipped && !clip.contains(bbox.center()) {
            self.lose_span();
            return;
        }
        let seq = self.next_seq();
        self.candidates.push(Candidate {
            text,
            bbox,
            shown: if clipped { bbox } else { inside },
            seq,
            look,
            also: None,
            outlined,
            angle,
            run: self.run,
            origin,
            along,
            up,
            frame: m * Affine::scale(EM),
            advance: pen,
            extent,
            annot: self.drawing,
            span: self.marked.last().copied().flatten(),
        });
    }
}

/// Whether the Type3 glyph `t`, drawn by a run under `transform` at
/// `glyph_transform` in `paint`, paints anything at all.
fn paints<'a>(
    t: &hayro::hayro_interpret::font::Type3Glyph<'a>,
    transform: Affine,
    glyph_transform: Affine,
    paint: &Paint<'a>,
) -> bool {
    /// Notes whether anything is drawn.
    struct Probe(bool);
    impl<'a> Device<'a> for Probe {
        fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, mode: &DrawMode) {
            self.0 |= !matches!(mode, DrawMode::Invisible);
        }
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
        fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, mode: &DrawMode) {
            self.0 |= !matches!(mode, DrawMode::Invisible);
        }
        fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
            self.0 = true;
        }
        fn pop_clip(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let mut probe = Probe(false);
    t.interpret(&mut probe, transform, glyph_transform, paint);
    probe.0
}

/// A glyph's unicode text, if it maps to any.
fn unicode(glyph: &Glyph<'_>) -> Option<String> {
    match glyph.as_unicode()? {
        BfString::Char(c) => Some(c.to_string()),
        BfString::String(s) => Some(s),
    }
}

/// Glyph-space units per em (hayro's `UNITS_PER_EM`).
const EM: f64 = 1000.;

/// The em box a glyph with no outline stands for, from and to, in ems up
/// from its baseline.
const EM_BOX: (f64, f64) = (-0.2, 0.8);

/// The smallest glyph side, in points, that draws something a reader sees.
const MIN_SIDE: f64 = 0.1;

/// The scale the page is drawn at to look for ink under OCR text: a 10 pt
/// line is 20 pixels tall, enough to tell letters from paper.
const INK_SCALE: f64 = 2.0;

/// The most pixels that drawing may take (64 MiB of RGBA). A larger page is
/// drawn smaller; one that would come out under half scale is not drawn, and
/// text that needs ink stays out.
const INK_PIXELS: f64 = 16_000_000.;

/// Extract the text layer of page `index` (0-based): only the glyphs a reader
/// can see (see `visibility`), so every reader of it — Find, selection, Copy —
/// sees the same eligible text. Runs a non-rasterizing interpret pass, plus one
/// bounded render when the page carries text whose ink must be checked, so a
/// host should cache the result. Returns `None` if the page doesn't exist.
pub fn extract_page_text(doc: &Document, index: usize) -> Option<PageText> {
    let page = doc.pages().get(index)?;
    let (page_w, page_h) = page.render_dimensions();
    // Scale 1 + `initial_transform(true)` → device space is page points, top-left
    // origin, which we normalize by the page size.
    let initial = page.initial_transform(true).to_kurbo();
    let page_rect = Rect::new(0.0, 0.0, page_w as f64, page_h as f64);
    let cache = InterpreterCache::new();
    // The page, then its annotations: their appearances are told apart by
    // their clips, so a widget's value and a mark's own text are judged as
    // the converter judges them.
    let pass = |content| {
        Context::new(
            initial,
            page_rect,
            &cache,
            page.xref(),
            InterpreterSettings {
                render_content: content,
                ..InterpreterSettings::default()
            },
        )
    };
    let mut collector = Collector {
        candidates: Vec::new(),
        log: PaintLog::new(page, initial),
        seq: 0,
        clips: vec![Clip {
            bbox: page_rect,
            exact: true,
        }],
        groups: Vec::new(),
        last_fill: None,
        to_user: initial.inverse(),
        run: 0,
        annots: None,
        next_annot: 0,
        drawing: None,
        marked: Vec::new(),
        spans: 0,
        lost: Default::default(),
    };
    interpret_page(page, &mut pass(RenderContent::PAGE), &mut collector);
    collector.clips.truncate(1);
    collector.marked.clear();
    collector.last_fill = None;
    collector.annots = Some(drawn_annotations(page, initial));
    interpret_page(page, &mut pass(RenderContent::ANNOTATIONS), &mut collector);
    if page_w <= 0.0 || page_h <= 0.0 {
        return Some(PageText::new(Vec::new(), false));
    }

    let Collector {
        candidates,
        log,
        lost,
        ..
    } = collector;
    // Covers and hidden paint first: a glyph shows if any drawing of it does.
    let shows = |c: &Candidate, look: Look| !log.hides(c.shown, c.seq, look);
    let mut keep: Vec<bool> = candidates
        .iter()
        .map(|c| shows(c, c.look) || c.also.is_some_and(|l| shows(c, l)))
        .collect();
    // Marks hide whole words, judged as the converter judges them.
    for (k, covered) in keep.iter_mut().zip(covered_by_marks(&candidates, &log)) {
        *k &= !covered;
    }
    // A mark's own text is never the page's; a field's value goes whole
    // when a mark covers its widget.
    for (c, k) in candidates.iter().zip(keep.iter_mut()) {
        match c.annot {
            Some(AnnotKind::Cover) => *k = false,
            Some(AnnotKind::Widget(widget)) if log.covers_field(widget) => *k = false,
            _ => {}
        }
    }
    // Invisible text must stand for an image shown on top with no visible
    // glyph over it; it and glyphs without outlines then need ink there.
    let invisible = |c: &Candidate| c.look == Look::Invisible && c.also.is_none();
    let visible: Vec<Rect> = candidates
        .iter()
        .zip(&keep)
        .filter(|(c, k)| **k && !invisible(c) && c.text != " ")
        .map(|(c, _)| c.shown)
        .collect();
    for (c, k) in candidates.iter().zip(keep.iter_mut()) {
        if *k && invisible(c) && c.text != " " {
            *k = log.image_on_top(c.shown)
                && !visible
                    .iter()
                    .any(|v| v.intersect(c.shown).area() > 0. && v.width() > 0.);
        }
    }
    let needs_ink = |c: &Candidate| c.text != " " && (invisible(c) || !c.outlined);
    if candidates
        .iter()
        .zip(&keep)
        .any(|(c, &k)| k && needs_ink(c))
    {
        let pixels = f64::from(page_w) * f64::from(page_h);
        let scale = INK_SCALE.min((INK_PIXELS / pixels.max(1.)).sqrt());
        let drawn = (scale >= INK_SCALE / 4.)
            .then(|| crate::page_luma(doc, index, scale as f32).ok())
            .flatten();
        // An invisible glyph with no outline has only its em box: it stands
        // for letters of its word, which the page must show.
        let stand_in = |c: &Candidate| invisible(c) && !c.outlined;
        for (c, k) in candidates.iter().zip(keep.iter_mut()) {
            if *k && needs_ink(c) && !stand_in(c) {
                *k = drawn
                    .as_ref()
                    .is_some_and(|(w, h, luma)| shows_ink(luma, *w, *h, scale, c.shown));
            }
        }
        for word in words(&candidates) {
            let ids: Vec<usize> = word.filter(|&i| stand_in(&candidates[i])).collect();
            if !ids.iter().any(|&i| keep[i]) {
                continue;
            }
            let glyphs: Vec<StandIn> = (ids.iter().map(|&i| &candidates[i]))
                .map(|c| StandIn {
                    frame: c.frame,
                    along: c.extent,
                    up: EM_BOX,
                    shown: c.shown,
                })
                .collect();
            let shows =
                (drawn.as_ref()).map(|(w, h, luma)| shows_letters(luma, *w, *h, scale, &glyphs));
            for (n, &i) in ids.iter().enumerate() {
                keep[i] &= shows.as_ref().is_some_and(|s| s[n]);
            }
        }
    }

    // An `/ActualText` span any glyph of which is hidden, covered or never
    // drawn goes whole: its text can't be told apart by glyph.
    let mut gone = lost;
    gone.extend(
        (candidates.iter().zip(&keep))
            .filter(|(c, k)| !**k && c.text != " ")
            .filter_map(|(c, _)| c.span),
    );
    for (c, k) in candidates.iter().zip(keep.iter_mut()) {
        if c.span.is_some_and(|span| gone.contains(&span)) {
            *k = false;
        }
    }

    let mut runs = Vec::new();
    let mut gap = false;
    let mut prev: Option<(usize, Point, kurbo::Vec2, f64)> = None;
    for (c, k) in candidates.into_iter().zip(keep) {
        if !k {
            gap = true;
            continue;
        }
        // A new show operator a space or more past the last one's pen on
        // its baseline: a word break the PDF drew as a move, not a glyph.
        let space_before = prev.is_some_and(|(run, origin, along, advance)| {
            let em = along.hypot();
            let dir = along / em.max(f64::EPSILON);
            let pen = origin + along * advance;
            let step = c.origin - pen;
            run != c.run
                && em > 0.
                && step.dot(dir) >= SPACE_EMS * em
                && step.cross(dir).abs() < 0.5 * em
        });
        prev = Some((c.run, c.origin, c.along, c.advance));
        let b = c.bbox;
        let rect = NormRect {
            x: (b.x0 as f32 / page_w).clamp(0.0, 1.0),
            y: (b.y0 as f32 / page_h).clamp(0.0, 1.0),
            w: ((b.x1 - b.x0) as f32 / page_w).clamp(0.0, 1.0),
            h: ((b.y1 - b.y0) as f32 / page_h).clamp(0.0, 1.0),
        };
        runs.push(Run {
            upright: upright(c.bbox, c.angle),
            along: (c.angle.cos() as f32 * page_w, c.angle.sin() as f32 * page_h),
            text: c.text,
            rect,
            gap_before: std::mem::take(&mut gap),
            space_before,
        });
    }
    let page = (f64::from(page_w), f64::from(page_h));
    Some(PageText::new(
        furniture_to_edges(runs, page),
        log.uncertain(),
    ))
}

/// The most lines moved to each edge by [`furniture_to_edges`].
const MOST_FURNITURE: usize = 8;

/// How far into the page from its top or bottom edge, as a share of its
/// height, a header or footer lies.
const FURNITURE_BAND: f64 = 0.15;

/// The clear space, in its line's heights, between a header or footer and
/// the nearest line of the body.
const FURNITURE_GAP: f64 = 1.5;

/// `runs` with a header or footer drawn out of place moved to the page's
/// edge: a line drawn before others but lying below every line that stays,
/// in the page's bottom band ([`FURNITURE_BAND`]) and clear of them
/// ([`FURNITURE_GAP`]) (a footer drawn first), goes to the end, and one
/// drawn after others but lying above them all in the top band, clear of
/// them (a header drawn last), to the start. So a selection, which runs in
/// this order, never reaches past its end's line to take the page's
/// furniture, and a copy reads header, body, footer. Any other line keeps
/// its place, so columns read as drawn; a page whose lines don't read
/// downward is left as drawn. `page` is the page's size in points.
fn furniture_to_edges(runs: Vec<Run>, page: (f64, f64)) -> Vec<Run> {
    // Lines: runs drawn in a row on one line.
    let mut lines: Vec<(Range<usize>, Rect)> = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        match lines.last_mut() {
            Some((range, bbox)) if !new_line(runs[range.end - 1].upright, run.upright) => {
                range.end = i + 1;
                *bbox = bbox.union(run.upright);
            }
            _ => lines.push((i..i + 1, run.upright)),
        }
    }
    let mut stays = vec![true; lines.len()];
    let mut end = Vec::new();
    let mut start = Vec::new();
    // The page as each line reads it: turned as its first run is.
    let page_of = |k: usize| {
        let (along_x, along_y) = runs[lines[k].0.start].along;
        let angle = (f64::from(along_y) / page.1).atan2(f64::from(along_x) / page.0);
        upright(Rect::new(0., 0., page.0, page.1), angle)
    };
    // The line in the bottom (or top) band, clear below (or above) every
    // other line that stays, when a line that stays is drawn after (or
    // before) it.
    let edge = |stays: &[bool], below: bool| -> Option<usize> {
        let kept: Vec<usize> = (0..lines.len()).filter(|&k| stays[k]).collect();
        kept.iter().copied().find(|&k| {
            let b = lines[k].1;
            let edge = page_of(k);
            let band = FURNITURE_BAND * edge.height();
            let in_band = if below {
                b.y0 >= edge.y1 - band
            } else {
                b.y1 <= edge.y0 + band
            };
            let clear = |o: Rect| {
                let space = FURNITURE_GAP * b.height().max(o.height());
                if below {
                    b.y0 - o.y1 >= space
                } else {
                    o.y0 - b.y1 >= space
                }
            };
            let out_of_place = if below {
                kept.iter().any(|&o| o > k)
            } else {
                kept.iter().any(|&o| o < k)
            };
            in_band && out_of_place && kept.iter().all(|&o| o == k || clear(lines[o].1))
        })
    };
    while end.len() < MOST_FURNITURE
        && let Some(k) = edge(&stays, true)
    {
        stays[k] = false;
        end.push(k);
    }
    while start.len() < MOST_FURNITURE
        && let Some(k) = edge(&stays, false)
    {
        stays[k] = false;
        start.push(k);
    }
    if end.is_empty() && start.is_empty() {
        return runs;
    }
    // Only where the lines that stay read downward.
    let kept: Vec<Rect> = (0..lines.len())
        .filter(|&k| stays[k])
        .map(|k| lines[k].1)
        .collect();
    let down = kept.windows(2).filter(|w| w[1].y0 >= w[0].y0).count();
    if down * 2 < kept.len().saturating_sub(1) {
        return runs;
    }
    start.sort_unstable();
    end.sort_unstable();
    let order: Vec<usize> = start
        .iter()
        .copied()
        .chain((0..lines.len()).filter(|&k| stays[k]))
        .chain(end.iter().copied())
        .collect();
    let mut runs: Vec<Option<Run>> = runs.into_iter().map(Some).collect();
    order
        .into_iter()
        .flat_map(|k| lines[k].0.clone())
        .map(|i| runs[i].take().expect("each run once"))
        .collect()
}

/// `r` turned by `-angle`, so a baseline at `angle` runs left to right.
fn upright(r: Rect, angle: f64) -> Rect {
    let turn = Affine::rotate(-angle);
    let pts = [
        turn * Point::new(r.x0, r.y0),
        turn * Point::new(r.x1, r.y0),
        turn * Point::new(r.x1, r.y1),
        turn * Point::new(r.x0, r.y1),
    ];
    pts[1..]
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |b, &p| b.union_pt(p))
}

/// Whether `b` starts a new line after `a` (upright boxes): its middle is
/// off `a`'s line, or it goes back before `a`.
fn new_line(a: Rect, b: Rect) -> bool {
    let line_h = a.height().max(b.height()).max(0.001);
    // A small glyph high or low on the line (an apostrophe, a comma) sits
    // within the taller one's reach.
    let (tall, small) = if a.height() >= b.height() {
        (a, b)
    } else {
        (b, a)
    };
    let within = small.center().y >= tall.y0 - tall.height() / 2.
        && small.center().y <= tall.y1 + tall.height() / 2.;
    ((a.center().y - b.center().y).abs() > line_h * 0.6 && !within) || b.x1 < a.x0
}

/// Whether a space lies between `a` and `b` on one line (upright boxes).
fn gap(a: Rect, b: Rect) -> bool {
    let line_h = a.height().max(b.height()).max(0.001);
    b.x0 - a.x1 > line_h * 0.6
}

/// The pen move, in ems, past which a new show operator starts a word.
const SPACE_EMS: f64 = 0.15;

/// A run is upright when its axes are within this of the page's (0.5°).
const UPRIGHT: f64 = 0.008_727;

/// Which of `candidates` marks hide, as the converter judges them
/// (pdf-inspector's annotation covers, from PdfCraft's audit):
///
/// - a word is the non-space characters of one show operator between
///   spaces; each glyph of an `/ActualText` span is judged alone, and the
///   span goes whole when any of them is out;
/// - its box is its glyphs' measured boxes, each over its own advance from
///   its own pen origin, from a quarter of its height below its baseline to
///   its full height above; a glyph holding several characters (a
///   ligature) shares its box equally among them;
/// - it is covered when one box of one mark holds half of it or more;
/// - a run narrower than 0.2 of its height per non-space character can't
///   place its words: it is judged whole, over its span reaching 0.6 of its
///   height per character to each side, and covered when any hiding mark
///   touches that;
/// - a run that isn't upright on the page is judged by its glyphs' ink
///   instead, word by word (the converter keeps it; the viewer hides what it
///   sees covered).
///
/// Past the bounds on marks read, the whole page is covered.
fn covered_by_marks(candidates: &[Candidate], log: &PaintLog) -> Vec<bool> {
    let mut out = vec![false; candidates.len()];
    if log.page_covered() {
        out.fill(true);
        return out;
    }
    // A glyph of an `/ActualText` span alone, as a run of one: its own
    // orientation, look and box. Its span then goes whole when any glyph of
    // it is out (see `page_text`).
    let mut start = 0;
    while start < candidates.len() {
        let end = match candidates[start].span {
            Some(_) => start + 1,
            None => (start..candidates.len())
                .find(|&i| {
                    candidates[i].span.is_some() || candidates[i].run != candidates[start].run
                })
                .unwrap_or(candidates.len()),
        };
        judge_unit(&candidates[start..end], log, &mut out[start..end]);
        start = end;
    }
    out
}

/// The pen gap, in ems, from which the converter may split a run at a
/// `TJ` offset: its smallest word gap (pdf-inspector's
/// `word_gap_threshold`, 80 thousandths of an em). Larger gaps split it
/// into columns.
const PIECE_GAP_EMS: f64 = 0.08;

/// [`judge_run`] for one unit, and for each piece of it between pen gaps
/// of [`PIECE_GAP_EMS`] or more: a `TJ` offset the converter may break the
/// run at. A word either judgment covers is out, so the viewer is at least
/// as strict however the converter's thresholds fall.
fn judge_unit(run: &[Candidate], log: &PaintLog, out: &mut [bool]) {
    judge_run(run, log, out);
    let breaks: Vec<usize> = (1..run.len())
        .filter(|&i| {
            let (a, b) = (&run[i - 1], &run[i]);
            let em = a.along.hypot();
            em > 0. && {
                let pen = a.origin + a.along * a.advance;
                ((b.origin - pen).dot(a.along) / (em * em)).abs() >= PIECE_GAP_EMS
            }
        })
        .collect();
    if breaks.is_empty() {
        return;
    }
    let mut piece = vec![false; run.len()];
    for (from, to) in std::iter::once(0)
        .chain(breaks.iter().copied())
        .zip(breaks.iter().copied().chain(std::iter::once(run.len())))
    {
        judge_run(&run[from..to], log, &mut piece[from..to]);
    }
    for (o, p) in out.iter_mut().zip(piece) {
        *o |= p;
    }
}

/// Whether a mark that hides any of `glyphs` as drawn covers `test`'s
/// area: a mark counts against the word when it hides one of its glyphs.
fn hides_any(glyphs: &[Candidate], test: impl Fn(Look, Option<Look>) -> bool) -> bool {
    let mut looks: Vec<(Look, Option<Look>)> = Vec::new();
    for c in glyphs.iter().filter(|c| c.text != " ") {
        if !looks.contains(&(c.look, c.also)) {
            looks.push((c.look, c.also));
        }
    }
    looks.into_iter().any(|(look, also)| test(look, also))
}

/// [`covered_by_marks`] for one show operator's glyphs, or one glyph of an
/// `/ActualText` span. A word is out when a mark covers it; otherwise each
/// glyph half under one box of a mark is out and the rest stays, as the
/// converter judges (#1850): "Account:1234" with only "1234" under a mark
/// keeps "Account:". Each glyph is judged as drawn (its colour and
/// stroke), and a word by every way its glyphs were drawn.
fn judge_run(run: &[Candidate], log: &PaintLog, out: &mut [bool]) {
    if run.iter().all(|c| c.text == " ") {
        return;
    }
    let (head, last) = (&run[0], &run[run.len() - 1]);
    let (em, height) = (head.along.hypot(), head.up.hypot());
    let upright = em > 0.
        && height > 0.
        && (head.along.y / em).abs() <= UPRIGHT
        && (head.up.x / height).abs() <= UPRIGHT
        && head.up.y > 0.;
    if !upright {
        // The word whole, else glyph by glyph.
        let judge = |word: std::ops::Range<usize>, out: &mut [bool]| {
            let boxes: Vec<Rect> = run[word.clone()].iter().map(|c| c.bbox).collect();
            if hides_any(&run[word.clone()], |look, also| {
                log.marks_word(&boxes, look, also)
            }) {
                out[word].fill(true);
                return;
            }
            for i in word {
                let c = &run[i];
                if c.text != " " && log.marks_word(&[c.bbox], c.look, c.also) {
                    out[i] = true;
                }
            }
        };
        for word in words(run) {
            judge(word, out);
        }
        return;
    }
    let dir = head.along.x.signum();
    let letters: usize = (run.iter())
        .filter(|c| c.text != " ")
        .map(|c| c.text.chars().count())
        .sum();
    let width = (last.origin.x - head.origin.x) * dir + last.advance * em;
    let (bottom, top) = (head.origin.y - 0.25 * height, head.origin.y + height);
    // Each glyph's box: over its measured extent along its baseline from
    // its own pen origin, from a quarter of its height below that baseline
    // to its full height above.
    let glyph = |c: &Candidate| {
        let (a, b) = (
            c.origin.x + c.along.x * c.extent.0,
            c.origin.x + c.along.x * c.extent.1,
        );
        let height = c.up.hypot();
        Rect::new(
            a.min(b),
            c.origin.y - 0.25 * height,
            a.max(b),
            c.origin.y + height,
        )
    };
    let union = |boxes: &mut dyn Iterator<Item = Rect>| boxes.reduce(|a, b| a.union(b));
    if width < 0.2 * height * letters as f64 {
        let total: usize = run.iter().map(|c| c.text.chars().count()).sum();
        let reach = 0.6 * height * total as f64;
        let end = head.origin.x + dir * width.max(0.);
        let mut area = Rect::new(head.origin.x.min(end), bottom, head.origin.x.max(end), top);
        if let Some(glyphs) = union(&mut run.iter().map(glyph)) {
            area = area.union(glyphs);
        }
        let area = area.inflate(reach, 0.);
        if hides_any(run, |look, also| log.touches(area, look, also)) {
            out.fill(true);
        }
        return;
    }
    // A glyph is out when one of its characters, sharing its box equally
    // (a ligature's), lies half under one box of a mark.
    let covered = |c: &Candidate| {
        let (b, n) = (glyph(c), c.text.chars().count().max(1));
        let share = b.width() / n as f64;
        (0..n).any(|k| {
            let x = b.x0 + share * k as f64;
            let part = Rect::new(x, b.y0, x + share, b.y1);
            log.covers_word(part, c.look, c.also)
        })
    };
    // The word whole, over its glyphs' boxes, else glyph by glyph.
    let judge = |range: std::ops::Range<usize>, out: &mut [bool]| {
        let word = union(&mut (run[range.clone()].iter()).map(glyph));
        let whole = word.is_some_and(|word| {
            hides_any(&run[range.clone()], |look, also| {
                log.covers_word(word, look, also)
            })
        });
        if whole {
            out[range].fill(true);
            return;
        }
        for i in range {
            if run[i].text != " " && covered(&run[i]) {
                out[i] = true;
            }
        }
    };
    let mut word: Option<usize> = None;
    for (i, c) in run.iter().enumerate() {
        if c.text == " " {
            if let Some(from) = word.take() {
                judge(from..i, out);
            }
        } else if word.is_none() {
            word = Some(i);
        }
    }
    if let Some(from) = word {
        judge(from..run.len(), out);
    }
}

/// The words of `candidates`, as index ranges: glyphs in draw order between
/// spaces, line changes and gaps along the baseline (the breaks `join_runs`
/// reads), measured turned upright so a turned page splits as it reads.
fn words(candidates: &[Candidate]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in candidates.iter().enumerate() {
        let breaks = c.text == " "
            || i.checked_sub(1).is_some_and(|p| {
                let prev = &candidates[p];
                let (a, b) = (upright(prev.bbox, prev.angle), upright(c.bbox, prev.angle));
                new_line(a, b) || gap(a, b)
            });
        if breaks && let Some(s) = start.take() {
            out.push(s..i);
        }
        if c.text != " " && start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push(s..candidates.len());
    }
    out
}

/// Stands in `letters` for glyphs left out between two runs.
const GAP: char = '\u{0}';

/// A page's extracted text: the runs in draw order, plus a whitespace-stripped,
/// lowercased index for robust quote matching.
pub struct PageText {
    runs: Vec<Run>,
    /// Lowercased, whitespace-removed concatenation of every run's text — what
    /// [`locate`](PageText::locate) searches.
    letters: String,
    /// `owner[b]` is the run index that produced byte `b` of `letters` (byte-aligned,
    /// so byte offsets from `find` / slicing map straight to runs, even across
    /// multi-byte chars).
    owner: Vec<usize>,
    /// Some of the page's marks or paints could not be read (see
    /// [`PageText::is_uncertain`]).
    uncertain: bool,
}

impl PageText {
    fn new(runs: Vec<Run>, uncertain: bool) -> Self {
        let mut letters = String::new();
        let mut owner = Vec::new();
        for (ri, run) in runs.iter().enumerate() {
            // A separator no query holds, so a match can't bridge left-out glyphs.
            if run.gap_before && !letters.is_empty() {
                letters.push(GAP);
                owner.push(ri);
            }
            for ch in run.text.chars() {
                if ch.is_whitespace() {
                    continue;
                }
                for lc in ch.to_lowercase() {
                    let before = letters.len();
                    letters.push(lc);
                    // One owner entry per *byte*, so byte indices from `find` /
                    // slicing line up with `owner` even for multi-byte (non-ASCII)
                    // chars — otherwise a byte index can land mid-char and panic.
                    for _ in before..letters.len() {
                        owner.push(ri);
                    }
                }
            }
        }
        Self {
            runs,
            letters,
            owner,
            uncertain,
        }
    }

    /// Whether the page's covers could not all be read (a malformed
    /// `/Annots`, or more paints than are judged). Its text is kept, as the
    /// Markdown keeps it, but a copy that touches it is not known clean.
    pub fn is_uncertain(&self) -> bool {
        self.uncertain
    }

    /// The whitespace-stripped, lowercased search key for `s` — the same normalization
    /// `letters` is built with, so a key produced here matches against it.
    fn search_key(s: &str) -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != GAP)
            .flat_map(|c| c.to_lowercase())
            .collect()
    }

    /// A readable reconstruction of the page text (spaces inserted on horizontal
    /// gaps, newlines on baseline changes). For search / display — `locate` uses the
    /// whitespace-insensitive index instead.
    pub fn text(&self) -> String {
        Self::join_runs(&self.runs, true)
    }

    /// Walk `runs`, appending each run's text with a break inserted between two *real*
    /// glyphs (the PDF's own space glyphs carry word breaks, so spaces are excluded from
    /// the compare — an unreliable space rect mustn't force a break). With `newlines`, a
    /// baseline change becomes a newline and a horizontal gap a space (the readable
    /// reconstruction); without it, either one becomes a single space (the one-line join).
    fn join_runs(runs: &[Run], newlines: bool) -> String {
        let mut out = String::new();
        let mut prev: Option<&Run> = None;
        for run in runs {
            if let Some(p) = prev
                && run.text != " "
                && p.text != " "
            {
                let new_line = new_line(p.upright, run.upright);
                let gap = gap(p.upright, run.upright) || run.gap_before || run.space_before;
                if newlines {
                    if new_line {
                        out.push('\n');
                    } else if gap && !out.ends_with(|c: char| c.is_whitespace()) {
                        out.push(' ');
                    }
                } else if new_line || gap {
                    out.push(' ');
                }
            }
            out.push_str(&run.text);
            prev = Some(run);
        }
        out
    }

    /// Every (non-overlapping) case- and whitespace-insensitive match of `needle` on
    /// the page, each as one normalized rect per line it spans (for find-in-PDF).
    /// Matches are returned in reading order. (`search` feature.)
    pub fn find_matches(&self, needle: &str) -> Vec<Vec<NormRect>> {
        let key = Self::search_key(needle);
        if key.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(rel) = self.letters[from..].find(&key) {
            let start = from + rel;
            let end = start + key.len();
            let mut run_ids: Vec<usize> = self.owner[start..end].to_vec();
            run_ids.dedup();
            out.push(self.group_lines(&run_ids));
            from = end; // non-overlapping
        }
        out
    }

    /// Merge a set of run indices into one rect per text line (runs sharing a
    /// baseline), so a multi-line match yields one box per line.
    fn group_lines(&self, run_ids: &[usize]) -> Vec<NormRect> {
        let mut ids = run_ids.to_vec();
        // Reading order along the baseline: lines, then along each line.
        ids.sort_by(|&a, &b| {
            let (a, b) = (self.runs[a].upright, self.runs[b].upright);
            a.y0.total_cmp(&b.y0).then(a.x0.total_cmp(&b.x0))
        });
        let mut lines: Vec<(Rect, NormRect)> = Vec::new();
        for i in ids {
            let (u, r) = (self.runs[i].upright, self.runs[i].rect);
            if let Some((line, last)) = lines.last_mut() {
                let line_h = line.height().max(u.height()).max(0.001);
                if (u.center().y - line.center().y).abs() <= line_h * 0.6 {
                    // Same line — extend the union.
                    *line = line.union(u);
                    let x = last.x.min(r.x);
                    let y = last.y.min(r.y);
                    let right = last.right().max(r.right());
                    let bottom = last.bottom().max(r.bottom());
                    *last = NormRect {
                        x,
                        y,
                        w: right - x,
                        h: bottom - y,
                    };
                    continue;
                }
            }
            lines.push((u, r));
        }
        lines.into_iter().map(|(_, r)| r).collect()
    }

    /// How many glyph runs the page holds; a selection's ends are offsets
    /// `0..=len()` between them.
    pub fn len(&self) -> usize {
        self.runs.len()
    }

    /// Whether the page holds no text.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// The run under `p`, or nearest it (0 on a page with no text).
    pub fn run_at(&self, p: NormPoint) -> usize {
        let score = |r: &NormRect| {
            let dy = (r.y - p.y).max(p.y - r.bottom()).max(0.);
            let dx = (r.x - p.x).max(p.x - r.right()).max(0.);
            dy * 8. + dx
        };
        (self.runs.iter().enumerate())
            .min_by(|(_, a), (_, b)| score(&a.rect).total_cmp(&score(&b.rect)))
            .map_or(0, |(i, _)| i)
    }

    /// The offset between runs nearest `p`: before the run under or nearest
    /// it, or after it when `p` lies past its middle along its baseline.
    pub fn offset_at(&self, p: NormPoint) -> usize {
        let i = self.run_at(p);
        match self.runs.get(i) {
            Some(run) => {
                let (x, y) = (
                    p.x - (run.rect.x + run.rect.w / 2.),
                    p.y - (run.rect.y + run.rect.h / 2.),
                );
                if x * run.along.0 + y * run.along.1 > 0. {
                    i + 1
                } else {
                    i
                }
            }
            None => i,
        }
    }

    /// The runs of the word holding the run at `offset`: between spaces, left
    /// out glyphs, line changes and gaps.
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        self.expand(offset, |a, b| {
            a.text == " "
                || b.text == " "
                || b.gap_before
                || b.space_before
                || new_line(a.upright, b.upright)
                || gap(a.upright, b.upright)
        })
    }

    /// The runs of the line holding the run at `offset`.
    pub fn line_at(&self, offset: usize) -> Range<usize> {
        self.expand(offset, |a, b| new_line(a.upright, b.upright))
    }

    /// The runs around `offset` up to a break `splits` finds between two
    /// neighbours; empty when the page has no text.
    fn expand(&self, offset: usize, splits: impl Fn(&Run, &Run) -> bool) -> Range<usize> {
        if self.runs.is_empty() {
            return 0..0;
        }
        let at = offset.min(self.runs.len() - 1);
        let mut start = at;
        while start > 0 && !splits(&self.runs[start - 1], &self.runs[start]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < self.runs.len() && !splits(&self.runs[end - 1], &self.runs[end]) {
            end += 1;
        }
        start..end
    }

    /// One box per line over the runs in `range` (offsets), for painting a
    /// selection.
    pub fn rects(&self, range: Range<usize>) -> Vec<NormRect> {
        let range = range.start.min(self.runs.len())..range.end.min(self.runs.len());
        let ids: Vec<usize> = range.filter(|&i| self.runs[i].text != " ").collect();
        self.group_lines(&ids)
    }

    /// The text of the runs in `range` (offsets), for the clipboard: in draw
    /// order, line breaks kept, each line's spaces collapsed to one.
    pub fn text_in(&self, range: Range<usize>) -> String {
        let range = range.start.min(self.runs.len())..range.end.min(self.runs.len());
        Self::join_runs(&self.runs[range], true)
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned()
    }
}
