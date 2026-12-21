//! **PDF viewing for [GPUI](https://www.gpui.rs/)** — a page-virtualized viewer
//! built on the pure-Rust [`hayro`](https://crates.io/crates/hayro) rasterizer (no
//! native libraries, no system-font dependency).
//!
//! Two layers, use whichever fits:
//!
//! - **Low-level primitives** (host-agnostic, pure): [`parse`] a PDF once, read page
//!   sizes with [`page_dims`], rasterize a page to a [`gpui::RenderImage`] with
//!   [`render_page`], and compute the on-screen page range with [`keep_window`].
//!   Build your own viewer on these.
//! - **A ready component**: [`PdfView`] — a self-contained gpui entity that owns its
//!   document, scroll position, off-thread rendering, and viewport eviction, so an
//!   800-page file stays as light as a one-pager. It also has built-in **zoom**,
//!   **page navigation** (including a jump-to-page input), and **DPI-aware**
//!   rendering with a host-settable **quality** multiplier. Construct it inside
//!   `cx.new` and render the `Entity<PdfView>` like any child view.
//!
//! ```no_run
//! # use std::rc::Rc;
//! # use std::path::PathBuf;
//! # use gpui::AppContext;
//! # use gpui_pdf::{PdfView, PdfStyle};
//! # fn demo(cx: &mut gpui::App, path: PathBuf) {
//! let view = cx.new(|cx| {
//!     PdfView::new(path, Rc::new(PdfStyle::default), Rc::new(|| 1.0), cx)
//! });
//! // then `view.clone()` into your element tree; call `view.update(cx, |v, cx|
//! // v.release(window, cx))` before dropping it (e.g. when its tab closes).
//! # let _ = view;
//! # }
//! ```
#![forbid(unsafe_code)]

mod focus_ring;
pub mod scrollbar;
pub use focus_ring::{FOCUS_RING_OUTSET, FocusRing, focus_ring};
use gpui::prelude::FluentBuilder;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyView, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render, RenderImage,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, div, hsla, img, point,
    px,
};
// Only the forms layer maps field rects to window space.
use gpui::{Bounds, Pixels};
use hayro::hayro_interpret::InterpreterSettings;
/// The bytes of a PDF, shared without copying (see [`PdfSource::Bytes`]).
pub use hayro::hayro_syntax::PdfData;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use image::{Frame, RgbaImage};

use gpui::deferred;

mod selection;
pub use selection::{SelectionItem, SelectionItemsFn, SelectionRun, SourceCopy};
mod text;
mod visibility;
pub use text::{NormPoint, NormRect, PageText, extract_page_text};

/// PDF outline / table-of-contents + link extraction (always available — no deps).
mod outline;
pub use outline::{LinkMark, LinkTarget, MARK_SCHEME, link_marks, page_links};
pub(crate) use outline::{OutlineItem, PdfLink};

mod forms;
pub(crate) use forms::{FormField, form_fields};

mod annotations;
pub use annotations::PageFrame;

// ─────────────────────────────── Low-level primitives ───────────────────────────────

/// A parsed PDF. Parse once (not per page) — re-parsing a large file for every page
/// is slow and churns the allocator. [`hayro`]'s `Pdf` is `Send + Sync` (std
/// feature) and caches pages internally, so it's shared via `Arc` across the
/// background render tasks.
pub type Document = Pdf;

/// Why loading a PDF failed.
#[derive(Debug)]
pub enum LoadError {
    /// The PDF is encrypted and the supplied password was missing or wrong — the
    /// caller can prompt for a password and retry via [`parse_with_password`].
    Locked,
    /// The PDF is encrypted in a way the renderer can't decrypt (an unknown
    /// security handler or algorithm), so no password opens it.
    Unsupported,
    /// Any other failure (malformed file, damaged encryption, …).
    Other(String),
}

/// Where a [`PdfView`] reads its document.
///
/// `Debug` names the variant and the byte count only: never the bytes or the
/// password, so neither reaches a log or a panic message.
#[derive(Clone)]
pub enum PdfSource {
    /// A file, read off-thread when the view opens.
    Path(PathBuf),
    /// A document already in memory: an unlocked tab's bytes, a DOCX rendered
    /// in memory, a built image PDF. `password` opens it when it's
    /// encrypted. Nothing read, decrypted or rendered from it is written
    /// anywhere; the view drops its handle on the password once the
    /// document opens.
    ///
    /// Both are shared, never copied: [`PdfData`] wraps any
    /// `Arc<T: AsRef<[u8]>>` (`PdfData::from(arc)`), and `password` any
    /// `Arc` of a string type, so a host's wiped buffers stay the only copy
    /// (beyond those lopdf and hayro make while opening the file).
    Bytes {
        bytes: PdfData,
        password: Option<Password>,
    },
}

/// A shared password: any string type, such as a host's wiped one.
pub type Password = Arc<dyn AsRef<str> + Send + Sync>;

impl From<PathBuf> for PdfSource {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl std::fmt::Debug for PdfSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::Bytes { bytes, password } => f
                .debug_struct("Bytes")
                .field("len", &bytes.as_ref().len())
                .field("password", &password.as_ref().map(|_| "***"))
                .finish(),
        }
    }
}

/// A compact header button: the Original viewer's toolbar style.
pub fn header_control(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    style: &PdfStyle,
) -> FocusRing {
    let hover = style.placeholder_bg;
    resting_control(id, label, style).hover(move |s| s.bg(hover))
}

/// [`header_control`] with no answer to the pointer.
fn resting_control(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    style: &PdfStyle,
) -> FocusRing {
    let style = *style;
    let label = label.into();
    focus_ring(id, style.focus_accent)
        .key_context("PdfControl")
        .tab_index(0)
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .min_w(px(20.0))
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .text_color(style.header_fg)
        .child(label)
}

/// The Original viewer's close button; panels reuse it so the two match.
pub fn close_control(id: impl Into<gpui::ElementId>, style: &PdfStyle) -> FocusRing {
    header_control(id, "✕", style).text_size(px(11.0))
}

/// Parse a PDF's bytes into a reusable [`Document`]. The `Document` owns the bytes,
/// so the caller can drop its own copy. Returns [`LoadError::Locked`] for a
/// password-protected file (retry with [`parse_with_password`]).
pub fn parse(bytes: impl Into<PdfData>) -> Result<Arc<Document>, LoadError> {
    parse_with_password(bytes, None)
}

/// Like [`parse`], but opens an encrypted PDF with `password`. Returns
/// [`LoadError::Locked`] if the file is password-protected and `password` is
/// missing or wrong.
pub fn parse_with_password(
    bytes: impl Into<PdfData>,
    password: Option<&str>,
) -> Result<Arc<Document>, LoadError> {
    open_document(bytes.into(), password, ViewOptions::default()).map(|(doc, _)| doc)
}

/// How a [`PdfView`] draws its document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewOptions {
    /// Leave out the PDF's own drawing of comment annotations (notes,
    /// popups, and FreeText and text markup that carry text), because the
    /// host shows them itself; stamps, ink, form widgets and markup without
    /// text stay drawn (see `annotations`).
    pub hide_comment_annotations: bool,
}

/// What the display fix-up reads and makes from a document's bytes.
struct FixedUp {
    /// The form-field widgets, read before the fix-up changes them.
    fields: Vec<FormField>,
    /// The bytes hayro renders, when the fix-up changed something.
    display: Option<Vec<u8>>,
}

/// One lopdf pass over `bytes`, opened with `password` when encrypted: the
/// form fields, and the bytes hayro renders, with every form widget given a
/// directly-renderable appearance stream (see `forms`) and, under `options`,
/// comment annotations hidden. A file lopdf decrypted always comes out
/// decrypted, in memory only: hayro 0.9 refuses an AES-128 file's owner
/// password, which lopdf and other readers accept. `display` is `None` when
/// nothing changed, or the file is unparseable or doesn't open with
/// `password`: hayro then reads the original bytes and decides.
fn fix_up(bytes: &[u8], password: Option<&str>, options: ViewOptions) -> FixedUp {
    let none = || FixedUp {
        fields: Vec::new(),
        display: None,
    };
    // An owner-only lock opens with the empty password, as lopdf tries it first.
    let load = match password {
        Some(password) => lopdf::LoadOptions::with_password(password),
        None => lopdf::LoadOptions::default(),
    };
    let Ok(mut doc) = lopdf::Document::load_mem_with_options(bytes, load) else {
        return none();
    };
    // Still encrypted: it needs a password it wasn't given.
    if doc.is_encrypted() {
        return none();
    }
    let fields = form_fields(&doc);
    let mut changed = doc.was_encrypted();
    changed |= forms::normalize_forms(&mut doc);
    if options.hide_comment_annotations {
        changed |= annotations::hide_comment_annotations(&mut doc);
    }
    let display = changed
        .then(|| {
            let mut out = Vec::with_capacity(bytes.len() + 4096);
            doc.save_to(&mut out).ok().map(|()| out)
        })
        .flatten();
    FixedUp { fields, display }
}

/// The display bytes of an open file under `options` (see [`fix_up`]).
#[cfg(test)]
fn display_bytes(bytes: &[u8], options: ViewOptions) -> Option<Vec<u8>> {
    fix_up(bytes, None, options).display
}

/// Open `bytes` with `password` and draw it under `options`: the parsed
/// document and its form fields. Returns [`LoadError::Locked`] if the file is
/// password-protected and `password` is missing or wrong.
fn open_document(
    bytes: PdfData,
    password: Option<&str>,
    options: ViewOptions,
) -> Result<(Arc<Document>, Vec<FormField>), LoadError> {
    let FixedUp { fields, display } = fix_up(bytes.as_ref(), password, options);
    // Decrypted by the fix-up, the display bytes open without a password.
    let bytes = display.map(PdfData::from).unwrap_or(bytes);
    match Pdf::new_with_password(bytes, password.unwrap_or_default()) {
        Ok(pdf) => Ok((Arc::new(pdf), fields)),
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => Err(LoadError::Locked),
        Err(LoadPdfError::Decryption(DecryptionError::UnsupportedAlgorithm)) => {
            Err(LoadError::Unsupported)
        }
        Err(e) => Err(LoadError::Other(format!("parse PDF: {e:?}"))),
    }
}

/// Everything [`PdfView`] needs to display a document: the parsed doc, per-page
/// sizes, the outline, per-page links — and, under `forms`, the form fields.
struct Prepared {
    doc: Arc<Document>,
    dims: Vec<(f32, f32)>,
    toc: Vec<OutlineItem>,
    links: Vec<Vec<PdfLink>>,
    /// Read from the ORIGINAL document (before the display fix-up), so
    /// values and rects are the file's own.
    fields: Vec<FormField>,
}

/// Open `bytes` with `password` and measure it — the off-thread half of a load.
fn prepare(
    bytes: PdfData,
    password: Option<&str>,
    options: ViewOptions,
) -> Result<Prepared, LoadError> {
    let (doc, fields) = open_document(bytes, password, options)?;
    let dims = page_dims(&doc);
    let toc = crate::outline::outline(&doc);
    let links = crate::outline::page_links(&doc);
    Ok(Prepared {
        doc,
        dims,
        toc,
        links,
        fields,
    })
}

/// Each page's `(width, height)` in points — cheap to read (no rasterization), so a
/// viewer can lay out correctly-sized page slots before any page renders.
pub fn page_dims(doc: &Document) -> Vec<(f32, f32)> {
    doc.pages().iter().map(|p| p.render_dimensions()).collect()
}

/// Each page's visible box before `/Rotate`, to place annotation geometry
/// on the page as drawn ([`PageFrame::norm_rect`]).
pub fn page_frames(doc: &Document) -> Vec<PageFrame> {
    doc.pages().iter().map(PageFrame::of).collect()
}

/// How rasterized pages are painted: the original paper, or *themed* — paper and
/// ink remapped to a dark palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageTone {
    #[default]
    Original,
    /// White maps to `paper`, black to `ink`; greys interpolate by luma and
    /// coloured pixels keep their hue (Zathura `recolor` + `keephue` model).
    Themed { paper: [u8; 3], ink: [u8; 3] },
}

impl PageTone {
    pub fn themed(paper: Hsla, ink: Hsla) -> Self {
        let rgb = |c: Hsla| {
            let c = gpui::Rgba::from(c);
            [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        };
        Self::Themed {
            paper: rgb(paper),
            ink: rgb(ink),
        }
    }
}

/// Themed remap: luma `y` blends ink (y = 0) to paper (y = 255) and each pixel keeps
/// its chroma offset from its own luma, so greys land exactly on the blend and
/// coloured ink keeps its hue. Pure integer arithmetic with no table lookups, so the
/// composite loop stays vectorizable.
struct ToneMap {
    ink: [i32; 3],
    /// `paper - ink` per channel.
    span: [i32; 3],
}

impl ToneMap {
    fn new(paper: [u8; 3], ink: [u8; 3]) -> Self {
        let ink = ink.map(i32::from);
        Self {
            ink,
            span: [0, 1, 2].map(|c| i32::from(paper[c]) - ink[c]),
        }
    }

    #[inline(always)]
    fn apply(&self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        // BT.601 luma in 8.8 fixed point; weights sum to 256 so a grey maps to itself.
        let y = (77 * i32::from(r) + 150 * i32::from(g) + 29 * i32::from(b)) >> 8;
        // `span * y / 255`, rounded: × 257 / 65536 is exact at y = 0 and y = 255.
        let tone = |c: usize, v: u8| {
            let base = self.ink[c] + ((self.span[c] * y * 257 + 32768) >> 16);
            (base + i32::from(v) - y).clamp(0, 255) as u8
        };
        [tone(0, r), tone(1, g), tone(2, b)]
    }
}

/// Composite premultiplied RGBA `src` over white into BGRA `out` (gpui's
/// RenderImage is BGRA), passing each opaque colour through `tone`. Generic so the
/// original-paper path compiles to the plain composite loop.
#[inline(always)]
fn composite(src: &[u8], out: &mut [u8], tone: impl Fn([u8; 3]) -> [u8; 3]) {
    for (out, p) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<4>().0)
    {
        // out = src + 255-a; src ≤ a so no overflow.
        let add = 255 - p[3];
        let [r, g, b] = tone([
            p[0].saturating_add(add),
            p[1].saturating_add(add),
            p[2].saturating_add(add),
        ]);
        *out = [b, g, r, 255];
    }
}

/// A page (0-based) rasterized at `scale` as 8-bit luminance composited onto
/// white: `(width, height, pixels)`, row-major. For comparing renders (the
/// DOCX fidelity check), not for display.
pub fn page_luma(doc: &Document, idx: usize, scale: f32) -> Result<(u32, u32, Vec<u8>), String> {
    let pixmap = hayro::render_pdf(
        doc,
        scale,
        InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        Some(idx..=idx),
    )
    .and_then(|pages| pages.into_iter().next())
    .ok_or_else(|| format!("render page {idx}"))?;
    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let luma = pixmap
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            // Premultiplied: white shows through what alpha leaves.
            let white = 255 - u32::from(p[3]);
            let [r, g, b] = [p[0], p[1], p[2]].map(|c| u32::from(c) + white);
            ((r * 299 + g * 587 + b * 114) / 1000).min(255) as u8
        })
        .collect();
    Ok((w, h, luma))
}

