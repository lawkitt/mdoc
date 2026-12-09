//! Logical-order line breaking for right-to-left paragraphs.
//!
//! # Why this exists
//!
//! gpui shapes a paragraph as ONE long line and only then slices it into wrap
//! rows, walking the glyph table by ascending x
//! (`LineLayout::compute_wrap_boundaries`). Glyph order is *visual*, so in an
//! RTL paragraph the leftmost glyphs — the ones that end up in the first row —
//! are the paragraph's LAST words. A wrapped Persian note therefore reads
//! bottom-to-top, and no amount of alignment fixes it: the row contents
//! themselves are wrong.
//!
//! UAX #9 says to do it the other way round: break into lines in *logical*
//! order first, then reorder each line independently. That is what this module
//! does, and it needs nothing from gpui that isn't already public:
//!
//! - `TextSystem::shape_text` splits its input on `\n` and shapes each line
//!   separately, in order. So injecting a `\n` at each logical break makes the
//!   shaper do the per-line reordering for us, in the right sequence.
//! - Where the breaks GO is ours. gpui's `LineWrapper` walks the text (its
//!   offsets are logical, so it looked like the tool for this) but its
//!   `is_word_char` knows Latin, Cyrillic, Vietnamese and Bengali and not
//!   Arabic, so Persian takes its "CJK may not be space separated" path and
//!   every character becomes a break candidate — words split down the middle.
//!   Arabic script is space-separated, so [`wrap_at_words`] measures words.
//!
//! The whole trick is [`insert_breaks`]: turn one paragraph into a `\n`-joined
//! sequence of lines that already fit. Everything after that is ordinary
//! painting.

use std::ops::Range;

use crate::VisualMap;

use gpui::{
    App, Bounds, ContentMask, Pixels, Point, SharedString, TextAlign, TextRun, Window, WrappedLine,
    px,
};

/// Split `text` into lines at `breaks` (logical byte offsets, ascending) by
/// injecting `\n`, and grow `runs` to cover the injected bytes.
///
/// `shape_text` requires the runs to span every byte of the text it is handed,
/// including the `\n`s (it consumes one byte of run per line break), so a
/// break inside a run lengthens that run by one rather than splitting it — the
/// newline inherits the style of the text it interrupts, which is invisible
/// either way since a line break paints nothing.
///
/// Offsets at 0, at `text.len()`, or repeated are ignored: they would produce
/// an empty line, which would paint as a blank row the reader never asked for.
pub(crate) fn insert_breaks(
    text: &str,
    runs: &[TextRun],
    breaks: &[usize],
) -> (SharedString, Vec<TextRun>) {
    let mut wanted: Vec<usize> = breaks
        .iter()
        .copied()
        .filter(|ix| *ix > 0 && *ix < text.len() && text.is_char_boundary(*ix))
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() {
        return (SharedString::from(text.to_string()), runs.to_vec());
    }

    let mut out = String::with_capacity(text.len() + wanted.len());
    let mut last = 0usize;
    for ix in &wanted {
        out.push_str(&text[last..*ix]);
        out.push('\n');
        last = *ix;
    }
    out.push_str(&text[last..]);

    // Walk the runs alongside the break list, widening whichever run contains
    // each break. A break exactly on a run boundary belongs to the run that
    // ENDS there, matching how the text was split above.
    let mut new_runs = Vec::with_capacity(runs.len());
    let mut run_start = 0usize;
    let mut next = 0usize;
    for run in runs {
        let run_end = run_start + run.len;
        let mut extra = 0usize;
        while next < wanted.len() && wanted[next] <= run_end {
            if wanted[next] > run_start {
                extra += 1;
            }
            next += 1;
        }
        let mut run = run.clone();
        run.len += extra;
        new_runs.push(run);
        run_start = run_end;
    }
    // Any break past the last run (runs that don't cover the text — gpui logs
    // and truncates in that case) has nowhere to go; the text still carries it.
    (SharedString::from(out), new_runs)
}

/// The byte range of each word in `text`, where a word runs up to and including
/// the spaces that follow it — trailing spaces belong to the line they end, the
/// same convention gpui's wrapper uses.
///
/// Only ASCII space and tab separate words. Notably NOT the zero-width
/// non-joiner (U+200C), which sits *inside* Persian words (می‌گیرد) and would
/// split them if treated as a break.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        out.push(start..i);
    }
    out
}

