//! Inline-markdown styling for live-preview ("WYSIWYG") editing — W1.
//!
//! Recognition lives in the GUI-free `mdoc-markdown` crate, which classifies
//! the source into spans **without changing the byte buffer**: syntax markers
//! (`**`, `` ` ``, `[` …) are kept in the text and merely dimmed, so the
//! displayed characters still match the buffer one-to-one and the
//! caret/offset model is untouched. This module maps those spans to GPUI text
//! runs in the host's [`SyntaxStyle`], and keeps the editor-only Markdown
//! helpers (folding, list numbering, images, math).
//!
//! Scope (W1): inline constructs at the editor's normal text size — bold,
//! italic, strikethrough, inline code, links, wiki-links, and tags. Heading
//! sizes need per-line font sizes (variable line heights) and are deferred to
//! W2; block widgets (images, fenced code, tables, …) to W4.

use std::ops::Range;

use gpui::{
    Font, FontStyle, FontWeight, Hsla, SharedString, StrikethroughStyle, TextRun, UnderlineStyle,
    hsla, px,
};
use mdoc_markdown::spans::{Background, Color, SpanStyle, scan};

use crate::Diagnostic;

// Recognition shared with the mobile apps, re-exported under the
// names the editor's modules already use.
pub(crate) use mdoc_editor_core::markdown::{
    MathRegion, alert_kind, image_row, math_regions, toggle_task_checkbox,
};
use mdoc_editor_core::reveal::{LineReveal, RevealRule, construct_at};
pub(crate) use mdoc_markdown::lines::{
    blockquote_prefix, footnote_def, heading_level, html_block, list_prefix, ordered_scan,
    task_prefix, thematic_break,
};
pub(crate) use mdoc_markdown::spans::inline_image_spans;
pub(crate) use mdoc_markdown::syntax::{TableStyle, table_style_marker};
pub(crate) use mdoc_markdown::tables::{
    Align, TableRegion, table_cell_ranges, table_cells, table_regions,
};

/// Colors + monospace font for inline markdown styling, supplied by the host so
/// the editor stays theme-agnostic. Install via
/// [`crate::EditorState::set_markdown_style`]; absent it, the editor renders
/// plain text (only spell-check underlines).
#[derive(Clone)]
pub struct SyntaxStyle {
    /// Dimmed color for the syntax markers themselves (`**`, `*`, `~~`, `[`,
    /// `]`, `[[`, `]]`, `]( … )`).
    pub marker: Hsla,
    /// Inline `code` text color.
    pub code: Hsla,
    /// Inline `code` background.
    pub code_bg: Hsla,
    /// `[text](url)` links.
    pub link: Hsla,
    /// Blockquote text + left-border color (a muted tone).
    pub quote: Hsla,
    /// GitHub-style alert (`> [!NOTE]` …) border + marker colors, per kind.
    pub alert_note: Hsla,
    pub alert_tip: Hsla,
    pub alert_important: Hsla,
    pub alert_warning: Hsla,
    pub alert_caution: Hsla,
    /// Thematic break (`---`) divider color.
    pub rule: Hsla,
    /// `<mark>` highlight background.
    pub mark_bg: Hsla,
    /// Popover/menu surface background (e.g. the right-click table menu).
    pub popover_bg: Hsla,
    /// Popover/menu border.
    pub popover_border: Hsla,
    /// Popover/menu foreground text.
    pub popover_fg: Hsla,
    /// Popover/menu text size, from the host's interface size; the
    /// document's text keeps its own.
    pub popover_text: f32,
    /// Popover/menu hovered-row background (a soft accent tint).
    pub popover_hover: Hsla,
    /// Popover/menu group divider.
    pub popover_divider: Hsla,
    /// Popover/menu destructive rows ("Delete …" — label + glyph in red).
    pub popover_danger: Hsla,
    /// A small control painted over the text (a table's "+ / −" pill), and
    /// the colour of its glyphs. `on_control` is also the page the text sits
    /// on: a ring of it keeps lines under the control from crossing it.
    pub control: Hsla,
    pub on_control: Hsla,
    /// Monospace font for inline code.
    pub mono: Font,
}

