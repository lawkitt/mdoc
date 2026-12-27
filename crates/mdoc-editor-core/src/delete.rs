//! ⌫ and ⌦ at block boundaries.

use std::ops::Range;

use mdoc_markdown::lines::blockquote_prefix;

use crate::text::{line_end, line_starts, row_col};
use crate::{Blocks, hidden};

/// What `range`, a deletion from a line's end to the start of a later one,
/// removes: that line joins without its hidden mark ("1. a" and "2. b" are
/// "1. ab").
pub fn joined(source: &str, blocks: Blocks, range: Range<usize>) -> Range<usize> {
    let (below, col) = row_col(source, range.end);
    match col > 0 || range.start == 0 || source[..range.start].ends_with('\n') {
        true => range,
        false => range.start..range.end + hidden::prefix_len(source, blocks, below),
    }
}

/// What ⌫ at the body start of `row` (or ⌦, with `forward`, at its end)
/// removes around a paragraph break: the range and where the
/// caret lands. Across one blank line the two paragraphs join, undoing
/// Enter. In a quote the blank line is a bare `>` and the next row's
/// prefix goes too; extra bare `>` rows go one at a time, as plain blank
/// rows already do. `None` outside that shape, across differing quote
/// depths, or where newlines are literal or structural (code, math,
/// tables).
pub fn break_delete_range(
    source: &str,
    blocks: Blocks,
    row: usize,
    forward: bool,
) -> Option<(Range<usize>, usize)> {
    let (above, below) = if forward {
        (row, row + 2)
    } else {
        (row.checked_sub(2)?, row)
    };
    let mid = above + 1;
    let starts = line_starts(source);
    let line = |r: usize| Some(&source[*starts.get(r)?..line_end(source, r)]);
    let prefix = |r: usize| line(r).and_then(blockquote_prefix);
    let depth = |r: usize| {
        line(r).map(|l| prefix(r).map(|p| l[..p].bytes().filter(|&b| b == b'>').count()))
    };
    if depth(below)? != depth(mid)? || depth(above)? != depth(mid)? {
        return None;
    }
    let blank = |r: usize| line(r).is_some_and(|l| l[prefix(r).unwrap_or(0)..].trim().is_empty());
    let structural = |r: usize| blocks.row_is_literal(source, r) || blocks.row_in_table(r);
    if !blank(mid) || [above, mid, below].into_iter().any(structural) {
        return None;
    }
    let quoted = prefix(mid).is_some();
    let far = if forward { below } else { above };
    if blank(far) {
        // An extra blank row: plain ones delete as ordinary newlines.
        if !quoted {
            return None;
        }
        let range = starts[mid]..starts[mid + 1];
        let caret = if forward {
            line_end(source, row)
        } else {
            starts[mid] + prefix(below).unwrap_or(0)
        };
        return Some((range, caret));
    }
    let range = line_end(source, above)..starts[below] + prefix(below).unwrap_or(0);
    Some((range.clone(), range.start))
}