/// The sub-runs covering `range`, so a slice of text can be measured with the
/// styles it actually has (a bold word is wider than the same word in regular).
fn slice_runs(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut at = 0usize;
    for run in runs {
        let end = at + run.len;
        let lo = at.max(range.start);
        let hi = end.min(range.end);
        if lo < hi {
            let mut r = run.clone();
            r.len = hi - lo;
            out.push(r);
        }
        at = end;
        if at >= range.end {
            break;
        }
    }
    out
}

/// Greedy word wrap: the byte offsets where a new line should start.
///
/// Words are measured once each and summed, rather than re-measuring the whole
/// line as it grows — shaping is per-word for Arabic script (contextual forms
/// join within a word, never across a space), so the sum is exact and the pass
/// stays linear. A single word wider than `wrap_width` overflows rather than
/// being chopped mid-word: chopping is what the reader complained about.
fn wrap_at_words(
    text: &str,
    runs: &[TextRun],
    wrap_width: Pixels,
    font_size: Pixels,
    window: &Window,
) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut line_width = px(0.);
    let mut line_has_word = false;
    for word in words(text) {
        let measured = window.text_system().shape_line(
            SharedString::from(text[word.clone()].to_string()),
            font_size,
            &slice_runs(runs, word.clone()),
            None,
        );
        // Trailing spaces don't push a line over: they hang past the edge, as
        // they do in every text engine.
        let trimmed = text[word.clone()].trim_end();
        let ink = if trimmed.len() == word.len() {
            measured.width
        } else {
            window
                .text_system()
                .shape_line(
                    SharedString::from(trimmed.to_string()),
                    font_size,
                    &slice_runs(runs, word.start..word.start + trimmed.len()),
                    None,
                )
                .width
        };

        if line_has_word && line_width + ink > wrap_width {
            breaks.push(word.start);
            line_width = measured.width;
        } else {
            line_width += measured.width;
        }
        line_has_word = true;
    }
    breaks
}

/// One laid-out row: its span in the original text, plus the visual map that
/// turns a logical offset inside it into an x and back.
///
/// Public because both engines need it — the reader's [`RtlText`] and the
/// editor, which has its own line pipeline but the same problem.
pub struct Row {
    /// Byte offset in the ORIGINAL text where this row starts.
    pub start: usize,
    /// Byte length of the row's own text.
    pub len: usize,
    pub width: Pixels,
    pub map: VisualMap,
    /// The row's style runs, with row-local ranges. Carried because gpui can't
    /// paint a multi-styled RTL row correctly — see [`paint_row`].
    pub runs: Vec<(Range<usize>, TextRun)>,
    /// The shaped row, ready to paint.
    pub line: WrappedLine,
    /// The size it was shaped at. Carried so painting can re-shape a run
    /// without the caller passing a size that might not be this row's — a
    /// heading is not the body size, and getting that wrong is invisible until
    /// a styled heading paints at the wrong scale.
    pub font_size: Pixels,
}

/// Lay `text` out as right-to-left rows: break it in LOGICAL order at word
/// boundaries, then shape each row on its own so the shaper reorders it
/// independently — the sequence gpui's own wrapping gets backwards.
///
/// `runs` must cover every byte of `text`. Rows come back in reading order, so
/// row 0 is the paragraph's first line whichever way the script runs.
pub fn layout_rows(
    text: &str,
    runs: &[TextRun],
    wrap_width: Option<Pixels>,
    font_size: Pixels,
    window: &Window,
) -> Vec<Row> {
    let breaks: Vec<usize> = match wrap_width {
        Some(w) => wrap_at_words(text, runs, w, font_size, window),
        None => Vec::new(),
    };
    let (broken, broken_runs) = insert_breaks(text, runs, &breaks);

    // Each row now fits, so shaping with no wrap width leaves the rows exactly
    // where we put them — and each is reordered on its own, which is the point.
    let lines = window
        .text_system()
        .shape_text(broken, font_size, &broken_runs, None, None)
        .map(|l| l.into_iter().collect::<Vec<_>>())
        .unwrap_or_default();

    // `orig` walks the ORIGINAL text, where the injected breaks do not exist,
    // so it advances by the row length alone. `broken_at` walks the string we
    // built, which DOES carry them. Conflating the two slides every row after
    // the first by a byte per break.
    let mut rows = Vec::with_capacity(lines.len());
    let mut orig = 0usize;
    let mut broken_at = 0usize;
    for line in lines {
        let len = line.text.len();
        let mut row_runs = Vec::new();
        let mut at = 0usize;
        for run in slice_runs(&broken_runs, broken_at..broken_at + len) {
            let end = at + run.len;
            row_runs.push((at..end, run));
            at = end;
        }
        rows.push(Row {
            start: orig,
            len,
            width: line.width(),
            map: crate::shaped::map_of_wrapped(&line, len),
            runs: row_runs,
            line,
            font_size,
        });
        orig += len;
        broken_at += len + 1;
    }
    rows
}