impl SyntaxStyle {
    /// The themed color for a span's [`Color`].
    fn color(&self, color: Color) -> Hsla {
        match color {
            Color::Marker => self.marker,
            Color::Code => self.code,
            Color::Link => self.link,
            Color::Rgba(rgba) => hsla_of(rgba),
        }
    }

    /// The themed background for a span's [`Background`].
    fn background(&self, bg: Background) -> Hsla {
        match bg {
            Background::Code => self.code_bg,
            Background::Mark => self.mark_bg,
            Background::Rgba(rgba) => hsla_of(rgba),
        }
    }
}

/// `0xRRGGBBAA` (from `syntax::css_color`) as a gpui color.
fn hsla_of(rgba: u32) -> Hsla {
    gpui::rgba(rgba).into()
}

/// Build the editor's text runs: the base style, plus inline-markdown styling
/// when `md` is `Some`, plus a red wavy underline on each diagnostic span.
///
/// With `md = None` and no diagnostics this is a single plain run, so it
/// subsumes the former diagnostics-only builder.
pub(crate) fn styled_runs(
    text: &str,
    base_font: &Font,
    base_color: Hsla,
    diagnostics: &[Diagnostic],
    md: Option<&SyntaxStyle>,
) -> Vec<TextRun> {
    let spans = md.map(|_| scan(text)).unwrap_or_default();
    let squiggle = UnderlineStyle {
        color: Some(hsla(0., 0.8, 0.55, 1.)),
        thickness: px(1.5),
        wavy: true,
    };

    // Every point where styling can change: span + diagnostic edges (clamped).
    let mut bounds: Vec<usize> = vec![0, text.len()];
    for s in &spans {
        bounds.push(s.range.start);
        bounds.push(s.range.end);
    }
    for d in diagnostics {
        if d.range.start < d.range.end && d.range.end <= text.len() {
            bounds.push(d.range.start);
            bounds.push(d.range.end);
        }
    }
    bounds.retain(|&b| b <= text.len());
    bounds.sort_unstable();
    bounds.dedup();

    let mut runs = Vec::new();
    for win in bounds.windows(2) {
        let (a, b) = (win[0], win[1]);
        if a >= b {
            continue;
        }
        // Spans don't overlap, so the first covering one is THE one.
        let style = spans
            .iter()
            .find(|s| s.range.start <= a && a < s.range.end)
            .map(|s| &s.style);
        let underline = diagnostics
            .iter()
            .any(|d| d.range.start <= a && a < d.range.end && d.range.end <= text.len());
        runs.push(run_for(
            b - a,
            style.zip(md),
            base_font,
            base_color,
            underline.then_some(squiggle),
        ));
    }
    runs
}

/// Build a `TextRun` of byte length `len` from a scanned span's style in the
/// host's theme (or the base style when `None`); `underline` (a diagnostic's
/// squiggle) wins over the span's own. Shared with the hidden-line renderer.
fn run_for(
    len: usize,
    styled: Option<(&SpanStyle, &SyntaxStyle)>,
    base_font: &Font,
    base_color: Hsla,
    underline: Option<UnderlineStyle>,
) -> TextRun {
    let style = styled.map(|(s, _)| s);
    let mut font = base_font.clone();
    if let Some(s) = style {
        if s.bold {
            font.weight = FontWeight::BOLD;
        }
        if s.italic {
            font.style = FontStyle::Italic;
        }
    }
    TextRun {
        len,
        font,
        color: styled
            .and_then(|(s, md)| s.color.map(|c| md.color(c)))
            .unwrap_or(base_color),
        background_color: styled.and_then(|(s, md)| s.bg.map(|b| md.background(b))),
        underline: underline.or_else(|| {
            // A link is underlined: its colour is the text's in a quiet
            // theme, so the line is what tells it apart (#1422).
            style
                .filter(|s| s.underline || s.color == Some(Color::Link))
                .map(|_| UnderlineStyle {
                    thickness: px(1.0),
                    color: None,
                    wavy: false,
                })
        }),
        strikethrough: style.filter(|s| s.strike).map(|_| StrikethroughStyle {
            thickness: px(1.5),
            color: None,
        }),
    }
}

