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
    InterpreterCache, InterpreterSettings, Paint, SoftMask, TransformExt, interpret_page,
};
use std::ops::Range;

use kurbo::{Affine, BezPath, Point, Rect, Shape};

use crate::Document;
use crate::visibility::{Look, PaintKind, PaintLog, as_rect, fill_shapes, shows_ink};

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
    /// Glyphs left out (see `visibility`) were drawn just before this one, so
    /// a match never joins the words on either side of them.
    gap_before: bool,
}

/// A glyph as drawn, before `visibility` judges it: device-space box, its
/// place in paint order, and how it was drawn.
struct Candidate {
    text: String,
    bbox: Rect,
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
}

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
    groups: Vec<(bool, bool)>,
    /// The last filled glyph run: where its candidates start, how many
    /// glyphs it had and its first glyph's transform, so the stroke hayro
    /// draws next for the same run joins it instead of repeating its text.
    last_fill: Option<(usize, usize, Affine)>,
}

impl Collector {
    fn clip(&self) -> Clip {
        *self.clips.last().expect("the page clip is never popped")
    }

    fn groups_opaque(&self) -> bool {
        self.groups.iter().all(|&(opaque, _)| opaque)
    }

    fn draws_nothing(&self) -> bool {
        self.groups.iter().any(|&(_, nothing)| nothing)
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
        // Strokes are lines: neither a background nor a cover (as the
        // converter judges them).
        if matches!(draw_mode, DrawMode::Stroke(_) | DrawMode::Invisible) || self.draws_nothing() {
            return;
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
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend: BlendMode,
    ) {
        let opaque = opacity >= 1.0 && mask.is_none() && matches!(blend, BlendMode::Normal);
        self.groups.push((opaque, opacity <= 0.0));
    }

    fn pop_transparency_group(&mut self) {
        self.groups.pop();
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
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
        // A glyph in a group drawn at zero opacity is never seen.
        if self.draws_nothing() {
            return;
        }
        let look = match (draw_mode, &props.paint) {
            (DrawMode::Invisible, _) => Look::Invisible,
            (_, Paint::Color(c)) => {
                let [r, g, b, a] = c.to_rgba().to_rgba8();
                if a == 0 {
                    return;
                }
                if a == u8::MAX && opaque_props(&props) && self.groups_opaque() {
                    Look::Colour([r, g, b])
                } else {
                    Look::Other
                }
            }
            (_, Paint::Pattern(_)) => Look::Other,
        };
        let glyphs = glyph_run.glyphs();
        let first = glyphs.first().map(|g| props.transform * g.transform());
        // The stroke of a run just filled: the same glyphs, drawn again.
        if matches!(draw_mode, DrawMode::Stroke(_))
            && let (Some((start, len, at)), Some(first)) = (self.last_fill, first)
            && len == glyphs.len()
            && at == first
        {
            for c in &mut self.candidates[start..] {
                c.also = Some(look);
            }
            self.last_fill = None;
            return;
        }
        let start = self.candidates.len();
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
            self.record_glyph(glyph, m, look, advance);
        }
        self.last_fill = match (draw_mode, first) {
            (DrawMode::Fill(_), Some(first)) if self.candidates.len() - start == glyphs.len() => {
                Some((start, glyphs.len(), first))
            }
            _ => None,
        };
    }
}

impl Collector {
    /// Record one glyph whose glyph space maps to device space through `m`,
    /// `advance` glyph units wide.
    fn record_glyph(&mut self, glyph: &Glyph<'_>, m: Affine, look: Look, advance: f64) {
        let text = match glyph.as_unicode() {
            Some(BfString::Char(c)) => c.to_string(),
            Some(BfString::String(s)) => s,
            None => return, // no unicode → can't match against a quote; skip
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
            // A glyph with no outline (an OCR layer's GlyphLessFont, a Type3
            // procedure) stands for the em box its pen advance spans.
            let outline = match glyph {
                Glyph::Outline(o) => Some(o.outline().bounding_box()),
                Glyph::Type3(_) => None,
            }
            .filter(|b| b.area() > 0.);
            let gb = outline.unwrap_or(Rect::new(0., -0.2 * EM, advance, 0.8 * EM));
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
                return;
            }
            (text, bbox, outline.is_some())
        };
        // Wholly outside its clip (the page's included): never drawn.
        let clip = self.clip().bbox;
        let inside = clip.intersect(bbox);
        if (inside.width() <= 0. || inside.height() <= 0.) && !clip.contains(bbox.center()) {
            return;
        }
        let seq = self.next_seq();
        self.candidates.push(Candidate {
            text,
            bbox,
            seq,
            look,
            also: None,
            outlined,
            angle,
        });
    }
}