/// Paint one row at `origin`, whose x is the row's LEFT edge.
///
/// A row with a single style goes through gpui's painter. A row with more than
/// one can't: `paint_line` walks glyphs in visual order but pulls decorations
/// from a forward-only iterator keyed on `glyph.index >= run_end`. In an RTL
/// row the first glyph carries the HIGHEST index, so that first step consumes
/// every run up to the last and the iterator never advances again — the whole
/// row is painted in the colour of whichever run covers the logically-last
/// character. That is why a link inside Persian text came out body-coloured.
///
/// So the row is painted once per style, each pass coloured uniformly for that
/// style (making the collapse harmless) and clipped to the boxes that style
/// occupies. The whole row is shaped every pass, with its real fonts — cursive
/// joining and kerning survive a style boundary INSIDE a word (`**می**گیرد`),
/// which shaping each run separately would break.
pub fn paint_row(
    row: &Row,
    origin: Point<Pixels>,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    if row.runs.len() < 2 {
        // Backgrounds (the inline-code tint) are a separate pass from the
        // glyphs — `paint` alone would drop them.
        let _ = row
            .line
            .paint_background(origin, line_height, TextAlign::Left, None, window, cx);
        let _ = row
            .line
            .paint(origin, line_height, TextAlign::Left, None, window, cx);
        return;
    }

    // Paint the row once PER STYLE, each pass coloured uniformly for that style
    // and CLIPPED to the boxes that style actually occupies.
    //
    // The uniform colour is what makes gpui's painter usable here at all: it
    // walks glyphs in visual order but pulls decorations from a forward-only
    // iterator keyed on `glyph.index >= run_end`, and in an RTL row the first
    // glyph carries the HIGHEST index — so the iterator jumps to the last run
    // and never advances, painting the whole row in one colour. If that colour
    // is the one we want for this pass, the collapse stops mattering.
    //
    // Only the decoration differs between passes; fonts, weights and sizes stay
    // the row's own, so every pass lays out exactly as the row did. Shaping each
    // run on its OWN instead gives it a slightly different width than it has in
    // context, and the pieces overlap and swallow the spaces between them.
    let text_system = window.text_system().clone();
    for (range, style) in &row.runs {
        let rects = row.map.rects_for_range(range.clone());
        if rects.is_empty() {
            continue;
        }
        let uniform: Vec<TextRun> = row
            .runs
            .iter()
            .map(|(_, r)| TextRun {
                color: style.color,
                background_color: style.background_color,
                underline: style.underline,
                strikethrough: style.strikethrough,
                ..r.clone()
            })
            .collect();
        let shaped = text_system.shape_line(row.line.text.clone(), row.font_size, &uniform, None);
        for (x0, x1) in rects {
            let clip = Bounds::from_corners(
                Point {
                    x: origin.x + px(x0),
                    y: origin.y,
                },
                Point {
                    x: origin.x + px(x1),
                    y: origin.y + line_height,
                },
            );
            // `with_content_mask`, not `paint_layer`: the latter pushes a
            // scene layer for z-order and clips nothing, so every pass painted
            // the whole row and the overdraw showed up as faux-bold text.
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                let _ =
                    shaped.paint_background(origin, line_height, TextAlign::Left, None, window, cx);
                let _ = shaped.paint(origin, line_height, TextAlign::Left, None, window, cx);
            });
        }
    }
}