/// Render `line` with its syntax markers HIDDEN (W6): returns the display string
/// (source minus the marker chars), the styled runs over it, and a per-display-
/// byte map back to the source byte offset (length `display.len() + 1`, so the
/// end position maps too). Used for every styled line that isn't fully revealed;
/// the construct under `caret_col` (if any) keeps its markers (#5). The caller
/// maps caret/selection columns through the returned map (see `display_col`).
/// Spans don't overlap and cover the line in order, so each non-marker segment
/// contributes one run of its byte length.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hidden_runs(
    line: &str,
    base_font: &Font,
    base_color: Hsla,
    diagnostics: &[Diagnostic],
    caret_col: Option<usize>,
    reveal_prefix: usize,
    // Bytes whose marker spans stay hidden even inside the caret's construct
    // — the line-level prefix while its gutter mark (bullet/number/box) is
    // painted, else the glyph and the raw marker would BOTH show.
    hide_prefix: usize,
    // Show every inline marker (a selection touches this line, so the
    // highlighted glyphs must be the copied bytes) while the prefix stays
    // hidden behind its painted mark.
    reveal_inline: bool,
    md: &SyntaxStyle,
) -> (String, Vec<TextRun>, Vec<usize>) {
    let mut spans = scan(line);
    spans.sort_by_key(|s| s.range.start);

    // The construct (a maximal run of adjacent spans: its markers + body) the
    // caret sits in keeps its markers visible — everything else hides them (#5,
    // per-construct reveal). Empty range when the caret is in plain text / absent.
    let reveal = caret_col.map_or(0..0, |c| construct_at(&spans, c));
    let line_reveal = LineReveal {
        caret_col,
        reveal_prefix,
        hide_prefix,
        reveal_inline,
        show_prefix: reveal_prefix > 0,
    };

    // The visible segments (markers dropped), each a source byte range + style
    // (+ a replacement string when a hidden marker paints something in its
    // place). A visible segment is copied verbatim, so source↔display is 1:1
    // within it — which lets a diagnostic (source coords) map straight onto
    // the display.
    let mut segs: Vec<(Range<usize>, Option<&SpanStyle>, Option<&str>)> = Vec::new();
    // A hidden prefix with no marker span of its own (a list continuation
    // line's leading spaces) hides as plain source.
    let mut pos = if hide_prefix > 0
        && line.get(..hide_prefix).is_some_and(|p| p.trim().is_empty())
        && spans.first().is_none_or(|s| s.range.start >= hide_prefix)
    {
        hide_prefix
    } else {
        0
    };
    let mut k = 0;
    while k < spans.len() {
        let span = &spans[k];
        k += 1;
        if span.range.start > pos {
            segs.push((pos..span.range.start, None, None));
        }
        // Desktop's reveal rule: formatting markers never reveal;
        // the caret's construct and a revealed line prefix do.
        let hidden =
            RevealRule::Desktop.marker_hidden(&span.style, &span.range, &reveal, &line_reveal);
        if !hidden {
            segs.push((span.range.clone(), Some(&span.style), None));
        } else if let Some(rep) = span.style.replace.as_deref() {
            segs.push((span.range.clone(), Some(&span.style), Some(rep)));
        } else if let Some(ch) = spans
            .get(k)
            .filter(|ch| span.style.escape && ch.range.start == span.range.end)
        {
            // A hidden escape paints its character in the backslash's place,
            // so a click before it lands before the whole escape.
            segs.push((
                span.range.start..ch.range.end,
                Some(&ch.style),
                Some(&line[ch.range.clone()]),
            ));
            pos = ch.range.end;
            k += 1;
            continue;
        }
        pos = span.range.end;
    }
    if pos < line.len() {
        segs.push((pos..line.len(), None, None));
    }

    let squiggle = UnderlineStyle {
        color: Some(hsla(0., 0.8, 0.55, 1.)),
        thickness: px(1.5),
        wavy: true,
    };
    let mut display = String::with_capacity(line.len());
    let mut runs: Vec<TextRun> = Vec::new();
    let mut map: Vec<usize> = Vec::with_capacity(line.len() + 1);
    for (src, style, replace) in &segs {
        // A replacement paints in the hidden marker's place: its bytes all map
        // back to the span's start (so caret/click math lands on the marker),
        // and it takes one run in the marker's own style.
        if let Some(rep) = replace {
            display.push_str(rep);
            map.extend(std::iter::repeat_n(src.start, rep.len()));
            runs.push(run_for(
                rep.len(),
                style.map(|s| (s, md)),
                base_font,
                base_color,
                None,
            ));
            continue;
        }
        display.push_str(&line[src.clone()]);
        map.extend(src.clone());
        // Split the segment at any diagnostic edges falling inside it, so the
        // covered pieces get a spell-check squiggle (W6 lines kept their markers
        // hidden but were dropping these underlines).
        let mut edges = vec![src.start, src.end];
        for d in diagnostics.iter().filter(|d| d.range.start < d.range.end) {
            for e in [d.range.start, d.range.end] {
                if e > src.start && e < src.end {
                    edges.push(e);
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        for w in edges.windows(2) {
            let (a, b) = (w[0], w[1]);
            let under = diagnostics
                .iter()
                .any(|d| d.range.start <= a && a < d.range.end);
            runs.push(run_for(
                b - a,
                style.map(|s| (s, md)),
                base_font,
                base_color,
                under.then_some(squiggle),
            ));
        }
    }
    map.push(line.len());
    (display, runs, map)
}

/// A color/font-neutral style, for tests and for widgets that need a style
/// before the host installs its theme.
pub(crate) fn search_style() -> SyntaxStyle {
    SyntaxStyle {
        marker: Hsla::default(),
        code: Hsla::default(),
        code_bg: Hsla::default(),
        link: Hsla::default(),
        quote: Hsla::default(),
        alert_note: Hsla::default(),
        alert_tip: Hsla::default(),
        alert_important: Hsla::default(),
        alert_warning: Hsla::default(),
        alert_caution: Hsla::default(),
        rule: Hsla::default(),
        mark_bg: Hsla::default(),
        popover_bg: Hsla::default(),
        popover_border: Hsla::default(),
        popover_fg: Hsla::default(),
        popover_text: 13.,
        popover_hover: Hsla::default(),
        popover_divider: Hsla::default(),
        popover_danger: Hsla::default(),
        control: Hsla::default(),
        on_control: Hsla::default(),
        mono: Font::default(),
    }
}

// Linkables (wiki/tag/url/bare-url) are shared with the reader
// (`mdoc_markdown::syntax`) — one grammar for clicks, hover cursors, and
// styling in every renderer.
pub(crate) use mdoc_markdown::syntax::{link_at, links};

/// One ATX heading of a document: its depth, its text without the `#`
/// markers, and the byte offset where its line starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub offset: usize,
}

/// The document's top-level ATX headings in order, skipping fenced code.
pub fn headings(content: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    // The open fence's character and length: a fence closes only with the
    // same character, at least as long, and nothing after it.
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0;
    for line in content.split('\n') {
        let start = offset;
        offset += line.len() + 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        let indent = line.len() - line.trim_start_matches(' ').len();
        let marker = line.trim_start_matches(' ');
        let run = |c: u8| marker.bytes().take_while(|b| *b == c).count();
        let opening = (indent < 4)
            .then(|| {
                b"`~".iter().map(|&c| (c, run(c))).find(|&(c, n)| {
                    // A backtick fence's info string has no backticks, so
                    // ```code``` on one line is inline code.
                    n >= 3 && (c != b'`' || !marker[n..].contains('`'))
                })
            })
            .flatten();
        match (fence, opening) {
            (None, Some(open)) => {
                fence = Some(open);
                continue;
            }
            (Some((c, n)), Some((d, m))) if c == d && m >= n && marker[m..].trim().is_empty() => {
                fence = None;
                continue;
            }
            (Some(_), _) => continue,
            (None, None) => {}
        }
        // Up to three spaces of indent; a space or tab after the markers.
        let level = marker.bytes().take_while(|b| *b == b'#').count();
        if indent > 3
            || !(1..=6).contains(&level)
            || !matches!(marker.as_bytes().get(level), None | Some(b' ' | b'\t'))
        {
            continue;
        }
        // A closing sequence (`## Title ##`) needs a space before it, so
        // `## C#` keeps its `#`.
        let rest = marker[level..].trim();
        let stripped = rest.trim_end_matches('#');
        let title =
            if stripped.len() < rest.len() && (stripped.is_empty() || stripped.ends_with(' ')) {
                stripped.trim_end()
            } else {
                rest
            };
        if !title.is_empty() {
            out.push(Heading {
                level: level as u8,
                title: title.to_owned(),
                offset: start,
            });
        }
    }
    out
}

/// [`heading_level`], also matching a heading behind a list marker
/// (`- ### Notes`, the outliner shape). Returns the depth plus the line's
/// indent when it's a LIST heading (`None` = a top-level heading) — list
/// headings fold by indent, not by heading boundaries.
pub(crate) fn line_heading_level(line: &str) -> Option<(u8, Option<usize>)> {
    if let Some(l) = heading_level(line) {
        return Some((l, None));
    }
    let p = list_prefix(line).map(|(p, ..)| p)?;
    let l = heading_level(&line[p..])?;
    Some((l, Some(line.len() - line.trim_start().len())))
}

/// Line ranges (heading line through section end) of collapsed heading
/// sections: `folded` holds the trimmed source lines of folded headings
/// (`## Goals`). A top-level section runs from its heading to the next
/// heading of the same or a higher level, fence-aware — mirrors
/// [`mdoc_markdown::syntax::extract_section`]. A LIST heading's section
/// (`- ### Notes`) is its indented children: it runs while lines sit deeper
/// than the heading's own indent (blank lines included). Every line matching
/// a folded key folds (duplicate headings fold together; the key is the line
/// text).
pub(crate) fn heading_fold_regions(
    content: &str,
    folded: &std::collections::HashSet<String>,
) -> Vec<Range<usize>> {
    if folded.is_empty() {
        return Vec::new();
    }
    let lines: Vec<&str> = content.split('\n').collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_start().starts_with("```") {
            in_fence = !in_fence;
            i += 1;
            continue;
        }
        let level = if in_fence {
            None
        } else {
            line_heading_level(lines[i])
        };
        match level {
            Some((l, list_indent)) if folded.contains(lines[i].trim()) => {
                let start = i;
                i += 1;
                while i < lines.len() {
                    if lines[i].trim_start().starts_with("```") {
                        in_fence = !in_fence;
                    } else if !in_fence {
                        let stop = match list_indent {
                            None => heading_level(lines[i]).is_some_and(|n| n <= l),
                            Some(ind) => !lines[i].trim().is_empty() && indent(lines[i]) <= ind,
                        };
                        if stop {
                            break;
                        }
                    }
                    i += 1;
                }
                out.push(start..i);
            }
            _ => i += 1,
        }
    }
    out
}

/// Byte length of a blockquote's leading marker — one or more `>` (GFM nesting),
/// each with an optional trailing space — if `line` is a blockquote. `None`
/// otherwise. The editor hides this marker (reveal-on-caret) and renders the line
/// with a muted color + a left border.
// Alert recognition is shared with the reader (`mdoc_markdown::syntax`) —
// what a marker IS lives in one place; this crate only decides how to paint
// it (hide the prefix, label + colored bar, reveal on caret).
pub(crate) use mdoc_markdown::syntax::{AlertKind, alert_prefix};

impl SyntaxStyle {
    /// The themed color for one alert kind.
    pub(crate) fn alert_color(&self, kind: AlertKind) -> Hsla {
        match kind {
            AlertKind::Note => self.alert_note,
            AlertKind::Tip => self.alert_tip,
            AlertKind::Important => self.alert_important,
            AlertKind::Warning => self.alert_warning,
            AlertKind::Caution => self.alert_caution,
        }
    }
}

/// Foldable-callout regions: for each alert whose marker carries a fold char
/// (`> [!NOTE]-` / `+`), the line range it spans (marker + its `>` continuation
/// lines, ending at a blank/non-quote line or the next alert marker) and
/// whether it's folded (`-`). Body lines of a folded region collapse in the
/// WYSIWYG view unless the caret is inside (reveal-on-caret).
pub(crate) fn alert_fold_regions(content: &str) -> Vec<(Range<usize>, bool)> {
    // `Some(fold)` when the line is an alert marker; fold = its fold char.
    fn marker_fold(line: &str) -> Option<Option<bool>> {
        let p = blockquote_prefix(line)?;
        alert_prefix(&line[p..]).map(|(_, _, fold)| fold)
    }
    let lines: Vec<&str> = content.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(Some(folded)) = marker_fold(lines[i]) {
            let start = i;
            i += 1;
            while i < lines.len()
                && blockquote_prefix(lines[i]).is_some()
                && marker_fold(lines[i]).is_none()
            {
                i += 1;
            }
            out.push((start..i, folded));
        } else {
            i += 1;
        }
    }
    out
}