/// Rasterize a single page (0-based) of an already-parsed [`Document`] at `scale`
/// (PDF point-size × this) to a BGRA `RenderImage` composited onto white, then
/// painted in `tone`. Higher scale = sharper but more memory; [`PdfView`] picks
/// `scale` from the display's pixel ratio, zoom, and quality so pages are crisp
/// without wasting memory.
pub fn render_page(
    doc: &Document,
    idx: usize,
    scale: f32,
    tone: PageTone,
) -> Result<Arc<RenderImage>, String> {
    let pixmaps = hayro::render_pdf(
        doc,
        scale,
        InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        Some(idx..=idx),
    )
    .ok_or_else(|| format!("render page {idx}"))?;
    let pixmap = pixmaps
        .into_iter()
        .next()
        .ok_or_else(|| format!("no page {idx}"))?;

    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let src = pixmap.data_as_u8_slice(); // premultiplied RGBA8, row-major
    let mut bgra = vec![0u8; src.len()];
    match tone {
        PageTone::Original => composite(src, &mut bgra, |c| c),
        PageTone::Themed { paper, ink } => {
            let map = ToneMap::new(paper, ink);
            composite(src, &mut bgra, |c| map.apply(c));
        }
    }
    let buf = RgbaImage::from_raw(w, h, bgra).ok_or_else(|| "bad pixel buffer".to_string())?;
    Ok(Arc::new(RenderImage::new(vec![Frame::new(buf)])))
}

/// True if a link/image `src` points at a PDF (by extension, case-insensitive).
pub fn is_pdf(src: &str) -> bool {
    let src = src.trim_end();
    // A URL query (`report.pdf?v=2`) doesn't change what the file is; `#`
    // stays — it's the page-jump anchor (`file.pdf#p3`), stripped by callers.
    let path = src.split('?').next().unwrap_or(src);
    path.to_lowercase().ends_with(".pdf")
}

// ─────────────────────────────── Viewport virtualization ───────────────────────────────

/// Base on-screen page width (points) at zoom 1.0; pages keep their aspect ratio.
pub const PAGE_WIDTH: f32 = 820.0;
/// Vertical gap between page slots (matches the column `gap`).
const PAGE_GAP: f32 = 10.0;
/// Top/bottom padding of the page column (matches the column `py`).
const PAGE_PAD_Y: f32 = 16.0;
/// Width of the custom vertical scrollbar gutter (px). The thumb floats over the
/// right edge of the viewport (overlay-style), so it doesn't shift the page column.
const SCROLLBAR_W: f32 = 12.0;
/// Extra pages to keep rasterized above and below the visible range. A single-page
/// margin keeps the first visible page responsive on long documents while still
/// covering the usual one-page scroll gesture. Raster work is also capped below.
const MARGIN: usize = 1;
/// Keep raster work bounded so page rendering cannot starve editor input and
/// scrolling on a document with many pages.
const MAX_ACTIVE_RENDERS: usize = 2;

/// A page's on-screen height for a given column width, preserving aspect ratio.
fn display_height((w, h): (f32, f32), page_width: f32) -> f32 {
    if w > 0.0 {
        page_width * (h / w)
    } else {
        page_width
    }
}

/// The inclusive page-index range `(start, end)` to keep rasterized for the given
/// scroll position: the pages intersecting the viewport, padded by [`MARGIN`]. Pure
/// (mirrors [`PdfView`]'s slot layout) so it's unit-testable. `page_width` is the
/// on-screen column width (base × zoom); `scroll_y` is how far the content is
/// scrolled down (px ≥ 0); `viewport_h` is the visible height (px).
pub(crate) fn keep_window(
    dims: &[(f32, f32)],
    page_width: f32,
    scroll_y: f32,
    viewport_h: f32,
) -> (usize, usize) {
    if dims.is_empty() {
        return (0, 0);
    }
    // Before the first paint the viewport height is unknown (0); assume a page or so
    // high so the first pages still render.
    let vh = if viewport_h > 1.0 { viewport_h } else { 900.0 };
    let top = scroll_y.max(0.0);
    let bottom = top + vh;

    let mut y = PAGE_PAD_Y;
    let mut first: Option<usize> = None;
    let mut last = 0usize;
    for (i, dim) in dims.iter().enumerate() {
        let page_top = y;
        let page_bottom = y + display_height(*dim, page_width);
        if page_bottom > top && page_top < bottom {
            first.get_or_insert(i);
            last = i;
        }
        y = page_bottom + PAGE_GAP;
    }
    let first = first.unwrap_or(0);
    let start = first.saturating_sub(MARGIN);
    let end = (last + MARGIN).min(dims.len() - 1);
    (start, end)
}

/// The index of the topmost page intersecting the line `scroll_y` px down the
/// column. Pure; mirrors the slot layout.
fn current_page(dims: &[(f32, f32)], page_width: f32, scroll_y: f32) -> usize {
    let top = scroll_y.max(0.0);
    let mut y = PAGE_PAD_Y;
    for (i, dim) in dims.iter().enumerate() {
        let page_bottom = y + display_height(*dim, page_width);
        if page_bottom > top {
            return i;
        }
        y = page_bottom + PAGE_GAP;
    }
    dims.len().saturating_sub(1)
}

/// The y offset (px) of page `index`'s top in the laid-out column. Pure.
fn page_top_y(dims: &[(f32, f32)], page_width: f32, index: usize) -> f32 {
    let mut y = PAGE_PAD_Y;
    for dim in dims.iter().take(index) {
        y += display_height(*dim, page_width) + PAGE_GAP;
    }
    y
}

/// The rasterization scale for one page: enough pixels to fill its on-screen size at
/// the display's pixel ratio × the host's quality multiplier, clamped so high
/// zoom/DPI can't mint runaway bitmaps. Pure. `page_width` is the on-screen column
/// width (base × zoom); `page_pt_width` is the page's width in PDF points.
fn render_scale(page_width: f32, scale_factor: f32, quality: f32, page_pt_width: f32) -> f32 {
    if page_pt_width > 0.0 {
        (page_width * scale_factor * quality / page_pt_width).clamp(0.5, MAX_RENDER_SCALE)
    } else {
        1.5
    }
}

// ─────────────────────────────── Component: PdfView ───────────────────────────────

/// The render tone for the effective themed colors (`None` = original paper).
fn page_tone(themed: Option<&ThemedPages>) -> PageTone {
    themed.map_or(PageTone::Original, |t| PageTone::themed(t.paper, t.ink))
}

gpui::actions!(
    pdf_view,
    [
        /// Next item in the toolbar's More menu (Tab, ↓).
        MenuNext,
        /// Previous item in the More menu (⇧Tab, ↑).
        MenuPrevious,
        /// Close the More menu and return to its button (Esc).
        MenuClose,
        /// Next page (Page Down).
        NextPage,
        /// Previous page (Page Up).
        PreviousPage,
        /// First page (Home).
        FirstPage,
        /// Last page (End).
        LastPage,
        /// Type a page number to jump to (⌘⌥G, Ctrl+Alt+G).
        GoToPage,
        /// Copy the selected text (⌘C, Ctrl+C).
        Copy,
        /// Select the whole document's text (⌘A, Ctrl+A).
        SelectAll
    ]
);

/// Keys for the toolbar's More menu (Tab and the arrows stay inside it and
/// Esc closes it) and for paging through the document. Call once at
/// startup; the menu's context is deeper than a host's own Tab bindings, so
/// these win while it has focus.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(key_bindings(cfg!(target_os = "macos")));
}

/// The view's key bindings on macOS (`mac`) or Windows and Linux, for a host
/// that registers them itself.
pub fn key_bindings(mac: bool) -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new("tab", MenuNext, Some("PdfMenu")),
        gpui::KeyBinding::new("down", MenuNext, Some("PdfMenu")),
        gpui::KeyBinding::new("shift-tab", MenuPrevious, Some("PdfMenu")),
        gpui::KeyBinding::new("up", MenuPrevious, Some("PdfMenu")),
        gpui::KeyBinding::new("escape", MenuClose, Some("PdfMenu")),
        gpui::KeyBinding::new("pagedown", NextPage, Some("PdfView")),
        gpui::KeyBinding::new("pageup", PreviousPage, Some("PdfView")),
        gpui::KeyBinding::new("home", FirstPage, Some("PdfView")),
        gpui::KeyBinding::new("end", LastPage, Some("PdfView")),
        gpui::KeyBinding::new(
            if mac { "cmd-alt-g" } else { "ctrl-alt-g" },
            GoToPage,
            Some("PdfView"),
        ),
        gpui::KeyBinding::new(if mac { "cmd-c" } else { "ctrl-c" }, Copy, Some("PdfView")),
        gpui::KeyBinding::new(
            if mac { "cmd-a" } else { "ctrl-a" },
            SelectAll,
            Some("PdfView"),
        ),
    ]
}

/// Toolbar tools in drawn order. At narrow widths the ones that do not fit
/// move into the More menu, so the toolbar keeps one row.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Tool {
    Outline,
    Prev,
    Page,
    Next,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    FitWidth,
    FitPage,
    Tone,
    Find,
    /// The More button itself (measured like a tool, never in the menu).
    More,
}

impl Tool {
    const ORDER: [Tool; 11] = [
        Tool::Outline,
        Tool::Prev,
        Tool::Page,
        Tool::Next,
        Tool::ZoomOut,
        Tool::ZoomReset,
        Tool::ZoomIn,
        Tool::FitWidth,
        Tool::FitPage,
        Tool::Tone,
        Tool::Find,
    ];
    /// The row holds page, zoom and find; these live in the More menu at
    /// any width.
    const MENU: [Tool; 4] = [Tool::Outline, Tool::FitWidth, Tool::FitPage, Tool::Tone];
    /// Kept in the row first: where you are, find, zoom, then paging, which
    /// scrolling does too. A group stays whole: − and + without the
    /// percentage, or one arrow alone, read as broken.
    const PRIORITY: [&[Tool]; 4] = [
        &[Tool::Page],
        &[Tool::Find],
        &[Tool::ZoomOut, Tool::ZoomReset, Tool::ZoomIn],
        &[Tool::Prev, Tool::Next],
    ];

    /// A width to plan with before the tool has been drawn once.
    fn default_width(self) -> f32 {
        match self {
            Tool::Page => 56.,
            Tool::ZoomReset => 44.,
            Tool::Find => 30.,
            _ => 24.,
        }
    }

    fn menu_id(self) -> &'static str {
        match self {
            Tool::Outline => "pdf-more-outline",
            Tool::Prev => "pdf-more-prev",
            Tool::Page => "pdf-more-page",
            Tool::Next => "pdf-more-next",
            Tool::ZoomOut => "pdf-more-zoom-out",
            Tool::ZoomReset => "pdf-more-zoom-reset",
            Tool::ZoomIn => "pdf-more-zoom-in",
            Tool::FitWidth => "pdf-more-fit-width",
            Tool::FitPage => "pdf-more-fit-page",
            Tool::Tone => "pdf-more-page-tone",
            Tool::Find => "pdf-more-find",
            Tool::More => "pdf-more",
        }
    }
}

/// Toolbar spacing, shared by the layout and its width plan.
const TOOL_GAP: f32 = 4.;
const TOOLBAR_PAD_X: f32 = 8.;
/// The one bar over the pages: title, tools and close.
const BAR_HEIGHT: f32 = 38.;

/// What is at the top of the view: the end of the document, or a page and
/// how far into it, at zoom 1; before its top, in points.
#[derive(Clone, Copy)]
struct Place {
    at_end: bool,
    page: usize,
    into: f32,
}

/// Automatic zoom-to-fit modes — see [`PdfView::fit_width`] / [`PdfView::fit_page`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitMode {
    /// The page column fills the viewport width.
    Width,
    /// The whole current page fits inside the viewport.
    Page,
}

/// Smallest / largest zoom the viewer allows.
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 3.0;
/// The smallest zoom a fit mode may choose, so Fit width fits the page in a
/// narrow pane; manual zoom stops at [`MIN_ZOOM`] (or the fitted zoom, if lower).
const FIT_MIN_ZOOM: f32 = 0.1;
/// Multiplicative step for one zoom-in / zoom-out.
const ZOOM_STEP: f32 = 1.25;
/// Smallest / largest render-quality multiplier the viewer honors.
const MIN_QUALITY: f32 = 0.25;
const MAX_QUALITY: f32 = 3.0;
/// Cap on the rasterization scale, so high zoom on a Retina display can't mint
/// enormous page bitmaps. Above this, pages soften slightly instead of ballooning.
const MAX_RENDER_SCALE: f32 = 4.0;

/// A page's render state. The bitmap is kept while a re-render (zoom / quality
/// change) is in flight, so the page never blanks — gpui rescales the old bitmap
/// until the crisp one lands.
#[derive(Default, Clone)]
struct Slot {
    /// Last rasterized bitmap (may be a stale scale during a re-render); shown scaled
    /// meanwhile. `None` when never rendered or evicted.
    image: Option<Arc<RenderImage>>,
    /// Generation `image` was rendered at; if it differs from the view's generation,
    /// the bitmap is stale and the page is re-rendered (while still shown).
    image_gen: u64,
    /// A background rasterization is in flight (don't spawn another).
    loading: Option<u64>,
}

/// Colors for the [`PdfView`] chrome. Map your theme onto this; [`PdfStyle::default`]
/// is a neutral dark palette.
#[derive(Clone, Copy)]
pub struct PdfStyle {
    /// Viewer background.
    pub bg: Hsla,
    /// Page-slot border and the header divider.
    pub border: Hsla,
    /// Background of an unrendered page slot (placeholder) and control hover.
    pub placeholder_bg: Hsla,
    /// "Page N" / "Loading…" placeholder text.
    pub placeholder_fg: Hsla,
    /// Header filename and control text.
    pub header_fg: Hsla,
    /// Header "· N pages" / page counter text.
    pub header_muted: Hsla,
    /// Keyboard focus outline, independent of hover and toggle fills.
    pub focus_accent: Hsla,
    /// Overlays drawn over original (white) paper.
    pub overlays: PageOverlays,
    /// Dark page colors. `Some` paints pages themed by default and shows a header
    /// toggle back to the original paper; `None` always shows the original paper.
    pub themed_pages: Option<ThemedPages>,
    /// The toolbar's, find bar's and menus' text size, from the host's
    /// interface size; the pages keep their own zoom.
    pub chrome_text: f32,
}

impl Default for PdfStyle {
    fn default() -> Self {
        Self {
            bg: hsla(0.0, 0.0, 0.12, 1.0),
            border: hsla(0.0, 0.0, 1.0, 0.10),
            placeholder_bg: hsla(0.0, 0.0, 1.0, 0.04),
            placeholder_fg: hsla(0.0, 0.0, 1.0, 0.40),
            header_fg: hsla(0.0, 0.0, 1.0, 0.70),
            header_muted: hsla(0.0, 0.0, 1.0, 0.40),
            focus_accent: hsla(0.43, 0.28, 0.62, 1.),
            overlays: PageOverlays::default(),
            themed_pages: None,
            chrome_text: 12.,
        }
    }
}

/// Colors of the interactive layers over a page: find matches and link / form
/// hover. Tuned per paper tone, since faint fills vanish on dark pages.
#[derive(Clone, Copy, PartialEq)]
pub struct PageOverlays {
    pub search: Hsla,
    pub search_current: Hsla,
    pub search_border: Hsla,
    pub link_hover: Hsla,
    pub field_hover: Hsla,
}

/// Defaults tuned for white paper.
impl Default for PageOverlays {
    fn default() -> Self {
        Self {
            search: hsla(0.09, 0.95, 0.5, 0.3),
            search_current: hsla(0.09, 0.95, 0.5, 0.55),
            search_border: hsla(0.09, 0.95, 0.4, 0.95),
            link_hover: hsla(0.58, 0.9, 0.55, 0.12),
            field_hover: hsla(0.25, 0.8, 0.5, 0.12),
        }
    }
}

/// Themed page colors: what white `paper` and black `ink` become (see
/// [`PageTone::Themed`]), and the overlays tuned for that paper.
#[derive(Clone, Copy, PartialEq)]
pub struct ThemedPages {
    pub paper: Hsla,
    pub ink: Hsla,
    pub overlays: PageOverlays,
}

/// A passage the host marks on a page: a tint behind its lines, with an
/// underline under them when `underline` is set; a zero-width rectangle
/// marks a point. A click on it emits [`PdfEvent::MarkClicked`] with its
/// `key`; links drawn over it keep their clicks.
#[derive(Clone, Debug, PartialEq)]
pub struct PageMark {
    pub page: usize,
    /// One rectangle per line, normalized to the page like search matches.
    pub rects: Vec<NormRect>,
    pub fill: Hsla,
    pub underline: Option<Hsla>,
    pub key: usize,
}

