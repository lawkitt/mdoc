//! GFM table recognition: regions, rows, cells and column alignment, plus
//! the `<!-- table:STYLE -->` marker line above a table.

use std::ops::Range;

use crate::spans::is_backslash_escaped;
use crate::syntax::{TableStyle, base_direction, table_col_widths, table_style_marker};

/// Per-column text alignment of a GFM table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A detected GFM table region: the half-open range of logical line indices it
/// spans (header, separator, then body rows) and its per-column alignment, plus
/// an optional `<!-- table:STYLE -->` marker line directly above it.
#[derive(Clone, Debug)]
pub struct TableRegion {
    pub lines: Range<usize>,
    pub aligns: Vec<Align>,
    pub style: TableStyle,
    /// Index of the style-marker comment line above the header, if present — the
    /// editor hides it (revealed only when the caret lands on it).
    pub marker_line: Option<usize>,
    /// Explicit column widths (logical px) from the marker's `cols=` attribute
    /// — written by drag-to-resize; `None` = content-measured.
    pub col_widths_attr: Option<Vec<f32>>,
    /// The table reads right-to-left (#66), so its grid hugs the note column's
    /// RIGHT edge with the 22px gutter on the other side — the reader's
    /// `.mr(22).ml_auto()`. Column ORDER is not mirrored.
    pub rtl: bool,
}