/// Font-size multiplier for a line — larger for headings (matching the reading
/// view's scale), 1.0 for body text. Drives the editor's variable line heights.
/// A heading right after a list/task marker (`- ### Notes`) counts too, as
/// the span scan styles it.
pub(crate) fn line_scale(line: &str) -> f32 {
    let body = list_prefix(line).map_or(line, |(p, ..)| &line[p..]);
    match heading_level(body) {
        Some(1) => 1.75,
        Some(2) => 1.25,
        Some(3) => 1.0625,
        _ => 1.0,
    }
}

/// Fenced ` ```mermaid ` blocks: each entry is `(line_range, source)` — the line
/// range covering both fences (so it can collapse), and the diagram source (the
/// lines between the fences, joined). Used to render the block as a diagram.
pub(crate) fn mermaid_blocks(content: &str) -> Vec<(Range<usize>, String)> {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.starts_with("```") && t[3..].trim() == "mermaid" {
            let start = i;
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim_start().starts_with("```") {
                j += 1;
            }
            let source = lines[start + 1..j].join("\n");
            let end = (j + 1).min(lines.len()); // include the closing fence
            out.push((start..end, source));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Where one inline formula sits in a shaped line: the byte offset of its spacer in the DISPLAY
/// string (to position the painted image) and the SOURCE byte range of the `$…$` span (to
/// hit-test a click back to the formula and to target its edit/commit).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InlineMathPlace {
    pub display_off: usize,
    /// Byte length of the spacer. Needed to place the raster on an RTL row,
    /// where `display_off` is the spacer's RIGHT edge, not its left.
    pub len: usize,
    pub source: Range<usize>,
}

/// The sub-slice of `runs` covering display byte range `[lo, hi)`, clipping the runs that
/// straddle an edge. `runs` must tile the display in order (as `hidden_runs` emits them).
fn clip_runs(runs: &[TextRun], lo: usize, hi: usize) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut off = 0;
    for r in runs {
        let (s, e) = (off, off + r.len);
        off = e;
        let (cs, ce) = (s.max(lo), e.min(hi));
        if cs < ce {
            out.push(TextRun {
                len: ce - cs,
                ..r.clone()
            });
        }
    }
    out
}