/// Supplies the host's [`PageMark`]s at paint time, for themed paper (`true`)
/// or the original paper, so their tints follow the page tone.
pub type MarksFn = Rc<dyn Fn(bool, &App) -> Vec<PageMark>>;

/// What a host control does when clicked.
pub type ActionFn = Rc<dyn Fn(&mut Window, &mut App)>;

/// A host's on/off control in the source-name row, before the close button.
#[derive(Clone)]
pub struct HeaderToggle {
    pub id: &'static str,
    pub label: SharedString,
    /// The accessible name and tooltip.
    pub description: SharedString,
    pub on: bool,
    pub action: ActionFn,
}

/// A host view laid over the page column that scrolls with it, and the
/// width it reserves to the right of the pages (a rail of cards). The view
/// fills the pages' width plus that rail, from the first page's top to the
/// last page's bottom, and reads where the pages are from
/// [`PdfView::layout`]. Only its own controls take the mouse.
#[derive(Clone)]
pub struct PageOverlay {
    pub view: AnyView,
    /// The width reserved beside the pages in a viewport this wide; 0
    /// reserves none, and the view draws over the pages alone.
    pub rail_width: Rc<dyn Fn(f32) -> f32>,
}

/// Where the pages sit in a [`PageOverlay`]'s coordinates, whose origin is
/// the first page's top-left corner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageLayout {
    pub page_width: f32,
    /// The width reserved beside the pages, right of `page_width`.
    pub rail_width: f32,
    /// Each page's top and height.
    pub pages: Vec<(f32, f32)>,
    /// The band the viewport shows: its top and height.
    pub visible: (f32, f32),
    /// The viewport's width, which decides the rail.
    pub viewport_width: f32,
}

/// Supplies the current [`PdfStyle`] at paint time. Because [`PdfView`] is a
/// persistent entity (not rebuilt by its parent each frame), it reads its colors
/// through this closure — returning fresh colors each call lets the viewer follow
/// live theme changes (and differ per window) without the host pushing updates.
pub type PdfStyleFn = Rc<dyn Fn() -> PdfStyle>;

/// Supplies the current render-quality multiplier at paint time (1.0 = native DPI;
/// < 1 is faster and softer, > 1 supersamples). Read like [`PdfStyleFn`], so a host
/// setting change (e.g. a Settings slider) re-renders all open viewers — in every
/// window — automatically. Clamped to a sane range internally.
pub type PdfQualityFn = Rc<dyn Fn() -> f32>;

/// Invoked from the source-name row's close control. Set via [`PdfView::set_on_close`].
pub type CloseFn = Rc<dyn Fn(&mut Window, &mut gpui::App)>;

/// Cache state for a page's extracted text layer.
enum TextSlot {
    Loading,
    Ready(Arc<PageText>),
    Failed,
}

/// One find-in-PDF match: the page it's on and one normalized rect per line it spans.
/// (`search` feature.)
struct SearchMatch {
    page: usize,
    rects: Vec<NormRect>,
}

/// A page-virtualized PDF viewer: a scrollable column of page slots, each sized from
/// the PDF's page dimensions up front (so the scrollbar is correct for the whole
/// document) but only rasterized while near the viewport. Pages scrolled away are
/// freed — CPU pixel buffer *and* GPU atlas texture — so memory is bounded by what's
/// on screen rather than the page count.
///
/// Built-in controls: a header with page navigation (‹ / ›, a click-to-edit page
/// counter you can type a number into) and zoom (−, a percentage that resets to
/// 100%, +); the keyboard shortcuts PageUp / PageDown / Home / End and ⌘=/⌘-/⌘0
/// (when the viewer is focused — click it first); DPI-aware rasterization scaled by
/// the host's [quality](PdfQualityFn) multiplier; and no blanking on zoom/quality
/// changes (the old bitmap is shown, rescaled, until the crisp one lands).
///
/// Emitted when the view's lock state changes — encrypted and locked (no password
/// or a wrong one), or opened — so a host rendering a password prompt around the
/// viewer knows to re-render. (Fired only on these transitions, not on every
/// redraw.)
pub enum PdfEvent {
    LockChanged,
    /// The file couldn't be read or parsed (see [`PdfView::load_error`]) —
    /// terminal for this view; the viewer shows the message in place of the
    /// loading placeholder. Also fired for encryption no password opens
    /// ([`PdfView::is_unsupported_encryption`]), so a password prompt knows
    /// to stand down.
    LoadFailed,
    /// A form-field widget was clicked (`forms` feature): the field's
    /// description and its current window-space bounds — everything a host
    /// needs to toggle a checkbox or seat a text input right over the widget,
    /// write through [`set_form_value`], persist, and call
    /// [`PdfView::replace_bytes`].
    FieldClicked {
        field: FormField,
        bounds: Bounds<Pixels>,
    },
    /// A [`PageMark`] was clicked: its key.
    MarkClicked(usize),
    /// Copy was asked for on a selection. Its text follows as
    /// [`PdfEvent::Copy`] once every page it covers is read: a host that
    /// wrote the clipboard since should drop that.
    CopyRequested,
    /// Copy on a selection: its text, for the host to put on the clipboard
    /// as it judges it. The viewer never writes the clipboard itself.
    Copy(SourceCopy),
}

/// The find bar's host-owned text input ([`PdfView::set_search_field`]).
struct SearchField {
    view: AnyView,
    focus: FocusHandle,
    _subscription: gpui::Subscription,
}

/// Construct with [`PdfView::new`] inside `cx.new`; it loads and measures the file
/// off-thread. Render the resulting `Entity<PdfView>` like any child view. Call
/// [`release`](PdfView::release) before dropping it (e.g. when its tab closes) to
/// free the atlas textures gpui won't free on plain drop.
pub struct PdfView {
    display_name: Option<String>,
    /// See [`PdfView::set_whole_view`].
    whole_view: bool,
    /// See [`PdfView::set_closable`].
    closable: bool,
    /// A standing remark about the source, shown as an info mark by its name.
    source_note: Option<SharedString>,
    #[cfg(test)]
    render_requests: usize,
    /// The file the view opened; `None` for bytes in memory.
    path: Option<PathBuf>,
    style: PdfStyleFn,
    quality: PdfQualityFn,
    loading_indicator: Option<Rc<dyn Fn(SharedString) -> gpui::AnyElement>>,
    ui_label: fn(&'static str) -> &'static str,
    /// The parsed PDF (shared with the background render tasks); `None` until the
    /// off-thread load finishes.
    pdf: Option<Arc<Document>>,
    /// The PDF is encrypted and the password was missing or wrong — the host
    /// asks for one instead of showing the viewer.
    locked: bool,
    /// The PDF is encrypted in a way no password opens (see
    /// [`LoadError::Unsupported`]); the load failed for that reason.
    unsupported_encryption: bool,
    /// A terminal read/parse failure — the viewer renders this message
    /// instead of sitting on "Loading PDF…" forever.
    load_error: Option<SharedString>,
    /// The failure was reading the file, so it can change; a parse failure
    /// cannot.
    load_error_retryable: bool,
    on_close: Option<CloseFn>,
    /// `(width, height)` in points per page — drives page-slot sizing.
    dims: Vec<(f32, f32)>,
    /// Per-page render state; only pages near the viewport hold a bitmap.
    pages: Vec<Slot>,
    active_renders: usize,
    released: bool,
    scroll: ScrollHandle,
    /// Active zoom-to-fit mode: re-fits on every viewport resize until a
    /// manual zoom clears it.
    fit: Option<FitMode>,
    /// Viewport size the fit was last computed for (so a resize re-fits once).
    fit_viewport: (f32, f32),
    awaiting_fit_layout: bool,
    /// On-screen zoom factor (1.0 = base width). Affects layout and render scale.
    zoom: f32,
    /// The quality multiplier the pages were last rendered at; compared against the
    /// `quality` source each frame to detect a host setting change.
    last_quality: f32,
    /// The user chose the original paper over the style's themed pages. Kept per
    /// view across style changes, so it survives a host theme round trip.
    original_paper: bool,
    /// The tone pages were last rendered in; a change re-renders like a zoom.
    last_tone: PageTone,
    /// Bumped whenever the render scale or tone changes. Visible pages with
    /// an older `image_gen` re-render; in-flight renders from an older generation are
    /// discarded so a stale-scale bitmap never lands.
    generation: u64,
    /// Painted bitmaps awaiting a `drop_image` (which needs a `Window`); drained at
    /// the top of `ensure_window`. Used when a fresh bitmap replaces an old one.
    pending_drops: Vec<Arc<RenderImage>>,
    /// `Some` while the page-number field is being edited (the typed digits).
    page_input: Option<String>,
    /// The field's digits are selected: typing replaces them, as in any
    /// text field (⌘A selects them, not the document's text).
    page_selected: bool,
    focus: FocusHandle,
    /// The document outline (bookmarks), extracted once on load; empty if the PDF
    /// has none. Drives the optional table-of-contents panel.
    outline: Vec<OutlineItem>,
    /// Whether the table-of-contents panel is open.
    toc_open: bool,
    /// Last drawn width of each toolbar tool and of the toolbar, which decide
    /// what fits in its one row.
    tool_widths: Rc<std::cell::RefCell<std::collections::HashMap<Tool, f32>>>,
    toolbar_width: Rc<std::cell::Cell<f32>>,
    /// The More menu holding the tools that do not fit; it keeps focus while
    /// open (Tab, ↑/↓ inside; Esc back to More).
    more_open: bool,
    more_focus: FocusHandle,
    more_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
    menu_focus: std::collections::HashMap<Tool, FocusHandle>,
    /// The smallest zoom a manual step may reach: [`MIN_ZOOM`], or the last
    /// fitted or restored zoom if lower, so zooming out can undo a zoom in.
    zoom_floor: f32,
    /// The scroll the last zoom set, and the place it stands for.
    held: Option<(Pixels, Place)>,
    /// Per-page clickable link annotations (internal page jumps + external URIs),
    /// extracted once on load. Overlaid as transparent click targets on each page.
    links: Vec<Vec<PdfLink>>,
    /// Form-field widgets (`forms` feature), enumerated on load from the
    /// original bytes. Overlaid like `links`; a click emits
    /// [`PdfEvent::FieldClicked`].
    form_fields: Vec<FormField>,
    /// Per-page extracted text layer, built lazily for search.
    page_text: std::collections::HashMap<usize, TextSlot>,
    /// Whether the find-in-PDF bar is open. (`search` feature.)
    search_open: bool,
    /// The current search query (edited in the find bar).
    search_query: String,
    /// A host-owned text field for the query (see [`PdfView::set_search_field`]).
    search_field: Option<SearchField>,
    /// Matches across the document, in reading order (page, then top-to-bottom).
    matches: Vec<SearchMatch>,
    /// Index into `matches` of the focused match (the one ↑/↓/Enter cycle through).
    current_match: Option<usize>,
    /// The host's marks on the pages ([`PdfView::set_marks`]).
    marks: Option<MarksFn>,
    /// The host's toggles in the source-name row.
    header_toggles: Vec<HeaderToggle>,
    /// The host's view over the pages ([`PdfView::set_overlay`]).
    overlay: Option<PageOverlay>,
    /// The width the overlay reserved at the last render.
    rail_width: f32,
    /// How the document is drawn ([`PdfView::with_options`]).
    options: ViewOptions,
    /// The text selection (`selection`).
    select: selection::SelectState,
}

impl PdfView {
    /// Live focus colour for an embedded text input.
    pub fn focus_accent(&self) -> Rc<dyn Fn() -> Hsla> {
        let style = self.style.clone();
        Rc::new(move || style().focus_accent)
    }

    /// Create a viewer for `path`, kicking off the off-thread read + parse + measure.
    /// `style` supplies chrome colors and `quality` the DPI multiplier, both read at
    /// paint time (see [`PdfStyleFn`] / [`PdfQualityFn`]). Call inside
    /// `cx.new(|cx| PdfView::new(path, style, quality, cx))`.
    pub fn new(
        path: PathBuf,
        style: PdfStyleFn,
        quality: PdfQualityFn,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_options(path, style, quality, ViewOptions::default(), cx)
    }