/// Glyph-space units per em (hayro's `UNITS_PER_EM`).
const EM: f64 = 1000.;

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
    let mut ctx = Context::new(
        initial,
        page_rect,
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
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
    };
    interpret_page(page, &mut ctx, &mut collector);
    if page_w <= 0.0 || page_h <= 0.0 {
        return Some(PageText::new(Vec::new(), false));
    }

    let Collector {
        candidates, log, ..
    } = collector;
    // Covers and hidden paint first: a glyph shows if any drawing of it does.
    let shows = |c: &Candidate, look: Look| !log.hides(c.bbox, c.seq, look);
    let mut keep: Vec<bool> = candidates
        .iter()
        .map(|c| shows(c, c.look) || c.also.is_some_and(|l| shows(c, l)))
        .collect();
    // A mark hides a whole word when it holds half its ink, as the converter
    // decides; the glyph rule above may drop more of it.
    for word in words(&candidates) {
        let boxes: Vec<Rect> = candidates[word.clone()].iter().map(|c| c.bbox).collect();
        if log.marks_word(&boxes, candidates[word.start].look) {
            keep[word].fill(false);
        }
    }
    // Invisible text must stand for an image shown on top with no visible
    // glyph over it; it and glyphs without outlines then need ink there.
    let invisible = |c: &Candidate| c.look == Look::Invisible && c.also.is_none();
    let visible: Vec<Rect> = candidates
        .iter()
        .zip(&keep)
        .filter(|(c, k)| **k && !invisible(c) && c.text != " ")
        .map(|(c, _)| c.bbox)
        .collect();
    for (c, k) in candidates.iter().zip(keep.iter_mut()) {
        if *k && invisible(c) && c.text != " " {
            *k = log.image_on_top(c.bbox)
                && !visible
                    .iter()
                    .any(|v| v.intersect(c.bbox).area() > 0. && v.width() > 0.);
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
        for (c, k) in candidates.iter().zip(keep.iter_mut()) {
            if *k && needs_ink(c) {
                *k = drawn
                    .as_ref()
                    .is_some_and(|(w, h, luma)| shows_ink(luma, *w, *h, scale, c.bbox));
            }
        }
    }

    let mut runs = Vec::new();
    let mut gap = false;
    for (c, k) in candidates.into_iter().zip(keep) {
        if !k {
            gap = true;
            continue;
        }
        let b = c.bbox;
        let rect = NormRect {
            x: (b.x0 as f32 / page_w).clamp(0.0, 1.0),
            y: (b.y0 as f32 / page_h).clamp(0.0, 1.0),
            w: ((b.x1 - b.x0) as f32 / page_w).clamp(0.0, 1.0),
            h: ((b.y1 - b.y0) as f32 / page_h).clamp(0.0, 1.0),
        };
        runs.push(Run {
            upright: upright(c.bbox, c.angle),
            text: c.text,
            rect,
            gap_before: std::mem::take(&mut gap),
        });
    }
    Some(PageText::new(runs, log.uncertain()))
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
    (a.center().y - b.center().y).abs() > line_h * 0.6 || b.x1 < a.x0
}

/// Whether a space lies between `a` and `b` on one line (upright boxes).
fn gap(a: Rect, b: Rect) -> bool {
    let line_h = a.height().max(b.height()).max(0.001);
    b.x0 - a.x1 > line_h * 0.6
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
                let gap = gap(p.upright, run.upright) || run.gap_before;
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
    /// it, or after it when `p` lies past its middle.
    pub fn offset_at(&self, p: NormPoint) -> usize {
        let i = self.run_at(p);
        match self.runs.get(i) {
            Some(run) if p.x > run.rect.x + run.rect.w / 2. => i + 1,
            _ => i,
        }
    }

    /// The runs of the word holding the run at `offset`: between spaces, left
    /// out glyphs, line changes and gaps.
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        self.expand(offset, |a, b| {
            a.text == " "
                || b.text == " "
                || b.gap_before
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
