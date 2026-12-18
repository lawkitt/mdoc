//! The phones' reveal rule: which hidden Markdown markers show around the
//! caret or a selection in live preview. Desktop shows none
//! ([`crate::hidden`]).
//!
//! Every marker span (`**`, `[`, `](url)`, `#`, `>`, a list bullet, …) is
//! hidden on a line the caret is not on. The construct the caret touches
//! shows all its markers; the line prefix shows anywhere on the caret's line.
//! A selection reveals every marker on the lines it touches.

use std::ops::Range;

use mdoc_markdown::lines::{blockquote_prefix, heading_level, list_prefix, task_prefix};
use mdoc_markdown::spans::{Span, scan};
use mdoc_markdown::syntax::alert_prefix;

/// The maximal run of adjacent spans (a markdown construct: its markers + body)
/// containing source byte `c`, or an empty range when `c` is in plain text.
/// `spans` must be sorted by `range.start` and non-overlapping. Used to reveal
/// only the construct the caret sits in (#5).
fn construct_at(spans: &[Span], c: usize) -> Range<usize> {
    let mut i = 0;
    while i < spans.len() {
        let start = spans[i].range.start;
        let mut end = spans[i].range.end;
        let mut j = i + 1;
        while j < spans.len() && spans[j].range.start == end {
            end = spans[j].range.end;
            j += 1;
        }
        if start <= c && c <= end {
            return start..end;
        }
        i = j;
    }
    0..0
}

/// The caret's construct: the run of adjacent spans holding column
/// `caret_col` of `line` (see [`construct_at`]). Only the inline constructs
/// of the line's body count: a heading styles its whole body, which would
/// otherwise merge every construct on the line into one, and the prefix
/// shows by its own rule.
fn caret_construct(line: &str, caret_col: usize, prefix_len: usize) -> Range<usize> {
    let Some(col) = caret_col.checked_sub(prefix_len) else {
        return 0..0;
    };
    let mut body = scan(&line[prefix_len..]);
    body.sort_by_key(|s| s.range.start);
    let r = construct_at(&body, col);
    if r.is_empty() {
        0..0
    } else {
        r.start + prefix_len..r.end + prefix_len
    }
}

/// The byte length of a line's prefix: a task, list or quote marker (with an
/// alert's `[!KIND]` token, fold char and space), or a heading's hashes with
/// their space.
pub fn line_prefix_len(line: &str) -> Option<usize> {
    task_prefix(line)
        .map(|(l, ..)| l)
        .or_else(|| list_prefix(line).map(|(l, ..)| l))
        .or_else(|| {
            let quote = blockquote_prefix(line)?;
            Some(quote + alert_prefix(&line[quote..]).map_or(0, |(_, len, _)| len))
        })
        .or_else(|| {
            heading_level(line).map(|n| {
                let n = n as usize;
                n + usize::from(line[n..].starts_with(' '))
            })
        })
}

/// The marker ranges of `source` that show for `selection`, in source byte offsets, sorted. Every other marker span is hidden. Only lines
/// the caret or selection touches reveal anything.
pub fn visible_markers(source: &str, selection: Range<usize>) -> Vec<Range<usize>> {
    let (lo, hi) = (
        selection.start.min(selection.end).min(source.len()),
        selection.start.max(selection.end).min(source.len()),
    );
    let collapsed = lo == hi;
    let mut out = Vec::new();
    let mut line_start = source[..lo].rfind('\n').map_or(0, |i| i + 1);
    loop {
        let line_end = source[line_start..]
            .find('\n')
            .map_or(source.len(), |i| line_start + i);
        let line = &source[line_start..line_end];
        let caret_col = collapsed.then(|| lo - line_start);
        let mut spans = scan(line);
        spans.sort_by_key(|s| s.range.start);
        let prefix_len = line_prefix_len(line).unwrap_or(0).min(line.len());
        let construct = caret_col.map_or(0..0, |c| caret_construct(line, c, prefix_len));
        out.extend(
            spans
                .iter()
                .filter(|s| s.style.hide)
                .filter(|s| {
                    !collapsed
                        || s.range.end <= prefix_len
                        || (construct.start <= s.range.start && s.range.end <= construct.end)
                })
                .map(|s| line_start + s.range.start..line_start + s.range.end),
        );
        if line_end >= hi || line_end >= source.len() {
            break;
        }
        line_start = line_end + 1;
    }
    out
}