    /// [`PdfView::new`] for any [`PdfSource`] (a path, or bytes in memory
    /// with an optional password), drawing the document under `options`.
    /// A source without a path has no name until
    /// [`set_display_name`](PdfView::set_display_name).
    pub fn with_options(
        source: impl Into<PdfSource>,
        style: PdfStyleFn,
        quality: PdfQualityFn,
        options: ViewOptions,
        cx: &mut Context<Self>,
    ) -> Self {
        let source = source.into();
        let path = match &source {
            PdfSource::Path(path) => Some(path.clone()),
            PdfSource::Bytes { .. } => None,
        };
        cx.spawn(async move |this, cx| {
            // Read the file (or take the bytes) off-thread, then parse + measure.
            // The password lives only in this task and drops when it ends.
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let (bytes, password) = match source {
                        PdfSource::Path(path) => {
                            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                            (PdfData::from(bytes), None)
                        }
                        PdfSource::Bytes { bytes, password } => (bytes, password),
                    };
                    let password = password.as_ref().map(|p| (**p).as_ref());
                    Ok::<_, String>(prepare(bytes, password, options))
                })
                .await;
            let prepared = match loaded {
                Ok(x) => x,
                Err(e) => {
                    log::error!("read pdf: {e}");
                    let _ = this.update(cx, |this, cx| {
                        this.fail_load(format!("Couldn’t read the file: {e}"), true, cx);
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| match prepared {
                Ok(p) => this.install_document(p, cx),
                // Encrypted, and the password was missing or wrong: the
                // host asks for one and opens a new view with it.
                Err(LoadError::Locked) => {
                    this.locked = true;
                    cx.emit(PdfEvent::LockChanged);
                    cx.notify();
                }
                Err(LoadError::Unsupported) => {
                    this.unsupported_encryption = true;
                    this.fail_load(
                        "This PDF is encrypted in a way that can’t be opened.".into(),
                        false,
                        cx,
                    );
                }
                Err(LoadError::Other(e)) => {
                    log::error!("parse pdf: {e}");
                    this.fail_load(format!("Couldn’t open the PDF: {e}"), false, cx);
                }
            });
        })
        .detach();

        let last_quality = quality().clamp(MIN_QUALITY, MAX_QUALITY);
        let last_tone = page_tone(style().themed_pages.as_ref());
        Self {
            #[cfg(test)]
            render_requests: 0,
            display_name: None,
            whole_view: false,
            closable: true,
            source_note: None,
            path,
            style,
            quality,
            loading_indicator: None,
            ui_label: std::convert::identity,
            pdf: None,
            locked: false,
            unsupported_encryption: false,
            load_error: None,
            load_error_retryable: false,
            on_close: None,
            dims: Vec::new(),
            pages: Vec::new(),
            active_renders: 0,
            released: false,
            scroll: ScrollHandle::new(),
            fit: None,
            fit_viewport: (0.0, 0.0),
            awaiting_fit_layout: false,
            zoom: 1.0,
            last_quality,
            original_paper: false,
            last_tone,
            generation: 0,
            pending_drops: Vec::new(),
            page_input: None,
            page_selected: false,
            focus: cx.focus_handle(),
            outline: Vec::new(),
            toc_open: false,
            tool_widths: Default::default(),
            // Unmeasured until the first frame draws the tools.
            toolbar_width: Rc::new(std::cell::Cell::new(-1.)),
            more_open: false,
            zoom_floor: MIN_ZOOM,
            held: None,
            more_focus: cx.focus_handle().tab_stop(true),
            more_bounds: Default::default(),
            menu_focus: Tool::ORDER
                .iter()
                .map(|tool| (*tool, cx.focus_handle()))
                .collect(),
            links: Vec::new(),
            form_fields: Vec::new(),
            page_text: std::collections::HashMap::new(),
            search_open: false,
            search_query: String::new(),
            search_field: None,
            matches: Vec::new(),
            current_match: None,
            marks: None,
            header_toggles: Vec::new(),
            overlay: None,
            rail_width: 0.0,
            options,
            select: Default::default(),
        }
    }

    /// How this view draws its document.
    pub fn options(&self) -> ViewOptions {
        self.options
    }

    /// Each page's visible box before `/Rotate` ([`page_frames`]); empty
    /// until the document loads.
    pub fn page_frames(&self) -> Vec<PageFrame> {
        self.pdf.as_deref().map(page_frames).unwrap_or_default()
    }

    /// Mark passages on the pages with what `marks` supplies at each paint;
    /// the host notifies this view when they change.
    pub fn set_marks(&mut self, marks: Option<MarksFn>, cx: &mut Context<Self>) {
        self.marks = marks;
        cx.notify();
    }

    /// The host's toggles in the source-name row, replacing those before.
    pub fn set_header_toggles(&mut self, toggles: Vec<HeaderToggle>, cx: &mut Context<Self>) {
        self.header_toggles = toggles;
        cx.notify();
    }

    /// The host's toggles, as the source-name row draws them.
    pub fn header_toggles(&self) -> &[HeaderToggle] {
        &self.header_toggles
    }

    /// Lay `overlay` over the page column, or take it away.
    pub fn set_overlay(&mut self, overlay: Option<PageOverlay>, cx: &mut Context<Self>) {
        self.overlay = overlay;
        self.update_rail(cx);
        cx.notify();
    }

    /// Where the pages are, in the overlay's coordinates.
    pub fn layout(&self) -> PageLayout {
        let page_width = self.page_width();
        let mut top = 0.0;
        let pages = self
            .dims
            .iter()
            .map(|dim| {
                let height = display_height(*dim, page_width);
                let page = (top, height);
                top += height + PAGE_GAP;
                page
            })
            .collect();
        let viewport = self.scroll.bounds().size;
        PageLayout {
            page_width,
            rail_width: self.rail_width,
            pages,
            visible: (
                f32::from(-self.scroll.offset().y) - PAGE_PAD_Y,
                f32::from(viewport.height),
            ),
            viewport_width: f32::from(viewport.width),
        }
    }

    /// Scroll so the band from `top` to `bottom` (overlay coordinates) is
    /// in view, a quarter down the viewport when it was not. A jump, never
    /// an animation, so it honours Reduce Motion.
    pub fn reveal(&mut self, top: f32, bottom: f32, cx: &mut Context<Self>) {
        let (shown, height) = self.layout().visible;
        if height > 1.0 && top >= shown && bottom <= shown + height {
            return;
        }
        let y = (top + PAGE_PAD_Y - height.max(0.0) / 4.0).max(0.0);
        self.scroll
            .set_offset(point(self.scroll.offset().x, px(-y)));
        cx.notify();
    }

    /// Recompute the overlay's rail for the viewport; a change re-fits.
    fn update_rail(&mut self, cx: &mut Context<Self>) {
        let viewport = f32::from(self.scroll.bounds().size.width);
        let rail = self
            .overlay
            .as_ref()
            .map_or(0.0, |overlay| (overlay.rail_width)(viewport).max(0.0));
        if (rail - self.rail_width).abs() > 0.5 {
            self.rail_width = rail;
            // Fit width now fits the page beside the rail.
            self.fit_viewport = (0.0, 0.0);
            self.apply_fit(cx);
        }
    }

    /// Store a freshly parsed document + its measurements and clear the lock.
    fn install_document(&mut self, prepared: Prepared, cx: &mut Context<Self>) {
        let n = prepared.dims.len();
        self.pdf = Some(prepared.doc);
        self.dims = prepared.dims;
        self.outline = prepared.toc;
        self.links = prepared.links;
        {
            self.form_fields = prepared.fields;
        }
        // Page slots: on the initial load, empty ones (the next render's
        // `ensure_window` rasterizes the visible window). On a replace_bytes
        // reload, KEEP the old bitmaps and bump the generation instead — the
        // stale page paints until its crisp replacement lands, the same
        // no-blanking swap zoom and quality changes use (blanking every slot
        // flashed the whole viewer black on each form-field write).
        self.generation = self.generation.wrapping_add(1);
        if self.pages.len() != n {
            for slot in std::mem::replace(&mut self.pages, vec![Slot::default(); n]) {
                if let Some(arc) = slot.image {
                    self.pending_drops.push(arc);
                }
            }
        }
        // Stale text layers would match search against the old bytes.
        self.page_text.clear();
        self.select = Default::default();
        self.locked = false;
        cx.emit(PdfEvent::LockChanged);
        cx.notify();
    }

    /// A field's window-space bounds right now, from its page-normalized rect
    /// — the inverse of `point_to_page`'s mapping (`bounds_for_item` is in the
    /// scroll element's unscrolled frame; y shifts by the scroll offset).
    /// `None` before the page has laid out. (`forms` feature.)
    fn field_screen_bounds(
        &self,
        page: usize,
        nrect: (f32, f32, f32, f32),
    ) -> Option<Bounds<Pixels>> {
        let cb = self.scroll.bounds_for_item(page)?;
        let (nx, ny, nw, nh) = nrect;
        let w = f32::from(cb.size.width);
        let h = f32::from(cb.size.height);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some(Bounds::new(
            point(
                cb.origin.x + self.scroll.offset().x + px(nx * w),
                cb.origin.y + self.scroll.offset().y + px(ny * h),
            ),
            gpui::size(px(nw * w), px(nh * h)),
        ))
    }

    /// Whether parsing and page preparation completed successfully. Hosts can
    /// keep an existing preview until a replacement reaches this state.
    pub fn is_loaded(&self) -> bool {
        self.pdf.is_some()
    }

    /// Whether the PDF is encrypted and its password was missing or wrong — the
    /// host should ask for one and open a new view from
    /// [`PdfSource::Bytes`] with it, rather than rendering this one.
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Whether the load failed because the PDF's encryption can't be
    /// opened by any password ([`LoadError::Unsupported`]).
    pub fn is_unsupported_encryption(&self) -> bool {
        self.unsupported_encryption
    }

    /// Record a terminal load failure (the message renders in the viewer) and
    /// tell the host.
    fn fail_load(&mut self, msg: String, retryable: bool, cx: &mut Context<Self>) {
        self.load_error = Some(msg.into());
        self.load_error_retryable = retryable;
        cx.emit(PdfEvent::LoadFailed);
        cx.notify();
    }

    /// The terminal read/parse failure shown in place of the viewer, if any.
    pub fn load_error(&self) -> Option<&SharedString> {
        self.load_error.as_ref()
    }

    /// Whether the load failed reading the file (a later attempt may
    /// succeed) rather than parsing it (it fails the same way every time).
    pub fn load_error_retryable(&self) -> bool {
        self.load_error_retryable
    }

    /// Supply live translations for the viewer's interface copy.
    pub fn set_ui_labels(&mut self, label: fn(&'static str) -> &'static str) {
        self.ui_label = label;
    }

    fn ui_label(&self, key: &'static str) -> &'static str {
        (self.ui_label)(key)
    }

    /// Customize active load feedback without changing parsing or page scheduling.
    /// Unscheduled page placeholders continue to show their page number.
    pub fn set_loading_indicator(&mut self, render: Rc<dyn Fn(SharedString) -> gpui::AnyElement>) {
        self.loading_indicator = Some(render);
    }

    /// Show a close (✕) control beside the source name that calls `f`, so the
    /// host can hide this viewer. Without one, the name row has no control.
    pub fn set_on_close(&mut self, f: CloseFn) {
        self.on_close = Some(f);
    }

    // ───────────────────────────── Find-in-PDF (search) ─────────────────────────────

    /// Edit the find query in `field`, a host-owned single-line text input, so
    /// typing goes through the platform text-input path (IME, dead keys,
    /// paste). `query` reads its text; the viewer observes it and searches on
    /// each change. Without a field the bar takes typed characters from key
    /// events, which suits only plain ASCII.
    pub fn set_search_field<T: Render>(
        &mut self,
        field: Entity<T>,
        focus: FocusHandle,
        query: impl Fn(&T) -> String + 'static,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.observe(&field, move |this, field, cx| {
            let query = query(field.read(cx));
            if query != this.search_query {
                this.search_query = query;
                if this.search_open {
                    this.on_search_query_changed(cx);
                }
                cx.notify();
            }
        });
        self.search_field = Some(SearchField {
            view: field.into(),
            focus,
            _subscription: subscription,
        });
    }

    /// The find bar's query.
    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    /// Focus the find field when the bar opens; return focus to the viewer
    /// when it closes while the field held it.
    fn focus_search_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.search_field else {
            return;
        };
        if self.search_open {
            window.focus(&field.focus, cx);
        } else if field.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    /// Toggle the find bar. On open, extract every page's text (off-thread, cached)
    /// and compute matches; on close, drop them. (`search` feature.)
    /// Whether the find bar is shown.
    pub fn search_is_open(&self) -> bool {
        self.search_open
    }

    pub fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = !self.search_open;
        self.focus_search_field(window, cx);
        if self.search_open {
            self.ensure_all_text(cx);
            self.recompute_matches(true, cx);
            if let Some(i) = self.current_match {
                self.goto_match(i, cx);
            }
        } else {
            self.matches.clear();
            self.current_match = None;
        }
        cx.notify();
    }

    /// Close the find bar and clear matches. (`search` feature.)
    pub(crate) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.focus_search_field(window, cx);
        self.matches.clear();
        self.current_match = None;
        cx.notify();
    }

    /// Re-run the search after the query changed: recompute matches and jump to the
    /// first one. (`search` feature.)
    fn on_search_query_changed(&mut self, cx: &mut Context<Self>) {
        self.ensure_all_text(cx);
        self.recompute_matches(true, cx);
        if let Some(i) = self.current_match {
            self.goto_match(i, cx);
        }
    }

    /// Kick off text extraction for every page (idempotent, cached), so a search sees
    /// pages that were never scrolled into view. (`search` feature.)
    fn ensure_all_text(&mut self, cx: &mut Context<Self>) {
        for p in 0..self.dims.len() {
            self.ensure_page_text(p, cx);
        }
    }

    /// Rebuild the match list from every page whose text is ready. With
    /// `reset_current`, focus the first match; otherwise keep the focused match (by
    /// page + position) across the rebuild, so a mid-sweep refresh doesn't jump. (`search`.)
    fn recompute_matches(&mut self, reset_current: bool, cx: &mut Context<Self>) {
        let prev = if reset_current {
            None
        } else {
            self.current_match
                .and_then(|i| self.matches.get(i))
                .map(|m| (m.page, m.rects.first().map(|r| r.y).unwrap_or(0.0)))
        };
        self.matches.clear();
        let q = self.search_query.trim().to_string();
        if !q.is_empty() {
            for page in 0..self.dims.len() {
                if let Some(TextSlot::Ready(pt)) = self.page_text.get(&page) {
                    for rects in pt.find_matches(&q) {
                        if !rects.is_empty() {
                            self.matches.push(SearchMatch { page, rects });
                        }
                    }
                }
            }
        }
        self.current_match = if self.matches.is_empty() {
            None
        } else if let Some((pg, y)) = prev {
            self.matches
                .iter()
                .enumerate()
                .filter(|(_, m)| m.page == pg)
                .min_by(|(_, a), (_, b)| {
                    let da = (a.rects.first().map(|r| r.y).unwrap_or(0.0) - y).abs();
                    let db = (b.rects.first().map(|r| r.y).unwrap_or(0.0) - y).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
                .or(Some(0))
        } else {
            // Fresh query: start from the page the user is on, not the document top.
            self.match_from_viewport()
        };
        cx.notify();
    }

    /// The index of the first match at or below the current viewport top, so opening
    /// the find bar (or editing the query) starts from the page being read rather than
    /// the start of the document. Wraps to the first match if none are below. Matches
    /// are in reading order, so the first one past the fold is just `position`. (`search`.)
    fn match_from_viewport(&self) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        let pw = self.page_width();
        let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
        let idx = self.matches.iter().position(|m| {
            let ry = m.rects.first().map(|r| r.y).unwrap_or(0.0);
            page_top_y(&self.dims, pw, m.page) + ry * display_height(self.dims[m.page], pw)
                >= scroll_y
        });
        Some(idx.unwrap_or(0))
    }

    /// Focus the next match (wrapping) and scroll to it. (`search` feature.)
    pub(crate) fn next_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let i = self.current_match.map_or(0, |c| (c + 1) % n);
        self.current_match = Some(i);
        self.goto_match(i, cx);
    }