/// Detect GFM table regions in `content` (W4c). A region is a row line (trimmed
/// text starts with `|`) immediately followed by a separator row
/// (`| --- | :--: |`), then any further row lines. Returns regions in order.
pub fn table_regions(content: &str) -> Vec<TableRegion> {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        if is_table_row(lines[i])
            && let Some(aligns) = separator_aligns(lines[i + 1])
        {
            let start = i;
            let mut end = i + 2; // header + separator
            // Stop before a new table jammed directly below: a row that is itself
            // immediately followed by a `|---|` separator is the next table's
            // header, not a body row of this one — otherwise adjacent tables (no
            // blank line between) merge into one grid and the second separator
            // shows up as `---` cells.
            while end < lines.len()
                && is_table_row(lines[end])
                && separator_aligns(lines.get(end + 1).copied().unwrap_or("")).is_none()
            {
                end += 1;
            }
            // A `<!-- table:STYLE -->` comment on the line directly above sets the
            // table's visual style (and is hidden by the editor).
            let (style, marker_line) = match start
                .checked_sub(1)
                .map(|m| (m, table_style_marker(lines[m])))
            {
                Some((m, Some(s))) => (s, Some(m)),
                _ => (TableStyle::Grid, None),
            };
            let col_widths_attr = marker_line.and_then(|m| table_col_widths(lines[m]));
            // Writing direction of the whole table (#66) — the reader runs
            // `base_direction` over the table's byte span, so join the region's
            // lines and ask the same question: the first strong character
            // anywhere in the table decides (pipes, dashes and digits are
            // neutral under UAX #9). Once per scan, not per frame.
            let rtl = base_direction(&lines[start..end].join("\n")).is_rtl();
            out.push(TableRegion {
                lines: start..end,
                aligns,
                style,
                marker_line,
                col_widths_attr,
                rtl,
            });
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// A table row is a line whose trimmed text starts with `|`.
pub fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// Split a `| a | b |` row into trimmed cell strings (the bounding pipes drop the
/// empty leading/trailing cells they'd otherwise create).
pub fn table_cells(line: &str) -> Vec<&str> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    split_unescaped_pipes(t).map(str::trim).collect()
}

/// Split `s` at its UNESCAPED `|` bytes — a `\|` (odd run of preceding
/// backslashes) is literal cell content per GFM, not a cell separator. The
/// escape stays in the returned slices (cells are verbatim source), so cell
/// ranges and caret math keep their exact source mapping, and a rewrite that
/// re-joins the cells round-trips the escape.
fn split_unescaped_pipes(s: &str) -> impl Iterator<Item = &str> {
    let b = s.as_bytes();
    let mut cuts = vec![0usize];
    for (i, &c) in b.iter().enumerate() {
        if c == b'|' && !is_backslash_escaped(b, i) {
            cuts.push(i + 1);
        }
    }
    cuts.push(s.len() + 1);
    (0..cuts.len() - 1).map(move |k| &s[cuts[k]..cuts[k + 1] - 1])
}

/// The byte range of each cell's *trimmed content* within `line` (line-local), in
/// the same order as [`table_cells`]. Lets the editor place the caret inside a
/// rendered cell and hit-test a click back to a source offset. An empty cell is a
/// zero-width range at its content position.
pub fn table_cell_ranges(line: &str) -> Vec<Range<usize>> {
    let (Some(first), Some(last)) = (line.find('|'), line.rfind('|')) else {
        return Vec::new();
    };
    if last <= first {
        return Vec::new();
    }
    let base = first + 1; // start of the inter-pipe region in `line`
    let inner = &line[base..last];
    let mut out = Vec::new();
    let mut seg = 0; // offset of the current cell within `inner`
    for piece in split_unescaped_pipes(inner) {
        let lead = piece.len() - piece.trim_start().len();
        let trail = piece.len() - piece.trim_end().len();
        let start = base + seg + lead;
        out.push(start..(base + seg + piece.len() - trail).max(start));
        seg += piece.len() + 1; // + the `|`
    }
    out
}

/// Each cell's whole span between its pipes, line-local, in the order of
/// [`table_cell_ranges`]: the cell's content with its spaces, where typing
/// in the cell stays in the cell. A row left without its closing
/// pipe (`| a | b`) ends with the text after its last pipe, when there is
/// some.
pub fn table_cell_spans(line: &str) -> Vec<Range<usize>> {
    let (Some(first), Some(last)) = (line.find('|'), line.rfind('|')) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if last > first {
        let base = first + 1;
        let mut seg = 0;
        for piece in split_unescaped_pipes(&line[base..last]) {
            out.push(base + seg..base + seg + piece.len());
            seg += piece.len() + 1;
        }
    }
    if !line[last + 1..].trim().is_empty() {
        out.push(last + 1..line.len());
    }
    out
}

/// Byte ranges of the `<br>`, `<br/>` and `<br />` tags (any case) in a table
/// cell: converted DOCX tables break cell lines with them. A tag
/// inside a code span or after a backslash is literal text, not a break.
pub fn table_cell_breaks(content: &str) -> Vec<Range<usize>> {
    let b = content.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            // An escaped character is literal.
            b'\\' => i += 2,
            // A code span runs to the next backtick run of the same length;
            // an unmatched run is literal backticks (CommonMark).
            b'`' => {
                let run = b[i..].iter().take_while(|&&c| c == b'`').count();
                let fence = &content[i..i + run];
                let mut at = i + run;
                let mut close = None;
                while let Some(rel) = content[at..].find(fence) {
                    let start = at + rel;
                    let len = b[start..].iter().take_while(|&&c| c == b'`').count();
                    if len == run {
                        close = Some(start + run);
                        break;
                    }
                    at = start + len;
                }
                i = close.unwrap_or(i + run);
            }
            b'<' => {
                let tag = |len: usize| {
                    b.get(i..i + len)
                        .is_some_and(|t| t[1..3].eq_ignore_ascii_case(b"br"))
                };
                let len = [4, 5, 6].into_iter().find(|&len| {
                    tag(len)
                        && match len {
                            4 => b[i + 3] == b'>',
                            5 => &b[i + 3..i + 5] == b"/>",
                            _ => &b[i + 3..i + 6] == b" />",
                        }
                });
                match len {
                    Some(len) => {
                        out.push(i..i + len);
                        i += len;
                    }
                    None => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// If `line` is a table separator row (every cell is dashes with optional
/// alignment colons), return its per-column alignment, else `None`.
fn separator_aligns(line: &str) -> Option<Vec<Align>> {
    if !is_table_row(line) {
        return None;
    }
    let cells = table_cells(line);
    if cells.is_empty() {
        return None;
    }
    cells
        .iter()
        .map(|c| {
            let left = c.starts_with(':');
            let right = c.ends_with(':');
            let dashes = c.trim_matches(':');
            (!dashes.is_empty() && dashes.bytes().all(|b| b == b'-')).then_some(
                match (left, right) {
                    (true, true) => Align::Center,
                    (false, true) => Align::Right,
                    _ => Align::Left,
                },
            )
        })
        .collect()
}

/// Whether a table row is the Markdown alignment/separator row. Search treats
/// it as structural chrome, just as the WYSIWYG table renderer does.
pub fn is_table_separator(line: &str) -> bool {
    separator_aligns(line).is_some()
}