/// Replace each inline formula's `$…$` glyphs with an invisible spacer the caller paints the
/// typeset image over. Takes `hidden_runs` output (`display`, `runs`, `map` — the display→source
/// byte map of length `display.len() + 1`) and the line's `formulas` as `(source range, spacer
/// width in spaces)`, sorted by source start and non-overlapping. Returns the rewritten
/// `display` / `runs` / `map` plus each formula's placement. The spacer borrows `gap`'s font/
/// color (its glyphs are spaces, so only the advance matters) and maps back to the span start,
/// so a click on it lands the caret at the formula (which then reveals raw source / opens the
/// editor).
pub(crate) fn splice_inline_math(
    display: &str,
    runs: &[TextRun],
    map: &[usize],
    formulas: &[(Range<usize>, usize)],
    gap: &TextRun,
) -> (String, Vec<TextRun>, Vec<usize>, Vec<InlineMathPlace>) {
    let mut nd = String::with_capacity(display.len());
    let mut nm: Vec<usize> = Vec::with_capacity(map.len());
    let mut nr: Vec<TextRun> = Vec::new();
    let mut places = Vec::new();
    let mut cursor = 0; // display byte offset consumed so far
    for (src, n) in formulas {
        // The display range covering this span: first display offset reaching the span's
        // start, up to the first reaching its end (`map` is monotonic non-decreasing).
        let d0 = map
            .iter()
            .position(|&s| s >= src.start)
            .unwrap_or(display.len());
        let d1 = map
            .iter()
            .position(|&s| s >= src.end)
            .unwrap_or(display.len());
        if d0 < cursor {
            continue; // overlapping / out-of-order formula — skip defensively
        }
        // Verbatim text before the formula.
        nd.push_str(&display[cursor..d0]);
        nm.extend_from_slice(&map[cursor..d0]);
        nr.extend(clip_runs(runs, cursor, d0));
        // The spacer, mapped back to the span start.
        places.push(InlineMathPlace {
            display_off: nd.len(),
            len: *n,
            source: src.clone(),
        });
        let src_at = map.get(d0).copied().unwrap_or(src.start);
        for _ in 0..*n {
            nd.push(' ');
        }
        nm.extend(std::iter::repeat_n(src_at, *n));
        nr.push(TextRun {
            len: *n,
            ..gap.clone()
        });
        cursor = d1;
    }
    // Tail after the last formula.
    nd.push_str(&display[cursor..]);
    nm.extend_from_slice(&map[cursor..display.len()]);
    nr.extend(clip_runs(runs, cursor, display.len()));
    nm.push(*map.last().unwrap_or(&0)); // final source-end sentinel
    (nd, nr, nm, places)
}