    /// Focus the previous match (wrapping) and scroll to it. (`search` feature.)
    pub(crate) fn prev_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let i = self.current_match.map_or(0, |c| (c + n - 1) % n);
        self.current_match = Some(i);
        self.goto_match(i, cx);
    }

    /// Bring match `idx` into view — but only scroll if it isn't already comfortably
    /// visible, so starting a search on the page you're reading doesn't yank it around.
    /// When it does scroll, the match lands a little below the viewport top. (`search`.)
    fn goto_match(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.dims.is_empty() {
            return;
        }
        let Some(m) = self.matches.get(idx) else {
            return;
        };
        let page = m.page.min(self.dims.len() - 1);
        let ry = m.rects.first().map(|r| r.y).unwrap_or(0.0);
        let rh = m.rects.first().map(|r| r.h).unwrap_or(0.0);
        let pw = self.page_width();
        let disp_h = display_height(self.dims[page], pw);
        let top = page_top_y(&self.dims, pw, page) + ry * disp_h;
        let bottom = top + rh * disp_h;
        let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
        let viewport_h = f32::from(self.scroll.bounds().size.height).max(1.0);
        if top < scroll_y + 8.0 || bottom > scroll_y + viewport_h - 8.0 {
            let y = (top - 80.0).max(0.0);
            self.scroll
                .set_offset(point(self.scroll.offset().x, px(-y)));
        }
        cx.notify();
    }

    /// Extract `page`'s text layer off-thread (cached), so search can match it
    /// on the next frame.
    fn ensure_page_text(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.page_text.contains_key(&page) {
            return;
        }
        let Some(pdf) = self.pdf.clone() else {
            return;
        };
        self.page_text.insert(page, TextSlot::Loading);
        cx.spawn(async move |this, cx| {
            let extracted = cx
                .background_executor()
                .spawn(async move { extract_page_text(&pdf, page) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.page_text.insert(
                    page,
                    match extracted {
                        Some(pt) => TextSlot::Ready(Arc::new(pt)),
                        None => TextSlot::Failed,
                    },
                );
                cx.notify();
                // If a search is running and this was the last page to extract, fold in
                // its matches (keeping the focused one). Doing it once at the end keeps
                // the whole-document sweep from re-searching on every page.
                this.finish_copy(cx);
                if this.search_open
                    && !this.search_query.trim().is_empty()
                    && !this
                        .page_text
                        .values()
                        .any(|s| matches!(s, TextSlot::Loading))
                {
                    this.recompute_matches(false, cx);
                }
            });
        })
        .detach();
    }

    /// Free every rasterized page — CPU pixel buffer (by dropping the `Arc`s) *and*
    /// the GPU atlas texture. gpui caches one atlas texture per `RenderImage` on
    /// paint and only frees it via `drop_image`; a raw `ImageSource::Render` is never
    /// auto-evicted, so call this before dropping the view or the textures leak.
    pub fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.released = true;
        self.generation = self.generation.wrapping_add(1);
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
        for slot in std::mem::take(&mut self.pages) {
            if let Some(arc) = slot.image {
                cx.drop_image(arc, Some(window));
            }
        }
    }

    /// Current reading position for a host's lightweight session restoration.
    pub fn reading_position(&self) -> (usize, f32) {
        (self.current_page_index(), self.zoom)
    }

    /// Current automatic sizing policy, or `None` for manual zoom.
    /// Whether the user switched themed pages back to the original paper.
    pub fn shows_original_paper(&self) -> bool {
        self.original_paper
    }

    /// Show the original paper instead of the style's themed pages (or go back).
    /// Re-renders visible pages on the next frame; old bitmaps stay until replaced.
    pub fn set_original_paper(&mut self, original: bool, cx: &mut Context<Self>) {
        if self.original_paper != original {
            self.original_paper = original;
            cx.notify();
        }
    }

    /// The themed colors in effect: the style's, unless overridden to original paper.
    fn themed_pages(&self, style: &PdfStyle) -> Option<ThemedPages> {
        style.themed_pages.filter(|_| !self.original_paper)
    }

    pub fn fit_mode(&self) -> Option<FitMode> {
        self.fit
    }

    /// Set the zoom factor (clamped), keeping the current page in view. Visible pages
    /// re-render crisp at the new scale; their current bitmaps stay on screen
    /// (rescaled) until the fresh ones land, so nothing blanks. Takes any zoom
    /// a fit could reach, so a restored position keeps its zoom.
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.fit = None;
        self.apply_zoom(zoom, FIT_MIN_ZOOM, cx);
        self.zoom_floor = MIN_ZOOM.min(self.zoom);
    }

    /// A manual zoom (buttons, ⌘±/⌘0): takes over from any active fit mode.
    /// Below 50% only a fit or a restore goes; zooming out stops there.
    fn step_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.fit = None;
        self.apply_zoom(zoom, self.zoom_floor, cx);
    }

    fn apply_zoom(&mut self, zoom: f32, min: f32, cx: &mut Context<Self>) {
        let z = zoom.clamp(min, MAX_ZOOM);
        if (z - self.zoom).abs() < 0.001 {
            return;
        }
        // What is at the top of the view stays there, or the end of the
        // document at its end. Pages scale with the zoom; the gaps don't.
        let (y, end) = (-self.scroll.offset().y, self.scroll.max_offset().y);
        self.check_held();
        let place = self.held.map(|(_, place)| place).unwrap_or_else(|| {
            let page = self.current_page_index();
            let into = f32::from(y) - page_top_y(&self.dims, self.page_width(), page);
            Place {
                at_end: end > px(0.) && y >= end - px(1.),
                page,
                into: if into > 0. { into / self.zoom } else { into },
            }
        });
        self.zoom = z;
        self.generation = self.generation.wrapping_add(1);
        if !self.dims.is_empty() {
            let width = self.page_width();
            let Place { at_end, page, into } = place;
            let y = match (at_end, page) {
                (true, _) => {
                    let height =
                        page_top_y(&self.dims, width, self.dims.len()) - PAGE_GAP + PAGE_PAD_Y;
                    (height - f32::from(self.scroll.bounds().size.height)).max(0.)
                }
                (_, 0) if into <= 0. => 0.,
                _ if into > 0. => page_top_y(&self.dims, width, page) + into * z,
                _ => page_top_y(&self.dims, width, page) + into,
            };
            self.scroll
                .set_offset(point(self.scroll.offset().x, px(-y)));
            self.held = Some((px(y), place));
        }
        cx.notify();
    }

    /// The last zoom's place holds while the view is where it put it, or as
    /// near as a short document goes; once the reader moves, it is gone.
    fn check_held(&mut self) {
        let (y, end) = (-self.scroll.offset().y, self.scroll.max_offset().y);
        self.held = self
            .held
            .filter(|(set, _)| y == *set || (*set > end && y >= end - px(1.)));
    }

    /// Fit the page column to the viewport width. Sticky: re-fits as the
    /// viewer resizes, until a manual zoom (buttons, ⌘±/⌘0, [`set_zoom`])
    /// takes over. Toggles off if already active.
    ///
    /// [`set_zoom`]: Self::set_zoom
    pub fn fit_width(&mut self, cx: &mut Context<Self>) {
        self.toggle_fit(FitMode::Width, cx);
    }

    /// Fit the whole current page inside the viewport (both axes). Sticky
    /// like [`fit_width`](Self::fit_width); toggles off if already active.
    pub fn fit_page(&mut self, cx: &mut Context<Self>) {
        self.toggle_fit(FitMode::Page, cx);
    }

    fn toggle_fit(&mut self, mode: FitMode, cx: &mut Context<Self>) {
        self.fit = if self.fit == Some(mode) {
            None
        } else {
            Some(mode)
        };
        let page = self.current_page_index();
        self.apply_fit(cx);
        // Asked for the whole page, so show it from its top.
        if self.fit == Some(FitMode::Page) {
            self.go_to_page(page, cx);
        }
        cx.notify();
    }

    /// Compute + apply the zoom for the active fit mode against the current
    /// viewport. No-op before first layout (render re-applies once bounds are
    /// known) or with no fit active.
    fn apply_fit(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.fit else {
            return;
        };
        let vp = self.scroll.bounds().size;
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        if vw <= 1.0 || vh <= 1.0 {
            return;
        }
        self.fit_viewport = (vw, vh);
        // Chrome around the page column: the overlay scrollbar plus the page
        // slots' 1px borders and a hair of breathing room.
        let avail_w = (vw - SCROLLBAR_W - 6.0 - self.rail_width).max(50.0);
        let zoom = match mode {
            FitMode::Width => avail_w / PAGE_WIDTH,
            FitMode::Page => {
                let (pw, ph) = self
                    .dims
                    .get(self.current_page_index())
                    .copied()
                    .filter(|(w, h)| *w > 0.0 && *h > 0.0)
                    .unwrap_or((612.0, 792.0));
                let avail_h = (vh - 2.0 * PAGE_PAD_Y).max(50.0);
                (avail_h / (PAGE_WIDTH * (ph / pw))).min(avail_w / PAGE_WIDTH)
            }
        };
        self.apply_zoom(zoom, FIT_MIN_ZOOM, cx);
        self.zoom_floor = MIN_ZOOM.min(self.zoom);
    }

    /// Zoom in one step.
    pub(crate) fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.step_zoom(self.zoom * ZOOM_STEP, cx);
    }

    /// Zoom out one step.
    pub(crate) fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.step_zoom(self.zoom / ZOOM_STEP, cx);
    }

    /// Reset zoom to 100%.
    pub(crate) fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.step_zoom(1.0, cx);
    }

    /// Scroll so page `index` (0-based, clamped) is at the top of the viewport.
    pub fn go_to_page(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.dims.is_empty() {
            return;
        }
        let i = index.min(self.dims.len() - 1);
        // Align page `i`'s top with the viewport top so the page counter (which reads
        // the topmost visible page from the scroll offset) agrees with where we land.
        // Page 0 goes to the true document top (keeping its column padding).
        let y = if i == 0 {
            0.0
        } else {
            page_top_y(&self.dims, self.page_width(), i)
        };
        self.scroll
            .set_offset(point(self.scroll.offset().x, px(-y)));
        cx.notify();
    }

    /// Toggle the table-of-contents (outline) panel.
    pub fn toggle_toc(&mut self, cx: &mut Context<Self>) {
        self.toc_open = !self.toc_open;
        cx.notify();
    }

    /// Whether the document has an outline (bookmarks) to show.
    pub fn has_outline(&self) -> bool {
        !self.outline.is_empty()
    }

    /// Go to the next page.
    pub(crate) fn next_page(&mut self, cx: &mut Context<Self>) {
        self.go_to_page(self.current_page_index() + 1, cx);
    }

    /// Go to the previous page.
    pub(crate) fn prev_page(&mut self, cx: &mut Context<Self>) {
        self.go_to_page(self.current_page_index().saturating_sub(1), cx);
    }

    /// On-screen column width at the current zoom.
    fn page_width(&self) -> f32 {
        PAGE_WIDTH * self.zoom
    }

    /// The topmost visible page index for the current scroll position.
    /// Open the page field with the current page's number selected, so
    /// typing replaces it.
    fn start_page_input(&mut self) {
        if self.page_input.is_none() {
            // The page the counter shows, so Enter stays where it is.
            self.page_input = Some((self.counter_page_index() + 1).to_string());
            self.page_selected = true;
        }
    }

    fn current_page_index(&self) -> usize {
        let scroll_y = f32::from(-self.scroll.offset().y);
        current_page(&self.dims, self.page_width(), scroll_y)
    }

    /// The page the counter shows: the one across the middle of the view, so
    /// the last page counts once it fills the view even though it can't
    /// scroll to the top (gpui-pdf ad6d2ba). Page keys, zoom and the saved
    /// reading position keep the topmost page.
    fn counter_page_index(&self) -> usize {
        let mid = -self.scroll.offset().y + self.scroll.bounds().size.height / 2.0;
        current_page(&self.dims, self.page_width(), f32::from(mid))
    }

    /// Keep only the pages near the viewport rasterized: render missing / stale
    /// visible pages (at a DPI-, zoom-, and quality-aware scale) and evict the rest.
    /// Called every frame from `render` — cheap (a window calc + slot scan); it only
    /// spawns/evicts when something actually changed. This is what bounds an open
    /// PDF's memory to the on-screen pages instead of the whole document.
    fn ensure_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Free atlas textures retired by an earlier re-render (we have a Window here).
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
        if self.released || self.dims.is_empty() || self.pdf.is_none() {
            return; // not loaded yet (still reading/parsing)
        }

        // Fit needs the scroll area's first layout. Let this frame measure it,
        // then request a new frame to fit before allocating any page bitmaps.
        let viewport = self.scroll.bounds().size;
        if self.fit.is_some()
            && (f32::from(viewport.width) <= 1.0 || f32::from(viewport.height) <= 1.0)
        {
            if !self.awaiting_fit_layout {
                self.awaiting_fit_layout = true;
                cx.notify();
            }
            return;
        }
        self.awaiting_fit_layout = false;

        // A host quality change invalidates every bitmap (new scale), like a zoom.
        let quality = (self.quality)().clamp(MIN_QUALITY, MAX_QUALITY);
        if (quality - self.last_quality).abs() > 0.01 {
            self.last_quality = quality;
            self.generation = self.generation.wrapping_add(1);
        }
        // So does a tone change (host theme or the original-paper toggle).
        let tone = page_tone(self.themed_pages(&(self.style)()).as_ref());
        if tone != self.last_tone {
            self.last_tone = tone;
            self.generation = self.generation.wrapping_add(1);
        }

        let page_width = self.page_width();
        let scale_factor = window.scale_factor();
        let scroll_y = f32::from(-self.scroll.offset().y);
        let viewport_h = f32::from(self.scroll.bounds().size.height);
        let (start, end) = keep_window(&self.dims, page_width, scroll_y, viewport_h);
        let generation = self.generation;

        // Decide what to (re-)render and what to evict. A visible page renders if it
        // has no bitmap or a stale-generation one; it keeps showing the old bitmap
        // meanwhile. An off-window page drops its bitmap.
        let mut to_render: Vec<usize> = Vec::new();
        let mut to_evict: Vec<Arc<RenderImage>> = Vec::new();
        for (i, slot) in self.pages.iter_mut().enumerate() {
            let in_window = i >= start && i <= end;
            if in_window {
                if slot.loading.is_none() && (slot.image.is_none() || slot.image_gen != generation)
                {
                    to_render.push(i);
                }
            } else if let Some(arc) = slot.image.take() {
                slot.image_gen = 0;
                to_evict.push(arc);
            }
        }
        for arc in to_evict {
            cx.drop_image(arc, Some(window));
        }
        if to_render.is_empty() {
            return;
        }

        // Render pages intersecting the viewport before the one-page prefetch
        // margin, so the page you're looking at fills in before its neighbors.
        let first_visible = current_page(&self.dims, page_width, scroll_y);
        let last_visible = current_page(&self.dims, page_width, scroll_y + viewport_h.max(1.0));
        to_render.sort_by_key(|&i| {
            first_visible
                .saturating_sub(i)
                .max(i.saturating_sub(last_visible))
        });
        // Rapid scrolling/zooming must not queue a raster for every page passed.
        // Reconsider the latest viewport after each completion, with visible
        // pages ahead of prefetch. At most two CPU rasters compete with editing.
        to_render.truncate(MAX_ACTIVE_RENDERS.saturating_sub(self.active_renders));

        let pdf = self.pdf.clone().unwrap();
        for i in to_render {
            self.active_renders += 1;
            self.pages[i].loading = Some(generation);
            #[cfg(test)]
            {
                self.render_requests += 1;
            }
            let pdf = pdf.clone();
            let scale = render_scale(page_width, scale_factor, quality, self.dims[i].0);
            cx.spawn(async move |this, cx| {
                let wanted = this
                    .update(cx, |this, _| {
                        let (start, end) = keep_window(
                            &this.dims,
                            this.page_width(),
                            f32::from(-this.scroll.offset().y),
                            f32::from(this.scroll.bounds().size.height),
                        );
                        !this.released
                            && this.generation == generation
                            && (start..=end).contains(&i)
                    })
                    .unwrap_or(false);
                let page = if wanted {
                    cx.background_executor()
                        .spawn(async move { render_page(&pdf, i, scale, tone).ok() })
                        .await
                } else {
                    None
                };
                let _ = this.update(cx, |this, cx| {
                    // Store only if still wanted: same generation (scale unchanged)
                    // and still inside the viewport window. Otherwise discard — the
                    // bitmap was never painted, so it holds no atlas texture.
                    let in_window = {
                        let pw = this.page_width();
                        let sy = f32::from(-this.scroll.offset().y);
                        let vh = f32::from(this.scroll.bounds().size.height);
                        let (s, e) = keep_window(&this.dims, pw, sy, vh);
                        i >= s && i <= e
                    };
                    this.active_renders = this.active_renders.saturating_sub(1);
                    let gen_now = this.generation;
                    let mut retired = None;
                    if let Some(slot) = this.pages.get_mut(i) {
                        if slot.loading == Some(generation) {
                            slot.loading = None;
                        }
                        if !this.released
                            && gen_now == generation
                            && in_window
                            && let Some(img) = page
                        {
                            retired = slot.image.replace(img);
                            slot.image_gen = generation;
                        }
                    }
                    // The replaced bitmap was painted, so its atlas texture must be
                    // freed — defer to the next `ensure_window` (which has a Window).
                    if let Some(old) = retired {
                        this.pending_drops.push(old);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// One header control button (clickable, hover-highlighted).
    fn control(&self, id: &'static str, label: impl Into<gpui::SharedString>) -> FocusRing {
        header_control(id, label, &(self.style)())
            .when(cfg!(test), |v| v.debug_selector(move || id.into()))
    }

    /// The tools this document offers, in drawn order.
    fn available_tools(&self, style: &PdfStyle) -> Vec<Tool> {
        Tool::ORDER
            .into_iter()
            .filter(|tool| match tool {
                Tool::Outline => self.has_outline(),
                Tool::Tone => style.themed_pages.is_some(),
                _ => true,
            })
            .collect()
    }

    /// Split `available` into the tools drawn in the row and those in the
    /// More menu, from the widths drawn last frame. Drawn order is kept;
    /// `Tool::MENU` is always in the menu, and `Tool::PRIORITY` decides
    /// which of the rest stay when the row is short of room.
    fn toolbar_layout(&self, available: &[Tool]) -> (Vec<Tool>, Vec<Tool>) {
        let (row, menu): (Vec<Tool>, Vec<Tool>) = available
            .iter()
            .copied()
            .partition(|tool| !Tool::MENU.contains(tool));
        let room = self.toolbar_width.get();
        let widths = self.tool_widths.borrow();
        let width = |tool: Tool| widths.get(&tool).copied().unwrap_or(tool.default_width());
        let more = if menu.is_empty() {
            0.
        } else {
            width(Tool::More) + TOOL_GAP
        };
        let all = row.iter().map(|t| width(*t)).sum::<f32>()
            + TOOL_GAP * row.len().saturating_sub(1) as f32;
        // Before the first layout the whole row is drawn, and measured; a
        // measured zero is a bar the title and toggles fill.
        if room < 0. || all + more <= room + 0.5 {
            return (row, menu);
        }
        let mut left = room - width(Tool::More);
        let mut kept = Vec::new();
        // Go to page from the menu edits the field in the row: it keeps its
        // place while typed into, and the rest fit around it.
        if self.page_input.is_some() && row.contains(&Tool::Page) {
            left -= width(Tool::Page) + TOOL_GAP;
            kept.push(Tool::Page);
        }
        let editing = self.page_input.is_some();
        for group in Tool::PRIORITY {
            if editing && group == [Tool::Page] {
                continue;
            }
            let need = group
                .iter()
                .map(|tool| width(*tool) + TOOL_GAP)
                .sum::<f32>();
            if need <= left + 0.5 {
                left -= need;
                kept.extend(group);
            }
        }
        let (shown, mut overflow): (Vec<Tool>, Vec<Tool>) =
            row.into_iter().partition(|tool| kept.contains(tool));
        overflow.extend(menu);
        (shown, overflow)
    }

    /// A tool's menu label: its name, with the zoom where it helps.
    fn tool_label(&self, tool: Tool) -> SharedString {
        match tool {
            Tool::Outline => self.ui_label("Document outline").into(),
            Tool::Prev => self.ui_label("Previous page").into(),
            Tool::Page => self.ui_label("Go to page…").into(),
            Tool::Next => self.ui_label("Next page").into(),
            Tool::ZoomOut => self.ui_label("Zoom out").into(),
            Tool::ZoomReset => self
                .ui_label("Reset zoom ({n}%)")
                .replace("{n}", &((self.zoom * 100.0).round() as i32).to_string())
                .into(),
            Tool::ZoomIn => self.ui_label("Zoom in").into(),
            Tool::FitWidth => self.ui_label("Fit width").into(),
            Tool::FitPage => self.ui_label("Fit page").into(),
            Tool::Tone => self.tone_label().into(),
            Tool::Find => self.ui_label("Find").into(),
            Tool::More => self.ui_label("Original options").into(),
        }
    }

    /// One name for the paper toggle, checked while it is on.
    fn tone_label(&self) -> &'static str {
        self.ui_label("Original paper")
    }

    /// Whether a toggle tool is on (`None` for plain actions).
    fn tool_on(&self, tool: Tool) -> Option<bool> {
        match tool {
            Tool::Outline => Some(self.toc_open),
            Tool::FitWidth => Some(self.fit == Some(FitMode::Width)),
            Tool::FitPage => Some(self.fit == Some(FitMode::Page)),
            Tool::Tone => Some(self.original_paper),
            Tool::Find => Some(self.search_open),
            _ => None,
        }
    }

    /// What a tool does, from the row or the More menu.
    fn run_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        match tool {
            Tool::Outline => self.toggle_toc(cx),
            Tool::Prev => self.prev_page(cx),
            Tool::Page => {
                self.start_page_input();
                window.focus(&self.focus, cx);
                cx.notify();
            }
            Tool::Next => self.next_page(cx),
            Tool::ZoomOut => self.zoom_out(cx),
            Tool::ZoomReset => self.reset_zoom(cx),
            Tool::ZoomIn => self.zoom_in(cx),
            Tool::FitWidth => self.fit_width(cx),
            Tool::FitPage => self.fit_page(cx),
            Tool::Tone => self.set_original_paper(!self.original_paper, cx),
            Tool::Find => self.toggle_search(window, cx),
            Tool::More => {}
        }
    }

    /// A tool as a toolbar control.
    fn tool_control(
        &self,
        tool: Tool,
        total: usize,
        current: usize,
        style: &PdfStyle,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let on = |c: FocusRing| {
            if self.tool_on(tool) == Some(true) {
                c.bg(style.placeholder_bg)
            } else {
                c
            }
        };
        let action =
            move |this: &mut Self,
                  _: &gpui::ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<Self>| { this.run_tool(tool, window, cx) };
        // An arrow with no page to go to is dimmed and does nothing. It stays
        // in the Tab order, so pressing it up to the end keeps the focus.
        let arrow = |id: &'static str, label: &'static str, name: &'static str, end: bool| {
            let click = cx.listener(action);
            match end {
                true => resting_control(id, label, style)
                    .when(cfg!(test), |v| v.debug_selector(move || id.into()))
                    .aria_label(self.ui_label("{name}, unavailable").replace("{name}", name))
                    .opacity(0.35)
                    .cursor(gpui::CursorStyle::Arrow),
                false => self.control(id, label).aria_label(name).on_click(click),
            }
        };
        match tool {
            Tool::Page => self
                .page_counter(total, current, style, cx)
                .into_any_element(),
            Tool::Outline => on(self.control("pdf-toc", "≡"))
                .aria_label(self.ui_label("Document outline"))
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.ui_label("Table of contents")))
                .into_any_element(),
            Tool::Prev => arrow(
                "pdf-prev",
                "‹",
                self.ui_label("Previous page"),
                current == 0,
            )
            .tooltip(self.tip(self.ui_label("Previous page (PageUp)")))
            .into_any_element(),
            Tool::Next => arrow(
                "pdf-next",
                "›",
                self.ui_label("Next page"),
                current + 1 >= total,
            )
            .tooltip(self.tip(self.ui_label("Next page (PageDown)")))
            .into_any_element(),
            Tool::ZoomOut => self
                .control("pdf-zoom-out", "−")
                .aria_label(self.ui_label("Zoom out"))
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.ui_label("Zoom out (⌘−)")))
                .into_any_element(),
            Tool::ZoomReset => self
                .control(
                    "pdf-zoom-reset",
                    format!("{}%", (self.zoom * 100.0).round() as i32),
                )
                .aria_label(self.ui_label("Reset zoom"))
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.ui_label("Reset zoom (⌘0)")))
                .into_any_element(),
            Tool::ZoomIn => self
                .control("pdf-zoom-in", "+")
                .aria_label(self.ui_label("Zoom in"))
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.ui_label(if cfg!(target_os = "macos") {
                    "Zoom in (⌘+)"
                } else {
                    "Zoom in (Ctrl+=)"
                })))
                .into_any_element(),
            Tool::FitWidth => on(self.control("pdf-fit-width", "↔"))
                .aria_label(self.ui_label("Fit width"))
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.ui_label("Fit width")))
                .into_any_element(),
            // "⤢" drew at about half the size of its neighbours.
            Tool::FitPage => on(self.control("pdf-fit-page", "").child(
                gpui::svg()
                    .data(include_bytes!("../resources/fit-page.svg"))
                    .size(px(13.0))
                    .text_color(style.header_fg),
            ))
            .aria_label(self.ui_label("Fit page"))
            .on_click(cx.listener(action))
            .tooltip(self.tip(self.ui_label("Fit page")))
            .into_any_element(),
            Tool::Tone => on(self.control("pdf-page-tone", "◐"))
                .aria_label(self.tone_label())
                .on_click(cx.listener(action))
                .tooltip(self.tip(self.tone_label()))
                .into_any_element(),
            // No shortcut: the host's ⌘F finds in the Markdown.
            // A line icon like the app's own: the 🔍 emoji drew in color.
            Tool::Find => on(self.control("pdf-find", "").child(
                gpui::svg()
                    .data(include_bytes!("../resources/search.svg"))
                    .size(px(14.0))
                    .text_color(style.header_fg),
            ))
            .aria_label(self.ui_label("Find"))
            .on_click(cx.listener(action))
            .tooltip(self.tip(self.ui_label("Find in source")))
            .into_any_element(),
            Tool::More => div().into_any_element(),
        }
    }

    /// Click-to-edit page counter: shows "N / total", or the typed digits
    /// while editing (Enter jumps, Esc cancels — handled in `on_key_down`).
    fn page_counter(
        &self,
        total: usize,
        current: usize,
        style: &PdfStyle,
        cx: &mut Context<Self>,
    ) -> FocusRing {
        let counter_label = match &self.page_input {
            Some(buf) if !buf.is_empty() => div()
                .flex()
                .child(
                    div()
                        .when(self.page_selected, |v| {
                            v.bg(style.focus_accent.opacity(0.35))
                                .text_color(style.header_fg)
                                .rounded(px(2.0))
                        })
                        .child(buf.clone()),
                )
                .child(format!("\u{a0}/ {total}")),
            Some(_) => div().child(format!("⌷ / {total}")),
            None => div().child(format!("{} / {total}", current + 1)),
        };
        let editing = self.page_input.is_some();
        focus_ring("pdf-page-counter", style.focus_accent)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "pdf-page-counter".into())
            })
            .flex_shrink_0()
            .role(gpui::Role::Button)
            .aria_label(self.ui_label("Go to page"))
            .key_context("PdfControl")
            .tab_index(0)
            // Short counts keep it small; longer ones grow it.
            .min_w(px(56.0))
            .flex()
            .items_center()
            .justify_center()
            .px(px(8.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(if editing {
                style.header_fg
            } else {
                style.border
            })
            .text_color(style.header_muted)
            .cursor_pointer()
            .hover(|s| s.bg(style.placeholder_bg))
            .child(counter_label)
            .on_click(cx.listener(|this, _, window, cx| this.run_tool(Tool::Page, window, cx)))
            .tooltip(self.tip(self.ui_label("Go to page (⌘⌥G)")))
    }

    /// The More button, with its menu of `overflow` below it while open.
    fn more_control(
        &self,
        overflow: &[Tool],
        style: &PdfStyle,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let first = overflow.first().copied();
        let bounds = self.more_bounds.clone();
        let button = self
            .control("pdf-more", "⋯")
            .track_focus(&self.more_focus)
            .aria_label(self.ui_label("Original options"))
            .aria_expanded(self.more_open)
            .when(self.more_open, |c| c.bg(style.placeholder_bg))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.more_open = !this.more_open;
                if this.more_open
                    && let Some(handle) = first.and_then(|t| this.menu_focus.get(&t))
                {
                    window.focus(handle, cx);
                }
                cx.notify();
            }))
            .when(!self.more_open, |c| {
                c.tooltip(self.tip(self.ui_label("Original options")))
            })
            .child(
                gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            );
        let menu = self.more_open.then(|| {
            let more_bounds = self.more_bounds.clone();
            let mut menu = div()
                .id("pdf-more-menu")
                .when(cfg!(test), |v| v.debug_selector(|| "pdf-more-menu".into()))
                .role(gpui::Role::Menu)
                .aria_label(self.ui_label("Original options"))
                .key_context("PdfMenu")
                .on_action(
                    cx.listener(|this, _: &MenuNext, window, cx| this.step_more(false, window, cx)),
                )
                .on_action(cx.listener(|this, _: &MenuPrevious, window, cx| {
                    this.step_more(true, window, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &MenuClose, window, cx| this.close_more(window, cx)),
                )
                .occlude()
                .min_w(px(180.))
                .py(px(4.))
                .flex()
                .flex_col()
                .rounded(px(6.))
                .border_1()
                .border_color(style.border)
                .bg(style.bg)
                .shadow_md()
                .text_size(px(style.chrome_text))
                .text_color(style.header_fg)
                .on_mouse_down_out(cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    // A press on More itself toggles the menu there.
                    if !more_bounds.get().contains(&ev.position) {
                        this.more_open = false;
                        cx.notify();
                    }
                }));
            for tool in overflow {
                let tool = *tool;
                let on = self.tool_on(tool);
                let id = tool.menu_id();
                let mut item = focus_ring(id, style.focus_accent)
                    .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                    .role(if on.is_some() {
                        gpui::Role::MenuItemCheckBox
                    } else {
                        gpui::Role::MenuItem
                    })
                    .aria_label(self.tool_label(tool))
                    .when_some(on, |v, on| {
                        v.aria_toggled(if on {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                    })
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(10.))
                    .py(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(style.placeholder_bg))
                    .child(div().w(px(12.)).flex_shrink_0().child(if on == Some(true) {
                        "✓"
                    } else {
                        ""
                    }))
                    .child(self.tool_label(tool))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.more_open = false;
                        window.focus(&this.more_focus, cx);
                        this.run_tool(tool, window, cx);
                        cx.notify();
                    }));
                if let Some(handle) = self.menu_focus.get(&tool) {
                    item = item.track_focus(handle);
                }
                menu = menu.child(item);
            }
            menu
        });
        div()
            .relative()
            .flex_shrink_0()
            .child(button)
            .children(menu.map(|menu| {
                div().absolute().top_full().right_0().child(
                    deferred(
                        gpui::anchored()
                            .snap_to_window()
                            .child(div().pt_1().child(menu)),
                    )
                    .with_priority(3),
                )
            }))
            .into_any_element()
    }

    /// A resize moved the focused menu item back to the row (or out of the
    /// menu), or took More away: move focus to the menu's first item, or to
    /// More if the menu is closed, or to the viewer once there is no More.
    fn reconcile_menu_focus(
        &mut self,
        overflow: &[Tool],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stranded = self.menu_focus.iter().any(|(tool, handle)| {
            handle.is_focused(window) && !(self.more_open && overflow.contains(tool))
        }) || (overflow.is_empty() && self.more_focus.is_focused(window));
        if !stranded {
            return;
        }
        let target = match overflow.first() {
            None => self.focus.clone(),
            Some(first) if self.more_open => self
                .menu_focus
                .get(first)
                .unwrap_or(&self.more_focus)
                .clone(),
            Some(_) => self.more_focus.clone(),
        };
        window.focus(&target, cx);
    }

    /// Esc in the More menu: close it and return to More.
    fn close_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.more_open = false;
        window.focus(&self.more_focus, cx);
        cx.notify();
    }

    /// Tab / ↓ (or ⇧Tab / ↑) inside the More menu, wrapping.
    fn step_more(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let style = (self.style)();
        let available = self.available_tools(&style);
        let (_, overflow) = self.toolbar_layout(&available);
        let handles: Vec<_> = overflow
            .iter()
            .filter_map(|tool| self.menu_focus.get(tool).cloned())
            .collect();
        if handles.is_empty() {
            return;
        }
        let n = handles.len();
        let next = match handles.iter().position(|h| h.is_focused(window)) {
            Some(i) if backwards => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if backwards => n - 1,
            None => 0,
        };
        window.focus(&handles[next], cx);
    }

    /// Host-facing source identity, independent of a temporary PDF backing path.
    pub fn set_display_name(&mut self, name: String, cx: &mut Context<Self>) {
        self.display_name = Some(name);
        cx.notify();
    }

    /// Whether the bar offers its close button; a host with its own way out
    /// turns it off.
    pub fn set_closable(&mut self, closable: bool, cx: &mut Context<Self>) {
        if self.closable != closable {
            self.closable = closable;
            cx.notify();
        }
    }

    /// The pages are the host's whole view, not a pane beside it: the bar
    /// drops the display name's heading.
    pub fn set_whole_view(&mut self, whole: bool, cx: &mut Context<Self>) {
        if self.whole_view != whole {
            self.whole_view = whole;
            cx.notify();
        }
    }

    /// Whether the pages can be themed dark: the paper toggle applies.
    pub fn has_dark_pages(&self) -> bool {
        (self.style)().themed_pages.is_some()
    }

    /// Whether the pages show on their original paper, not themed dark.
    pub fn original_paper(&self) -> bool {
        self.original_paper
    }

    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }

    pub fn source_note(&self) -> Option<&SharedString> {
        self.source_note.as_ref()
    }

    /// A known, permanent limitation of this source (for example an
    /// approximate rendering), shown as an info mark beside its name rather
    /// than as a notice.
    pub fn set_source_note(&mut self, note: Option<SharedString>, cx: &mut Context<Self>) {
        self.source_note = note;
        cx.notify();
    }

    pub fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus.clone()
    }

    /// Build a `.tooltip(..)` closure for a header control. gpui core has the tooltip
    /// *hook* but no tooltip *view* (those live in higher-level UI crates we don't
    /// depend on), so we render a small themed one ([`Tip`]), reading colors through
    /// the same style closure at show time.
    fn tip(
        &self,
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let style_fn = self.style.clone();
        let text: SharedString = platform_keys(&text.into()).into();
        move |_window, cx| {
            let s = style_fn();
            let text = text.clone();
            cx.new(move |_| Tip {
                text,
                fg: s.header_fg,
                bg: s.placeholder_bg,
                border: s.border,
            })
            .into()
        }
    }
}

