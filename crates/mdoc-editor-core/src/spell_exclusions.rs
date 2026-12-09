//! Source ranges a spell checker should skip, from the editor's own Markdown
//! recognition: code, math, link/image targets and other hidden
//! syntax, and raw HTML tags. Using the same scanner as rendering keeps the
//! checker from disagreeing with what the user sees as prose.

use std::ops::Range;

use mdoc_markdown::{spans, tables};

use crate::markdown;

/// Byte ranges of `source` that are not prose: fenced code blocks (with their
/// fences), math, table style markers, image lines, inline code, inline images
/// and math, hidden Markdown syntax (link targets, markers, entities) and raw
/// HTML tags. Sorted by start; may touch but carry no prose.
pub fn spell_exclusions(source: &str) -> Vec<Range<usize>> {
    let lines = line_ranges(source);
    let mut whole = vec![false; lines.len()];
    for region in markdown::math_regions(source) {
        for row in region.range.chain(region.marker_line) {
            if let Some(slot) = whole.get_mut(row) {
                *slot = true;
            }
        }
    }
    for region in tables::table_regions(source) {
        if let Some(slot) = region.marker_line.and_then(|row| whole.get_mut(row)) {
            *slot = true;
        }
    }

    let mut out = Vec::new();
    let mut row = 0;
    while row < lines.len() {
        let line = lines[row].clone();
        let text = &source[line.clone()];
        if text.trim_start().starts_with("```") {
            // The fence, its body and the closing fence (or the rest of the file).
            let mut end = row + 1;
            while end < lines.len() && !source[lines[end].clone()].trim_start().starts_with("```") {
                end += 1;
            }
            let last = lines[end.min(lines.len() - 1)].end;
            out.push(line.start..last);
            row = end + 1;
            continue;
        }
        if whole[row] || markdown::image_line(text).is_some() || markdown::image_row(text).is_some()
        {
            out.push(line);
            row += 1;
            continue;
        }
        for span in markdown::semantic_spans_with(source, line.start, line.end) {
            if span.code || span.hidden || span.replacement {
                out.push(span.range);
            }
        }
        let local = spans::inline_image_spans(text)
            .into_iter()
            .map(|(full, _)| full)
            .chain(markdown::inline_math_spans(text))
            .chain(html_tags(text));
        out.extend(local.map(|r| line.start + r.start..line.start + r.end));
        row += 1;
    }
    out.sort_by_key(|r| (r.start, r.end));
    out
}

/// Line ranges without their `\n` (or `\r\n`).
fn line_ranges(source: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let body = line.trim_end_matches('\n').trim_end_matches('\r');
        out.push(start..start + body.len());
        start += line.len();
    }
    if source.is_empty() || source.ends_with('\n') {
        out.push(start..start);
    }
    out
}

/// `<tag …>`, `</tag>` and `<!-- … -->` on one line.
fn html_tags(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes
                .get(i + 1)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/' || *b == b'!')
        {
            let close = if line[i..].starts_with("<!--") {
                line[i..].find("-->").map(|e| i + e + 3)
            } else {
                line[i..].find('>').map(|e| i + e + 1)
            };
            if let Some(end) = close {
                out.push(i..end);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}