/// Draw each name's `wording` in place of its source bytes. Takes
/// `hidden_runs` output (`display`, `runs`, `map`, the display→source byte map
/// of length `display.len() + 1`) and the line's names as `(line-local source
/// range, wording)`, sorted and non-overlapping. The wording takes the style
/// of the run it replaces; its bytes map to the name's start, and the byte
/// after it to the name's end, so the caret lands on either edge of the name
/// and never inside it.
pub(crate) fn splice_names(
    display: &str,
    runs: &[TextRun],
    map: &[usize],
    names: &[(Range<usize>, SharedString)],
) -> (String, Vec<TextRun>, Vec<usize>) {
    let mut nd = String::with_capacity(display.len());
    let mut nm: Vec<usize> = Vec::with_capacity(map.len());
    let mut nr: Vec<TextRun> = Vec::new();
    let mut cursor = 0;
    for (src, wording) in names {
        let d0 = map
            .iter()
            .position(|&s| s >= src.start)
            .unwrap_or(display.len())
            .min(display.len());
        let d1 = map
            .iter()
            .position(|&s| s >= src.end)
            .unwrap_or(display.len())
            .min(display.len());
        if d0 < cursor || d1 < d0 || wording.is_empty() {
            continue;
        }
        nd.push_str(&display[cursor..d0]);
        nm.extend_from_slice(&map[cursor..d0]);
        nr.extend(clip_runs(runs, cursor, d0));
        // The style of the name's first drawn glyph (or the one before an
        // empty drawing), so bold and italic carry over.
        let style = clip_runs(runs, d0, (d0 + 1).max(d1).min(display.len()))
            .into_iter()
            .next()
            .or_else(|| runs.last().cloned());
        let Some(style) = style else {
            cursor = d0;
            continue;
        };
        let start = map.get(d0).copied().unwrap_or(src.start).min(src.start);
        nd.push_str(wording);
        nm.extend(std::iter::repeat_n(start, wording.len()));
        nr.push(TextRun {
            len: wording.len(),
            ..style
        });
        cursor = d1;
    }
    nd.push_str(&display[cursor..]);
    nm.extend_from_slice(&map[cursor..display.len()]);
    nr.extend(clip_runs(runs, cursor, display.len()));
    nm.push(*map.last().unwrap_or(&0));
    (nd, nr, nm)
}