impl EventEmitter<PdfEvent> for PdfView {}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_rail(cx);
        self.check_held();
        // A sticky fit mode re-fits when the viewport size changes (window or
        // sidebar resize) — and computes the first real fit once layout exists.
        if self.fit.is_some() {
            let vp = self.scroll.bounds().size;
            let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
            if (vw - self.fit_viewport.0).abs() > 1.0 || (vh - self.fit_viewport.1).abs() > 1.0 {
                self.apply_fit(cx);
            }
        }
        // Keep only the on-screen pages rasterized for the current scroll position.
        self.ensure_window(window, cx);
        let style = (self.style)();

        if let Some(err) = &self.load_error {
            return load_failed(
                style,
                err.clone(),
                self.ui_label("This PDF couldn’t be opened"),
            )
            .into_any_element();
        }
        if self.dims.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(style.bg)
                .child(self.loading_indicator.as_ref().map_or_else(
                    || loading(style, self.ui_label("Loading PDF…")).into_any_element(),
                    |render| render(self.ui_label("Loading PDF…").into()),
                ))
                .into_any_element();
        }

        let name = self.display_name.clone().unwrap_or_else(|| {
            self.path
                .as_deref()
                .and_then(|path| path.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let pane_width = f32::from(self.scroll.bounds().size.width);
        let narrow = pane_width > 0. && pane_width < 600.;
        let total = self.dims.len();
        let page_width = self.page_width();
        let current = self.counter_page_index();
        let themed = self.themed_pages(&style);
        // Unrendered themed slots paint in the paper color, never a light box.
        let slot_bg = themed.map_or(style.placeholder_bg, |t| t.paper);
        let overlays = themed.map_or(style.overlays, |t| t.overlays);
        let marks = self
            .marks
            .as_ref()
            .map(|marks| marks(themed.is_some(), cx))
            .unwrap_or_default();

        // Page slots are *direct* children of the scroll container (assembled below), so
        // `ScrollHandle::bounds_for_item(i)` yields page `i`'s real laid-out bounds —
        // which `point_to_page` maps the cursor against, instead of re-summing
        // `display_height`. That sum drifts from gpui's pixel-snapped layout (~0.18px per
        // Letter page → ~2 text rows off by page 150 of a long PDF).
        let keep = keep_window(
            &self.dims,
            page_width,
            f32::from(-self.scroll.offset().y),
            f32::from(self.scroll.bounds().size.height),
        );
        let mut slots: Vec<gpui::AnyElement> = Vec::with_capacity(self.dims.len());
        for (i, dim) in self.dims.iter().enumerate() {
            let disp_h = display_height(*dim, page_width);
            let slot = div()
                .relative()
                // The scroll container is now a flex column, so pages must NOT shrink to
                // fit the viewport — keep their full height and let the column overflow.
                .flex_shrink_0()
                .w(px(page_width))
                .h(px(disp_h))
                // Centred with the rail beside it.
                .when(self.rail_width > 0.0, |slot| slot.mr(px(self.rail_width)))
                .rounded(px(2.0))
                .border_1()
                .border_color(style.border)
                .overflow_hidden();
            let slot = match self.pages.get(i).and_then(|s| s.image.as_ref()) {
                Some(image) => slot.child(img(image.clone()).w(px(page_width)).h(px(disp_h))),
                // No bitmap yet: a sized placeholder so layout is stable; it fills in
                // once rasterized.
                None => slot
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(slot_bg)
                    .child(
                        if self.pages.get(i).is_some_and(|slot| slot.loading.is_some()) {
                            self.loading_indicator.as_ref().map_or_else(
                                || {
                                    div()
                                        .text_color(style.placeholder_fg)
                                        .child(
                                            self.ui_label("Page {n}")
                                                .replace("{n}", &(i + 1).to_string()),
                                        )
                                        .into_any_element()
                                },
                                |render| {
                                    render(
                                        self.ui_label("Preparing page {n}…")
                                            .replace("{n}", &(i + 1).to_string())
                                            .into(),
                                    )
                                },
                            )
                        } else {
                            div()
                                .text_color(style.placeholder_fg)
                                .child(
                                    self.ui_label("Page {n}")
                                        .replace("{n}", &(i + 1).to_string()),
                                )
                                .into_any_element()
                        },
                    ),
            };
            let slot = {
                let mut slot = slot;
                // Find-in-PDF: box every match on this page; emphasize the focused one.
                for (mi, m) in self.matches.iter().enumerate() {
                    if m.page != i {
                        continue;
                    }
                    let current = self.current_match == Some(mi);
                    let fill = if current {
                        overlays.search_current
                    } else {
                        overlays.search
                    };
                    for r in &m.rects {
                        let mut b = div()
                            .absolute()
                            .left(px(r.x * page_width))
                            .top(px(r.y * disp_h))
                            .w(px(r.w * page_width))
                            .h(px(r.h * disp_h))
                            .rounded(px(1.0))
                            .bg(fill);
                        if current {
                            b = b.border_1().border_color(overlays.search_border);
                        }
                        slot = slot.child(b);
                    }
                }
                // The selection, painted as Find paints its matches: on the
                // pages kept on screen only.
                if (keep.0..=keep.1).contains(&i)
                    && let Some(range) = self.page_range(i)
                    && let Some(TextSlot::Ready(text)) = self.page_text.get(&i)
                {
                    for r in text.rects(range) {
                        slot = slot.child(
                            div()
                                .absolute()
                                .left(px(r.x * page_width))
                                .top(px(r.y * disp_h))
                                .w(px(r.w * page_width))
                                .h(px(r.h * disp_h))
                                .bg(overlays.search),
                        );
                    }
                }
                slot
            };
            // The host's marks, under the links so a link keeps its click.
            let mut slot = slot;
            for (mi, mark) in marks.iter().enumerate() {
                if mark.page != i {
                    continue;
                }
                for (ri, r) in mark.rects.iter().enumerate() {
                    let point = r.w <= 0.0;
                    // A point is a short upright bar where the comment sits.
                    let (x, w) = if point {
                        (r.x * page_width - 1.5, 3.0)
                    } else {
                        (r.x * page_width, r.w * page_width)
                    };
                    let (y, h) = if point {
                        (r.y * disp_h - 10.0, 12.0)
                    } else {
                        (r.y * disp_h, r.h * disp_h)
                    };
                    let key = mark.key;
                    slot = slot.child(
                        div()
                            .id(SharedString::from(format!("pdf-mark-{i}-{mi}-{ri}")))
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(1.0))
                            .bg(mark.fill)
                            .when_some(mark.underline.filter(|_| !point), |v, line| {
                                v.border_b_2().border_color(line)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // A drag that started here selected text.
                                if !this.select.moved() {
                                    cx.emit(PdfEvent::MarkClicked(key));
                                }
                            })),
                    );
                }
            }
            // Clickable link annotations: transparent overlays that navigate on click
            // (internal page jump or external URL), with a faint hover so they read as
            // links. Coordinates are normalized to the page, like search matches.
            if let Some(links) = self.links.get(i) {
                for (li, link) in links.iter().enumerate() {
                    let target = link.target.clone();
                    slot = slot.child(
                        div()
                            .id(SharedString::from(format!("pdf-link-{i}-{li}")))
                            .absolute()
                            .left(px(link.x * page_width))
                            .top(px(link.y * disp_h))
                            .w(px(link.w * page_width))
                            .h(px(link.h * disp_h))
                            .rounded(px(2.0))
                            .cursor_pointer()
                            .hover(move |h| h.bg(overlays.link_hover))
                            .on_click(cx.listener(move |this, _, _window, cx| match &target {
                                _ if this.select.moved() => {}
                                LinkTarget::Page(p) => this.go_to_page(*p, cx),
                                LinkTarget::Uri(u) if allowed_uri(u) => cx.open_url(u),
                                LinkTarget::Uri(_) => {}
                            })),
                    );
                }
            }
            // Form-field widgets (forms): transparent click targets like links,
            // with a faint hover so a fillable field reads as interactive. A
            // click emits FieldClicked with the widget's live window bounds —
            // the host toggles/seats an input and writes via set_form_value.
            {
                let (pw_pt, ph_pt) = self.dims[i];
                for (fi, field) in self.form_fields.iter().enumerate() {
                    if field.page != i || pw_pt <= 0.0 || ph_pt <= 0.0 {
                        continue;
                    }
                    let (x0, y0, x1, y1) = field.rect;
                    let (nx, ny) = (x0 / pw_pt, 1.0 - y1 / ph_pt);
                    let (nw, nh) = ((x1 - x0) / pw_pt, (y1 - y0) / ph_pt);
                    let f = field.clone();
                    slot = slot.child(
                        div()
                            .id(SharedString::from(format!("pdf-field-{i}-{fi}")))
                            .absolute()
                            .left(px(nx * page_width))
                            .top(px(ny * disp_h))
                            .w(px(nw * page_width))
                            .h(px(nh * disp_h))
                            .rounded(px(2.0))
                            .cursor_pointer()
                            .hover(move |h| h.bg(overlays.field_hover))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                if !this.select.moved()
                                    && let Some(bounds) =
                                        this.field_screen_bounds(f.page, (nx, ny, nw, nh))
                                {
                                    cx.emit(PdfEvent::FieldClicked {
                                        field: f.clone(),
                                        bounds,
                                    });
                                }
                            })),
                    );
                }
            }
            slots.push(slot.into_any_element());
        }

        // One row of tools at any width: what does not fit moves into the
        // More menu, least needed first (see `Tool::PRIORITY`).
        let available = self.available_tools(&style);
        let (shown, overflow) = self.toolbar_layout(&available);
        if overflow.is_empty() {
            self.more_open = false;
        }
        self.reconcile_menu_focus(&overflow, window, cx);
        let entity = cx.entity_id();
        let mut measured = shown.clone();
        if !overflow.is_empty() {
            measured.push(Tool::More);
        }
        let widths = self.tool_widths.clone();
        let mut row = div()
            .flex()
            .flex_nowrap()
            .items_center()
            .gap(px(TOOL_GAP))
            .min_w_0()
            .on_children_prepainted(move |bounds, _, cx| {
                let mut widths = widths.borrow_mut();
                let mut changed = false;
                for (tool, bounds) in measured.iter().zip(bounds) {
                    let width = f32::from(bounds.size.width);
                    if widths.get(tool).is_none_or(|old| (old - width).abs() > 0.5) {
                        widths.insert(*tool, width);
                        changed = true;
                    }
                }
                drop(widths);
                if changed {
                    cx.notify(entity);
                }
            });
        for tool in &shown {
            row = row.child(self.tool_control(*tool, total, current, &style, cx));
        }
        if !overflow.is_empty() {
            row = row.child(self.more_control(&overflow, &style, cx));
        }
        let toolbar_width = self.toolbar_width.clone();
        // The room the tools have: what the title leaves in the one bar.
        let tools = div()
            .relative()
            .flex_1()
            // ⋯ always fits: the title gives way first.
            .min_w(px(Tool::More.default_width()))
            .flex()
            .justify_end()
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let width = f32::from(bounds.size.width);
                        if (toolbar_width.get() - width).abs() > 0.5 {
                            toolbar_width.set(width);
                            cx.notify(entity);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(row);

        let root = div()
            .track_focus(&self.focus)
            .key_context("PdfView")
            // Typing a page number keeps these keys from paging.
            .on_action(cx.listener(|this, _: &NextPage, _, cx| {
                if this.page_input.is_none() {
                    this.next_page(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousPage, _, cx| {
                if this.page_input.is_none() {
                    this.prev_page(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FirstPage, _, cx| {
                if this.page_input.is_none() {
                    this.go_to_page(0, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LastPage, _, cx| {
                if this.page_input.is_none() {
                    let last = this.dims.len().saturating_sub(1);
                    this.go_to_page(last, cx);
                }
            }))
            // As a click on the field: it takes focus from Find too.
            .on_action(
                cx.listener(|this, _: &GoToPage, window, cx| this.run_tool(Tool::Page, window, cx)),
            )
            // While the page field is edited, ⌘C and ⌘A act on its digits.
            .on_action(cx.listener(|this, _: &Copy, _, cx| match &this.page_input {
                Some(buf) => {
                    if this.page_selected && !buf.is_empty() {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(buf.clone()));
                    }
                }
                None => this.copy(cx),
            }))
            .on_action(
                cx.listener(|this, _: &SelectAll, _, cx| match &this.page_input {
                    Some(buf) => {
                        this.page_selected = !buf.is_empty();
                        cx.notify();
                    }
                    None => this.select_all(cx),
                }),
            )
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(style.bg)
            // Capture focus before scrollbar thumbs consume the click; keyboard
            // navigation must still belong to the viewport after a thumb drag.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    window.focus(&this.focus, cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _window, cx| {
                let key = ev.keystroke.key.as_str();
                if key == "tab" {
                    if ev.keystroke.modifiers.shift {
                        _window.focus_prev(cx);
                    } else {
                        _window.focus_next(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                // Page-number entry mode swallows keys until Enter/Esc.
                if this.page_input.is_some() {
                    match key {
                        "escape" => {
                            this.page_input = None;
                            this.page_selected = false;
                            cx.notify();
                        }
                        "enter" => {
                            let n = this
                                .page_input
                                .as_deref()
                                .and_then(|s| s.trim().parse::<usize>().ok());
                            this.page_input = None;
                            this.page_selected = false;
                            if let Some(n) = n
                                && !this.dims.is_empty()
                            {
                                this.go_to_page(n.saturating_sub(1).min(this.dims.len() - 1), cx);
                            }
                            cx.notify();
                        }
                        "backspace" => {
                            if let Some(b) = this.page_input.as_mut() {
                                if std::mem::take(&mut this.page_selected) {
                                    b.clear();
                                } else {
                                    b.pop();
                                }
                            }
                            cx.notify();
                        }
                        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => {
                            if let Some(b) = this.page_input.as_mut() {
                                if std::mem::take(&mut this.page_selected) {
                                    b.clear();
                                }
                                if b.len() < 7 {
                                    b.push_str(k);
                                }
                            }
                            cx.notify();
                        }
                        _ => {}
                    }
                    return;
                }
                let secondary = ev.keystroke.modifiers.secondary(cx);
                {
                    // ⌘F toggles the find bar; ⌘G / ⌘⇧G step matches (bar open or not).
                    if secondary && key == "f" {
                        this.toggle_search(_window, cx);
                        return;
                    }
                    if secondary && key == "g" {
                        if ev.keystroke.modifiers.shift {
                            this.prev_match(cx);
                        } else {
                            this.next_match(cx);
                        }
                        return;
                    }
                    // While the bar is open, type to edit the query and Enter/⇧Enter to
                    // step matches. Keys we don't consume (arrows, PageUp/Down…) fall
                    // through, so the page still scrolls with the bar open.
                    if this.search_open {
                        match key {
                            "escape" => {
                                this.close_search(_window, cx);
                                return;
                            }
                            "enter" => {
                                if ev.keystroke.modifiers.shift {
                                    this.prev_match(cx);
                                } else {
                                    this.next_match(cx);
                                }
                                return;
                            }
                            // A host field edits the query through text input.
                            _ if this.search_field.is_some() => {}
                            "backspace" => {
                                this.search_query.pop();
                                this.on_search_query_changed(cx);
                                return;
                            }
                            _ => {
                                if let Some(ch) =
                                    ev.keystroke.key_char.as_ref().filter(|s| {
                                        !s.is_empty() && !s.chars().any(char::is_control)
                                    })
                                {
                                    this.search_query.push_str(ch);
                                    this.on_search_query_changed(cx);
                                    return;
                                }
                            }
                        }
                    }
                }
                // Paging and Go to Page are bound actions (`key_bindings`).
                match key {
                    "=" | "+" if secondary => this.zoom_in(cx),
                    "-" if secondary => this.zoom_out(cx),
                    "0" if secondary => this.reset_zoom(cx),
                    _ => {}
                }
            }));

        // Find bar overlay (search): a floating bar with the query, match count, and
        // prev/next/close. Deferred so it paints over the page area below the header.
        let root = if self.search_open {
            let searching = !self.search_query.trim().is_empty()
                && self
                    .page_text
                    .values()
                    .any(|s| matches!(s, TextSlot::Loading));
            let count = if self.search_query.trim().is_empty() {
                // Empty query: the field already shows the "Find…" placeholder, so the
                // count reads "0 / 0" rather than repeating it.
                "0 / 0".to_string()
            } else if searching {
                self.ui_label("searching…").to_string()
            } else if self.matches.is_empty() {
                self.ui_label("no results").to_string()
            } else {
                format!(
                    "{} / {}",
                    self.current_match.map_or(0, |i| i + 1),
                    self.matches.len()
                )
            };
            let has_query = !self.search_query.is_empty();
            // Query field with a caret. It's static: a blinking caret would need either a
            // focused text widget or a per-frame animation that re-renders the whole
            // viewer; the viewer captures keystrokes directly instead.
            // In a narrow pane the bar spans it and the field takes what is
            // left, so no part of the bar lies outside the pane.
            let tight = pane_width > 0. && pane_width < 320.;
            let field = div()
                .when(tight, |v| v.flex_1().min_w(px(40.0)))
                .when(!tight, |v| v.min_w(px(120.0)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            let caret = || {
                div()
                    .w(px(1.5))
                    .h(px(13.0))
                    .rounded(px(1.0))
                    .bg(style.header_fg)
            };
            let field = if let Some(search_field) = &self.search_field {
                field
                    .when(!tight, |v| v.w(px(160.0)))
                    .text_color(style.header_fg)
                    .child(search_field.view.clone())
            } else if has_query {
                field
                    .text_color(style.header_fg)
                    .child(SharedString::from(self.search_query.clone()))
                    .child(caret())
            } else {
                field.child(caret()).child(
                    div()
                        .text_color(style.header_muted)
                        .child(self.ui_label("Find…")),
                )
            };
            root.child(deferred(
                div()
                    .id("pdf-find-bar")
                    .when(cfg!(test), |v| v.debug_selector(|| "pdf-find-bar".into()))
                    .absolute()
                    .top(px(44.0))
                    .right(px(if tight { 8.0 } else { 12.0 }))
                    .when(tight, |v| v.left(px(8.0)).overflow_hidden())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(if tight { 4.0 } else { 8.0 }))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(style.border)
                    .bg(style.bg)
                    .text_size(px(style.chrome_text))
                    .child(field)
                    .child(if searching && let Some(render) = &self.loading_indicator {
                        render(self.ui_label("Searching…").into())
                    } else {
                        div()
                            .text_color(style.header_muted)
                            .child(count)
                            .into_any_element()
                    })
                    .child(
                        self.control("pdf-find-prev", "‹")
                            .on_click(cx.listener(|this, _, _w, cx| this.prev_match(cx)))
                            .tooltip(self.tip(self.ui_label("Previous match (⇧⏎ / ⌘⇧G)"))),
                    )
                    .child(
                        self.control("pdf-find-next", "›")
                            .on_click(cx.listener(|this, _, _w, cx| this.next_match(cx)))
                            .tooltip(self.tip(self.ui_label("Next match (⏎ / ⌘G)"))),
                    )
                    .child(
                        self.control("pdf-find-close", "✕")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.close_search(window, cx)),
                            )
                            .tooltip(self.tip(self.ui_label("Close (Esc)"))),
                    ),
            ))
        } else {
            root
        };
        // Right-click on the selection: Copy and the host's items at the
        // pointer.
        let root = match self.select.menu {
            Some(position) => root.child(deferred(
                gpui::anchored().position(position).child(
                    div()
                        .id("pdf-copy-menu")
                        .when(cfg!(test), |v| v.debug_selector(|| "pdf-copy-menu".into()))
                        .role(gpui::Role::Menu)
                        .aria_label(self.ui_label("Selection"))
                        .occlude()
                        .min_w(px(120.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(style.border)
                        .bg(style.bg)
                        .shadow_md()
                        .text_size(px(style.chrome_text))
                        .text_color(style.header_fg)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.select.menu = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .id("pdf-copy")
                                .role(gpui::Role::MenuItem)
                                .aria_label(self.ui_label("Copy"))
                                .px(px(10.))
                                .py(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(style.placeholder_bg))
                                .child(self.ui_label("Copy"))
                                .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                        )
                        .children(self.select.menu_items.iter().enumerate().map(|(i, item)| {
                            let run = item.run.clone();
                            div()
                                .id(("pdf-menu-item", i))
                                .role(gpui::Role::MenuItem)
                                .aria_label(item.label.clone())
                                .px(px(10.))
                                .py(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(style.placeholder_bg))
                                .child(item.label.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select.menu = None;
                                    this.select.menu_items.clear();
                                    cx.notify();
                                    // Outside this view's update: the host may
                                    // read it.
                                    let run = run.clone();
                                    window.defer(cx, move |window, cx| run(window, cx));
                                }))
                        })),
                ),
            )),
            None => root,
        };

        // The host's overlay: over the page column and its rail, from the
        // first page's top to the last page's bottom, scrolling with them.
        let fits = page_width + self.rail_width <= f32::from(self.scroll.bounds().size.width);
        let overlay = self.overlay.as_ref().map(|overlay| {
            let height = self
                .layout()
                .pages
                .last()
                .map_or(0.0, |(top, height)| top + height);
            let width = page_width + self.rail_width;
            div()
                .absolute()
                .top(px(PAGE_PAD_Y))
                .left_0()
                .right_0()
                .min_w(px(width))
                .flex()
                .when(fits, |v| v.justify_center())
                .child(
                    div()
                        .relative()
                        .w(px(width))
                        .min_h(px(height))
                        .child(overlay.view.clone()),
                )
        });

        let scrollbar = scrollbar::overlay_scrollbar(
            "pdf-scrollbar-thumb",
            &self.scroll,
            false,
            style.header_muted,
            cx,
        );
        let horizontal_scrollbar = scrollbar::overlay_scrollbar(
            "pdf-horizontal-scrollbar",
            &self.scroll,
            true,
            style.header_muted,
            cx,
        );

        // "Scroll to top": a floating button over the page area, shown once scrolled
        // down past half a viewport. Jumps to the document top (also bound to Home).
        let scroll_top_btn = {
            let viewport_h = f32::from(self.scroll.bounds().size.height);
            let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
            (viewport_h > 1.0 && scroll_y > viewport_h * 0.5).then(|| {
                div()
                    .id("pdf-scroll-top")
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(SCROLLBAR_W + 10.0))
                    .size(px(34.0))
                    .rounded(px(17.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .bg(style.bg)
                    .text_color(style.header_fg)
                    .border_1()
                    .border_color(style.border)
                    .shadow_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(style.placeholder_bg))
                    .child("↑")
                    .tooltip(self.tip(self.ui_label("Scroll to top (Home)")))
                    .on_click(cx.listener(|this, _, _window, cx| this.go_to_page(0, cx)))
            })
        };

        // Table-of-contents panel: a scrollable, indented outline; click an entry to
        // jump to its page. Built only when toggled open + the PDF has an outline.
        let toc_panel = (self.toc_open && self.has_outline()).then(|| {
            let mut col = div()
                .id("pdf-toc-panel")
                .when(narrow, |v| v.absolute().left(px(0.)).top(px(0.)).occlude())
                .flex_shrink_0()
                .w(px(280.0).min(px(pane_width.max(320.) - 32.)))
                .h_full()
                .overflow_y_scroll()
                .border_r_1()
                .border_color(style.border)
                .bg(style.bg)
                .py(px(6.0));
            for (i, item) in self.outline.iter().enumerate() {
                let page = item.page;
                let muted = page.is_none();
                let mut row = div()
                    .id(SharedString::from(format!("pdf-toc-{i}")))
                    .pl(px(10.0 + item.level as f32 * 14.0))
                    .pr(px(10.0))
                    .py(px(3.0))
                    .text_size(px(style.chrome_text))
                    .text_color(if muted {
                        style.header_muted
                    } else {
                        style.header_fg
                    })
                    .child(item.title.clone());
                // Resolvable entries are clickable (jump to the page); unresolved ones
                // (named destinations) are shown muted and inert.
                if !muted {
                    row = row
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|h| h.bg(style.placeholder_bg))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if let Some(p) = page {
                                this.go_to_page(p, cx);
                            }
                        }));
                }
                col = col.child(row);
            }
            col
        });

        let on_close = self.on_close.clone().filter(|_| self.closable);
        // One bar: the pane's title, then page, zoom and find, then close.
        // Of a display name "Heading · file", a pane shows its heading (the
        // tooltip has the file) and the whole view shows the file.
        let (heading, file) = match name.split_once(" · ") {
            Some((heading, _)) if !self.whole_view => (Some(heading.to_string()), None),
            Some((_, file)) => (None, Some(file.to_string())),
            None => (None, Some(name.clone())),
        };
        root.child(
            div()
                .id("pdf-toolbar")
                .when(cfg!(test), |v| v.debug_selector(|| "pdf-toolbar".into()))
                .h(px(BAR_HEIGHT))
                .flex_shrink_0()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(TOOLBAR_PAD_X))
                .border_b_1()
                .border_color(style.border)
                .text_size(px(style.chrome_text))
                .text_color(style.header_fg)
                .child(
                    div()
                        .id("pdf-source-name")
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "pdf-source-name".into())
                        })
                        .min_w_0()
                        // A pane gives its tools the room: the host names the file.
                        .max_w(gpui::relative(if self.whole_view { 0.4 } else { 0.3 }))
                        .flex()
                        .items_center()
                        .gap_1()
                        .overflow_hidden()
                        .children(heading.map(|heading| {
                            div()
                                .flex_shrink_0()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(heading)
                        }))
                        .children(file.map(|file| {
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(style.header_muted)
                                .child(file)
                        }))
                        .tooltip(self.tip(name)),
                )
                .when_some(self.source_note.clone(), |row, note| {
                    row.child(
                        div()
                            .id("pdf-source-note")
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "pdf-source-note".into())
                            })
                            .flex_shrink_0()
                            .cursor_default()
                            .text_color(style.header_muted)
                            .aria_label(note.clone())
                            .child("ⓘ")
                            .tooltip(self.tip(note)),
                    )
                })
                .child(tools)
                .children(self.header_toggles.iter().map(|toggle| {
                    let action = toggle.action.clone();
                    header_control(toggle.id, toggle.label.clone(), &style)
                        .when(cfg!(test), |v| v.debug_selector(|| toggle.id.into()))
                        .when(toggle.on, |v| v.bg(style.placeholder_bg))
                        .aria_label(toggle.description.clone())
                        .aria_toggled(if toggle.on {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .tooltip(self.tip(toggle.description.clone()))
                        .on_click(move |_, window, cx| action(window, cx))
                }))
                .when_some(on_close, |row, on_close| {
                    row.child(
                        close_control("pdf-close", &(self.style)())
                            .when(cfg!(test), |v| v.debug_selector(|| "pdf-close".into()))
                            .aria_label(self.ui_label("Close Original"))
                            .tooltip(self.tip(self.ui_label("Close Original")))
                            .on_click(move |_, window, cx| on_close(window, cx)),
                    )
                }),
        )
        .child(
            // Content row: the optional TOC panel beside the scrollable page column.
            div()
                .relative()
                .min_w_0()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .children(toc_panel)
                .child(
                    // A relative wrapper so the scrollbar can float over the scroll
                    // area's right edge without taking layout space (overlay scrollbar).
                    div()
                        .relative()
                        .min_w_0()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .id("pdf-scroll")
                                .min_w_0()
                                .size_full()
                                .overflow_scroll()
                                .track_scroll(&self.scroll)
                                // The page column lives directly on the scroll element
                                // (not nested) so each page is a tracked scroll item —
                                // `point_to_page` reads real bounds via `bounds_for_item`.
                                .flex()
                                .flex_col()
                                .items_start()
                                .when(fits, |v| v.items_center())
                                .gap(px(PAGE_GAP))
                                .py(px(PAGE_PAD_Y))
                                // Scrolling doesn't re-run render on its own; notify so
                                // the next frame re-runs `ensure_window` + page counter.
                                .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                                // A press on the pages selects text; a
                                // right-click on the selection offers Copy.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                        this.press(event, cx)
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                        this.context_menu(event.position, cx)
                                    }),
                                )
                                .children(slots)
                                // After the pages, so page `i` stays scroll item `i`.
                                .children(overlay)
                                .child({
                                    let view = cx.entity().downgrade();
                                    let dragging = self.select.dragging();
                                    let waiting = self.select.waiting();
                                    gpui::canvas(
                                        |_, _, _| {},
                                        move |_, _, window, _| {
                                            if dragging {
                                                selection::follow_drag(view.clone(), window);
                                            }
                                            if waiting {
                                                selection::cancel_on_press(view, window);
                                            }
                                        },
                                    )
                                    .absolute()
                                    .size_0()
                                }),
                        )
                        .child(scrollbar)
                        .child(horizontal_scrollbar)
                        .children(scroll_top_btn),
                ),
        )
        .into_any_element()
    }
}

fn allowed_uri(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "mailto"
    )
}

/// The terminal-failure pane: the file name stays in the tab; the pane says
/// why the viewer is empty (instead of an eternal "Loading PDF…").
fn load_failed(style: PdfStyle, err: SharedString, heading: &'static str) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .items_center()
        .justify_center()
        .bg(style.bg)
        .child(div().text_color(style.placeholder_fg).child(heading))
        .child(
            div()
                .text_size(px(style.chrome_text))
                .text_color(style.placeholder_fg)
                .max_w(px(520.))
                .child(err),
        )
}

fn loading(style: PdfStyle, label: &'static str) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(style.bg)
        .child(div().text_color(style.placeholder_fg).child(label))
}

/// A minimal themed tooltip view — gpui's `.tooltip()` takes any view, and we don't
/// pull in a UI crate just for one label.
struct Tip {
    text: SharedString,
    fg: Hsla,
    bg: Hsla,
    border: Hsla,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // gpui anchors the tooltip's top-left at the mouse position (+1px), i.e. *inside*
        // the hovered control. A transparent top padding on the root shifts the visible
        // box down to clear the control + its bar/header padding. (Padding is applied to
        // a `layout_as_root` element; a top *margin* on the root is ignored.)
        div().pt(px(22.0)).child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(self.border)
                .bg(self.bg)
                .text_color(self.fg)
                .text_size(px(11.0))
                .child(self.text.clone()),
        )
    }
}

/// Mac shortcut glyphs (`⇧⌘X`) as this platform writes them (`Ctrl+Shift+X`);
/// unchanged on macOS. Rewrites every shortcut inside `s`, so whole tooltips
/// like "Zoom out (⌘−)" pass through. From gpui-pdf a1c2162.
fn platform_keys(s: &str) -> String {
    if cfg!(target_os = "macos") {
        return s.to_string();
    }
    let mut out = String::new();
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    for c in s.chars() {
        match c {
            '⌘' | '⌃' => ctrl = true,
            '⌥' => alt = true,
            '⇧' => shift = true,
            _ => {
                for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")] {
                    if on {
                        out.push_str(name);
                    }
                }
                (ctrl, alt, shift) = (false, false, false);
                if c == '⏎' {
                    out.push_str("Enter");
                } else {
                    out.push(c);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod perf_tests;

#[cfg(test)]
mod encrypted_tests;
#[cfg(test)]
mod place_tests;
#[cfg(test)]
mod visibility_tests;
