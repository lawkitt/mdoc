//! Editing a rendered line whose Markdown marks never show. An edit works on
//! what is seen: it never cuts one mark of a pair, the backslash off an
//! escape, or a line's prefix in two, so no mark turns up as literal text.

use std::ops::Range;

use mdoc_markdown::lines::{
    blockquote_prefix, heading_level, list_prefix, task_prefix, thematic_break,
};
use mdoc_markdown::spans::{inline_image_spans, scan};
use mdoc_markdown::tables::{table_cell_breaks, table_cell_ranges};

use crate::blocks::Blocks;
use crate::markdown::fmt_marker_pairs;
use crate::reveal::line_prefix_len;
use crate::text::{
    line_end, line_starts, next_boundary, previous_boundary, row_col, trailing_backslashes,
};

type Pair = (Range<usize>, Range<usize>);

/// One edit, and the caret after it, in bytes into `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

/// What ⌫ or ⌦ does where something hidden is beside the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deletion {
    /// Remove this, through [`replace`].
    Range(Range<usize>),
    /// Only move the caret: a hidden fence is in the way.
    Caret(usize),
    /// The caret is at the start of a heading, item, quote or code block:
    /// its mark goes, or a nested item moves out one level.
    Unmark,
}

/// Row `row`'s start and text.
fn line<'a>(source: &'a str, starts: &[usize], row: usize) -> (usize, &'a str) {
    let start = starts[row];
    let end = starts.get(row + 1).map_or(source.len(), |s| s - 1);
    (start, &source[start..end])
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// Row `row` holds its text as it is: code, a fence or display math.
fn is_plain(blocks: Blocks, row: usize, line: &str) -> bool {
    blocks.in_fence(row) || is_fence(line) || blocks.math_at(row).is_some()
}

/// What is hidden inside a line, in document offsets.
#[derive(Default)]
struct Marks {
    /// The two marks around formatted text and a link's text.
    pairs: Vec<Pair>,
    /// Source that shows as one thing: an escape, an entity, a footnote's
    /// number, an inline image.
    atoms: Vec<Range<usize>>,
}

impl Marks {
    fn add(&mut self, source: &str, blocks: Blocks, starts: &[usize], row: usize) {
        let (start, line) = line(source, starts, row);
        if is_plain(blocks, row, line) {
            return;
        }
        let mut pairs = fmt_marker_pairs(line);
        let mut atoms: Vec<Range<usize>> = inline_image_spans(line)
            .into_iter()
            .map(|(all, _)| all)
            .collect();
        let mut spans = scan(line);
        spans.sort_by_key(|span| span.range.start);
        let mut bracket = None;
        for span in spans.into_iter().filter(|span| span.style.hide) {
            let (from, to) = (span.range.start, span.range.end);
            match &line[span.range.clone()] {
                _ if span.style.replace.is_some() => atoms.push(from..to),
                _ if span.style.escape => atoms.push(from..next_boundary(line, to)),
                "^" if line[..from].ends_with('[') => {
                    let close = line[to..].find(']').map_or(to, |i| to + i + 1);
                    atoms.push(from - 1..close);
                }
                "[" => bracket = Some(from..to),
                close if close.starts_with("](") || close.starts_with("][") => {
                    pairs.extend(bracket.take().map(|open| (open, from..to)));
                }
                _ => {}
            }
        }
        pairs.sort_by_key(|(open, _)| open.start);
        let shift = |r: Range<usize>| r.start + start..r.end + start;
        self.pairs
            .extend(pairs.into_iter().map(|(o, c)| (shift(o), shift(c))));
        self.atoms.extend(atoms.into_iter().map(shift));
    }

    fn of_row(source: &str, blocks: Blocks, row: usize) -> Self {
        let mut marks = Self::default();
        marks.add(source, blocks, &line_starts(source), row);
        marks
    }
}

/// Row `row`'s hidden prefix: a heading's `#`, an item's or a quote's mark.
/// Zero in code, math and tables.
pub fn prefix_len(source: &str, blocks: Blocks, row: usize) -> usize {
    let (_, line) = line(source, &line_starts(source), row);
    if is_plain(blocks, row, line) || blocks.row_in_table(row) {
        return 0;
    }
    let len = line_prefix_len(line).unwrap_or(0);
    // A heading inside an item or a quote.
    let inner = (len > 0)
        .then(|| heading_level(&line[len..]))
        .flatten()
        .map_or(0, |level| level as usize + 1);
    (len + inner).min(line.len())
}

/// Whether row `row` shows nothing a caret can rest on: a code fence, a
/// divider, a table's `|---|` line or a table or math style comment.
pub fn is_unseated(source: &str, blocks: Blocks, row: usize) -> bool {
    let (_, text) = line(source, &line_starts(source), row);
    is_fence(text)
        || (!is_plain(blocks, row, text) && !blocks.row_in_table(row) && thematic_break(text))
        || (blocks.row_in_table(row) && !blocks.row_in_table_cell(row))
        || blocks.tables.iter().any(|t| t.marker_line == Some(row))
        || blocks.math.iter().any(|m| m.marker_line == Some(row))
}

/// `offset`, moved to where a caret can rest: out of a line's hidden prefix,
/// and off a line that shows nothing, onwards (`forward`) or back.
pub fn seat(source: &str, blocks: Blocks, offset: usize, forward: bool) -> usize {
    let (row, col) = row_col(source, offset);
    if !is_unseated(source, blocks, row) {
        return offset + prefix_len(source, blocks, row).saturating_sub(col);
    }
    let starts = line_starts(source);
    let seated = |row: &usize| !is_unseated(source, blocks, *row);
    let below = || {
        let row = (row + 1..starts.len()).find(seated)?;
        Some(starts[row] + prefix_len(source, blocks, row))
    };
    let above = || Some(line_end(source, (0..row).rev().find(seated)?));
    if forward {
        below().or_else(above)
    } else {
        above().or_else(below)
    }
    .unwrap_or(offset)
}

/// `offset`, beside the marks that end formatted text, moved to where typing
/// goes on as expected: inside bold, italic, underlined or struck text, but
/// outside code and links, which end where they end.
pub fn settled(source: &str, blocks: Blocks, offset: usize) -> usize {
    let (row, _) = row_col(source, offset);
    let pairs = Marks::of_row(source, blocks, row).pairs;
    let closes = || pairs.iter().map(|(_, close)| close);
    let mut at = offset;
    while let Some(close) = closes().find(|close| close.end == at) {
        at = close.start;
    }
    let mut settled = at;
    while let Some(close) = closes().find(|close| close.start == at) {
        at = close.end;
        if source[close.clone()].starts_with(['`', ']']) {
            settled = at;
        }
    }
    settled
}

/// `offset`, moved to the start (`back`) or end of its row's text when only
/// hidden marks lie between.
pub fn seen_edge(source: &str, blocks: Blocks, offset: usize, back: bool) -> usize {
    let (row, col) = row_col(source, offset);
    let pairs = Marks::of_row(source, blocks, row).pairs;
    let marks = || pairs.iter().flat_map(|(open, close)| [open, close]);
    let mut at = offset;
    while let Some(mark) = marks().find(|m| if back { m.end == at } else { m.start == at }) {
        at = if back { mark.start } else { mark.end };
    }
    let edge = if back {
        offset - col + prefix_len(source, blocks, row)
    } else {
        line_end(source, row)
    };
    if at == edge { edge } else { offset }
}

/// What `range` hides, in source order, each with what shows in its place:
/// marks, fences and style comments go, a list keeps its markers, and a
/// table's cells are parted by tabs.
pub fn unseen(source: &str, blocks: Blocks, range: Range<usize>) -> Edits {
    let starts = line_starts(source);
    let mut cuts: Edits = Vec::new();
    for row in row_col(source, range.start).0..=row_col(source, range.end).0 {
        let (start, text) = line(source, &starts, row);
        let end = start + text.len();
        let mut cut = |from: usize, to: usize, shown: &str| {
            let cut = from.max(range.start)..to.min(range.end);
            if cut.start < cut.end {
                cuts.push((cut, shown.to_string()));
            }
        };
        let marker = blocks.tables.iter().any(|t| t.marker_line == Some(row))
            || blocks.math.iter().any(|m| m.marker_line == Some(row));
        let table = blocks.row_in_table(row);
        if is_fence(text) || marker || (table && !blocks.row_in_table_cell(row)) {
            // With its line break: the last line has only the one above.
            if end < source.len() {
                cut(start, end + 1, "");
            } else {
                cut(start.saturating_sub(1), end, "");
            }
            continue;
        }
        if is_plain(blocks, row, text) {
            continue;
        }
        if table {
            let mut at = 0;
            for (i, cell) in table_cell_ranges(text).into_iter().enumerate() {
                cut(
                    start + at,
                    start + cell.start,
                    if i == 0 { "" } else { "\t" },
                );
                for br in table_cell_breaks(&text[cell.clone()]) {
                    let from = start + cell.start;
                    cut(from + br.start, from + br.end, " ");
                }
                at = cell.end;
            }
            cut(start + at, end, "");
        } else {
            let prefix = prefix_len(source, blocks, row);
            let list = list_prefix(text).map_or(0, |(len, ..)| len);
            let list = task_prefix(text).map_or(list, |(len, ..)| len);
            cut(start + list.min(prefix), start + prefix, "");
            if hard_break(text) {
                cut(end - 1, end, "");
            }
        }
        let Marks { pairs, atoms } = Marks::of_row(source, blocks, row);
        for (open, close) in pairs {
            cut(open.start, open.end, "");
            cut(close.start, close.end, "");
        }
        for atom in atoms
            .into_iter()
            .filter(|a| range.start <= a.start && a.end <= range.end)
        {
            let written = &source[atom.clone()];
            let decoded = scan(written)
                .into_iter()
                .find_map(|span| span.style.replace);
            let shown = match written.as_bytes()[0] {
                b'\\' => &written[1..],
                b'!' => written[2..].split(']').next().unwrap_or_default(),
                _ => decoded.as_deref().unwrap_or(written),
            };
            cut(atom.start, atom.end, shown);
        }
    }
    cuts.sort_by_key(|(cut, _)| (cut.start, std::cmp::Reverse(cut.end)));
    let mut end = 0;
    cuts.retain(|(cut, _)| {
        let apart = cut.start >= end;
        end = end.max(cut.end);
        apart
    });
    cuts
}

/// `words`, a name as Markdown writes it, as they read on one line: no marks,
/// and a line end or `<br>` is a space. A hyphen at a line end stays where a
/// capital or another hyphen follows it in the word: "Barrow-in-Furness", but
/// "Whitlock".
pub fn on_one_line(words: &str) -> String {
    // After a word, so no mark of a block starts the line.
    let mut line = String::from("x ");
    for (row, text) in words.lines().enumerate() {
        if row == 0 {
            line.push_str(text);
            continue;
        }
        let text = text.trim_start();
        let quote = blockquote_prefix(text).unwrap_or(0);
        if hard_break(&line) {
            line.pop();
        }
        let text = text[quote..].trim_start();
        if !line.ends_with('-') {
            line.truncate(line.trim_end().len());
            line.push(' ');
        } else if text.starts_with(char::is_lowercase)
            && line[..line.len() - 1].ends_with(char::is_alphabetic)
            && !(text.split(char::is_whitespace).next()).is_some_and(|word| word.contains('-'))
        {
            line.pop();
        }
        line.push_str(text);
    }
    for tag in table_cell_breaks(&line).into_iter().rev() {
        line.replace_range(tag, " ");
    }
    let shown = 2..line.len();
    let mut out = line.clone();
    let blocks = Blocks {
        fence_odd: &[],
        math: &[],
        tables: &[],
    };
    for (cut, text) in unseen(&line, blocks, shown).into_iter().rev() {
        out.replace_range(cut, &text);
    }
    // An encoded line end is one too.
    out[2..].replace(['\n', '\r'], " ")
}

/// The divider next to row `row` with only blank lines between, and those
/// lines: ⌫ at the start of the row, or ⌦ at its end, takes it away.
pub fn divider_beside(
    source: &str,
    blocks: Blocks,
    row: usize,
    back: bool,
) -> Option<Range<usize>> {
    let starts = line_starts(source);
    let blank = |row: &usize| !line(source, &starts, *row).1.trim().is_empty();
    let beside = if back {
        (0..row).rev().find(blank)?
    } else {
        (row + 1..starts.len()).find(blank)?
    };
    let text = line(source, &starts, beside).1;
    if is_plain(blocks, beside, text) || !thematic_break(text) || blocks.row_in_table(beside) {
        return None;
    }
    // The blank lines on the far side stay and part the blocks.
    Some(if back {
        starts[beside]..starts[row]
    } else {
        line_end(source, row)..line_end(source, beside)
    })
}

/// Replace `range` with `new`, keeping what is hidden whole.
///
/// - A pair with one mark in `range` keeps that mark; one left empty goes.
/// - A new line inside bold text or a link ends it and starts it again.
/// - A line joined to the one above loses its prefix.
/// - A code block that loses one fence loses the other, or keeps its end.
pub fn replace(source: &str, blocks: Blocks, range: Range<usize>, new: &str) -> Replacement {
    let starts = line_starts(source);
    let (mut s, mut e) = (range.start, range.end);
    let (first, first_col) = row_col(source, s);
    let (last, _) = row_col(source, e);
    let in_code = |row: usize| blocks.in_fence(row) && !is_fence(line(source, &starts, row).1);
    if in_code(first) && in_code(last) {
        return Replacement {
            range,
            text: new.to_string(),
            caret: new.len(),
        };
    }
    if first != last && in_code(last) {
        // The opening fence goes: so does the closing one.
        if let (_, Some(close)) = blocks.fence_block_rows(source, last) {
            let tail = &source[e..starts[close] - 1];
            return Replacement {
                range: s..line_end(source, close),
                text: new.to_string() + tail,
                caret: new.len(),
            };
        }
    } else if first != last && in_code(first) {
        // The closing fence goes: the code block ends after what is left.
        let tail = &source[e..line_end(source, last)];
        return Replacement {
            range: s..line_end(source, last),
            text: format!("{new}{tail}\n```"),
            caret: new.len(),
        };
    }

    let mut marks = Marks::default();
    marks.add(source, blocks, &starts, first);
    if last != first {
        marks.add(source, blocks, &starts, last);
    }
    let Marks { pairs: all, atoms } = marks;
    for atom in atoms {
        s = if s > atom.start && s < atom.end {
            atom.start
        } else {
            s
        };
        e = if e > atom.start && e < atom.end {
            atom.end
        } else {
            e
        };
    }
    let (first_start, first_text) = line(source, &starts, first);
    let mut before = String::new();
    if range.is_empty() && !is_plain(blocks, first, first_text) {
        // Never before a line's prefix, nor after the backslash of a ⇧Enter
        // break: a new block takes the break's place.
        let end = first_start + first_text.len();
        s = s.max(first_start + prefix_len(source, blocks, first));
        if s == end && !new.is_empty() && hard_break(first_text) {
            s -= 1;
        }
        e = if new.contains('\n') && s + 1 == end && hard_break(first_text) {
            end
        } else {
            s
        };
        // After bold text that ends in a space: the space leaves it, or the
        // marks would no longer count as marks (CommonMark).
        if let Some((open, close)) = all.iter().find(|(_, close)| close.end == s)
            && !new.is_empty()
        {
            let body = &source[open.end..close.start];
            let spaces = &body[body.trim_end().len()..];
            if !spaces.is_empty() && spaces.len() < body.len() {
                s = close.start - spaces.len();
                before = source[close.clone()].to_string() + spaces;
            }
        }
    }
    for mark in (all.iter().flat_map(|(open, close)| [open, close])).filter(|_| before.is_empty()) {
        if s > mark.start && s < mark.end {
            s = if range.is_empty() {
                mark.start
            } else {
                mark.end
            };
        }
        if e > mark.start && e < mark.end {
            e = mark.start;
        }
    }
    e = e.max(s);
    if first != last && first_col > 0 && !new.ends_with('\n') {
        e = e.max((starts[last] + prefix_len(source, blocks, last)).min(line_end(source, last)));
    }

    let within = |mark: &Range<usize>, s: usize, e: usize| mark.start >= s && mark.end <= e;
    if new.is_empty() && s < e {
        while let Some((open, close)) = all.iter().find(|(open, close)| {
            let (no_open, no_close) = (within(open, s, e), within(close, s, e));
            (open.end == s && (close.start == e || no_close)) || (no_open && close.start == e)
        }) {
            s = s.min(open.start);
            e = e.max(close.end);
        }
    }
    // What a new line ends and starts again: every pair around the edit. One
    // that starts or ends right here moves to the line its text is on.
    let mut ends: Vec<&Pair> = Vec::new();
    let mut begins: Vec<&Pair> = Vec::new();
    let breaks = new.contains('\n');
    let (mut lo, mut hi) = (s, e);
    if breaks {
        // Spaces at the break would leave marks that are no marks.
        if all.iter().any(|(o, c)| o.end <= s && c.start >= e) {
            lo -= source[..lo].len() - source[..lo].trim_end_matches(' ').len();
            hi += source[hi..].len() - source[hi..].trim_start_matches(' ').len();
        }
        for pair in (all.iter().rev()).filter(|(o, c)| o.end <= s && c.start >= e) {
            let (open, close) = pair;
            let (at_start, at_end) = (open.end == lo, close.start == hi);
            if at_start {
                lo = open.start;
            } else {
                ends.push(pair);
            }
            if at_end {
                hi = close.end;
            } else {
                begins.push(pair);
            }
        }
    }
    for pair in &all {
        let (open, close) = pair;
        match (within(open, s, e), within(close, s, e)) {
            (true, false) => begins.push(pair),
            (false, true) if open.end <= s && before.is_empty() => ends.push(pair),
            _ => {}
        }
    }
    ends.sort_by_key(|(_, close)| close.start);
    begins.sort_by_key(|(open, _)| open.start);
    // Where a format would end and start again at once, it goes on.
    while !breaks
        && let (Some((end, close)), Some((begin, _))) = (ends.last(), begins.first())
        && source[end.clone()] == source[begin.clone()]
        && !source[close.clone()].starts_with(']')
    {
        ends.pop();
        begins.remove(0);
    }
    let ends: String = ends.iter().map(|(_, c)| &source[c.clone()]).collect();
    let begins: String = begins.iter().map(|(o, _)| &source[o.clone()]).collect();
    let (text, caret) = if breaks {
        let text = ends + new + &begins;
        let caret = text.len();
        (text, caret)
    } else {
        let caret = before.len() + new.len();
        (before + new + &ends + &begins, caret)
    };
    Replacement {
        range: lo..hi,
        text,
        caret,
    }
}

/// What ⌫ (`back`) or ⌦ at `off` removes, as it is seen. `None` when nothing
/// hidden is involved: the character beside the caret goes.
pub fn delete_at(source: &str, blocks: Blocks, off: usize, back: bool) -> Option<Deletion> {
    let starts = line_starts(source);
    let (row, col) = row_col(source, off);
    let (start, text) = line(source, &starts, row);
    let end = start + text.len();
    let fence = |row: usize| is_fence(line(source, &starts, row).1);
    if blocks.in_fence(row) {
        return match back {
            true if col == 0 && row > 0 && !blocks.in_fence(row - 1) => Some(Deletion::Unmark),
            false if off == end && row + 1 < starts.len() && fence(row + 1) => {
                Some(Deletion::Caret(off))
            }
            _ => None,
        };
    }
    if back && row > 0 {
        let above = line(source, &starts, row - 1);
        if col == 0 && blocks.in_fence(row - 1) && is_fence(above.1) {
            return Some(Deletion::Caret(starts[row - 1] - 1));
        }
        // A ⇧Enter break: its backslash and this line's indent go with it.
        if text[..col].trim().is_empty() && hard_break(above.1) && list_prefix(text).is_none() {
            return Some(Deletion::Range(start - 2..off));
        }
    }
    if !back && row + 1 < starts.len() {
        let below = line(source, &starts, row + 1);
        if off == end && !blocks.in_fence(row + 1) && is_fence(below.1) {
            return Some(Deletion::Caret(off));
        }
        if hard_break(text) && off + 1 >= end {
            let indent = below.1.len() - below.1.trim_start().len();
            return Some(Deletion::Range(end - 1..below.0 + indent));
        }
        if off == end {
            return Some(Deletion::Range(off..below.0));
        }
    }
    if back && col > 0 && col == prefix_len(source, blocks, row) {
        return Some(Deletion::Unmark);
    }

    let Marks { pairs, atoms } = Marks::of_row(source, blocks, row);
    let marks = || pairs.iter().flat_map(|(open, close)| [open, close]);
    let near = |mark: &Range<usize>| if back { mark.end } else { mark.start };
    let mut edge = off;
    while let Some(mark) = marks().find(|mark| near(mark) == edge) {
        edge = if back { mark.start } else { mark.end };
    }
    let range = if let Some(atom) = atoms.into_iter().find(|atom| near(atom) == edge) {
        atom
    } else if back {
        if edge == start {
            return None;
        }
        previous_boundary(source, edge)..edge
    } else {
        if edge >= end {
            return None;
        }
        edge..next_boundary(source, edge).min(end)
    };
    Some(Deletion::Range(range))
}

/// Whether `line` ends in a ⇧Enter break: an odd backslash after some text.
fn hard_break(line: &str) -> bool {
    trailing_backslashes(line) % 2 == 1 && !line.trim_end_matches('\\').trim().is_empty()
}

/// ⌫ at the start of row `row`'s text, after a quote's mark: the mark goes.
/// A blank line keeps it out of a quote right above.
pub fn unquote(source: &str, row: usize) -> Option<Replacement> {
    let starts = line_starts(source);
    let (start, text) = line(source, &starts, row);
    blockquote_prefix(text)?;
    let quoted = |row: usize| blockquote_prefix(line(source, &starts, row).1).is_some();
    let gap = if row > 0 && quoted(row - 1) { "\n" } else { "" };
    let len = line_prefix_len(text).unwrap_or(0);
    Some(Replacement {
        range: start..start + len,
        text: gap.to_string(),
        caret: gap.len(),
    })
}

/// Whether the mark `open` gives the format that `format` starts.
fn gives(open: &str, format: &str) -> bool {
    match format {
        "**" => matches!(open, "**" | "__" | "***"),
        "*" => matches!(open, "*" | "_" | "***"),
        _ => open == format,
    }
}

/// What a format shortcut does at a bare caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretFormat {
    /// The caret is at the format's edge: it steps to the other side, where
    /// typing has, or no longer has, the format.
    Step(usize),
    /// What is typed next gets the format.
    Start,
    /// What is typed next loses it: the caret is inside.
    Stop,
}

pub fn format_at(source: &str, blocks: Blocks, off: usize, open: &str) -> Option<CaretFormat> {
    let starts = line_starts(source);
    let (row, _) = row_col(source, off);
    if is_plain(blocks, row, line(source, &starts, row).1) {
        return None;
    }
    let Marks { pairs: all, .. } = Marks::of_row(source, blocks, row);
    let of = |(o, c): &&Pair| &source[o.clone()] == open && o.start <= off && off <= c.end;
    let Some((o, c)) = all.iter().rev().find(of) else {
        // Inside the one mark of bold italic, a lone format can't change.
        let mixed = (all.iter())
            .any(|(o, c)| o.end <= off && off <= c.start && gives(&source[o.clone()], open));
        return (!mixed).then_some(CaretFormat::Start);
    };
    Some(if off <= o.start {
        CaretFormat::Step(o.end)
    } else if off <= o.end {
        CaretFormat::Step(o.start)
    } else if off >= c.end {
        CaretFormat::Step(c.start)
    } else if off >= c.start {
        CaretFormat::Step(c.end)
    } else {
        CaretFormat::Stop
    })
}

/// `new` typed at `off` with formats just turned on or off there: each one's
/// marks, and whether it was turned on.
pub fn type_formatted(
    source: &str,
    off: usize,
    new: &str,
    formats: &[(String, String, bool)],
) -> Replacement {
    let (mut before, mut after) = (String::new(), String::new());
    for (open, close, on) in formats {
        let (first, last) = if *on { (open, close) } else { (close, open) };
        before.push_str(first);
        after.insert_str(0, last);
    }
    // A format that ends here ends before the space.
    let text = source[..off].trim_end_matches(' ');
    let from = if formats.iter().all(|(_, _, on)| *on) {
        off
    } else {
        text.len()
    };
    let before = before + &source[from..off] + new;
    Replacement {
        range: from..off,
        caret: before.len(),
        text: before + &after,
    }
}

/// Whether all of `selection`, or what is typed at a caret, has the format
/// `open` starts.
pub fn is_formatted(source: &str, blocks: Blocks, selection: &Range<usize>, open: &str) -> bool {
    let (row, _) = row_col(source, selection.start);
    let pairs = Marks::of_row(source, blocks, row).pairs;
    pairs.iter().any(|(o, c)| {
        let around = if selection.is_empty() {
            o.end..c.start
        } else {
            o.start..c.end
        };
        gives(&source[o.clone()], open)
            && around.start <= selection.start
            && selection.end <= around.end
    })
}

/// Edits in source order, each a range and its new text.
pub type Edits = Vec<(Range<usize>, String)>;

/// Every format off `selection`, or off the formatted text around a caret:
/// the edits, in order, and the selection after them. Links stay.
pub fn clear(
    source: &str,
    blocks: Blocks,
    selection: Range<usize>,
) -> Option<(Edits, Range<usize>)> {
    let starts = line_starts(source);
    let mut marks = Marks::default();
    for row in row_col(source, selection.start).0..=row_col(source, selection.end).0 {
        marks.add(source, blocks, &starts, row);
    }
    let (links, pairs): (Vec<_>, Vec<_>) =
        (marks.pairs.into_iter()).partition(|(_, c)| source[c.clone()].starts_with(']'));
    let Range { mut start, mut end } = selection.clone();
    if selection.is_empty() {
        let around = (pairs.iter()).filter(|(o, c)| o.start <= start && start <= c.end);
        let around: Vec<_> = around.cloned().collect();
        start = around.iter().map(|(o, _)| o.start).min()?;
        end = around.iter().map(|(_, c)| c.end).max()?;
    }
    // A format around a link comes off all of the link.
    for (o, c) in &links {
        let within = |(a, b): &Pair| a.end <= o.start && c.end <= b.start;
        if start < c.end && o.start < end && pairs.iter().any(within) {
            (start, end) = (start.min(o.start), end.max(c.end));
        }
    }
    // Marks at its ends belong outside it.
    for (o, c) in pairs.iter().rev().chain(&pairs) {
        for mark in [o, c] {
            if mark.contains(&start) || (mark == o && mark.end == start) {
                start = if mark == o { o.start } else { c.end };
            }
            if (mark.start < end && end < mark.end) || (mark == c && mark.start == end) {
                end = if mark == c { c.end } else { o.start };
            }
        }
    }
    // What stays formatted on either side ends before the selection, or
    // starts after it, off its spaces.
    let (mut cut, mut closed, mut opened) = (Vec::new(), Vec::new(), Vec::new());
    for (o, c) in &pairs {
        if start.max(o.end) >= end.min(c.start) {
            continue;
        }
        let left = source.get(o.end..start).unwrap_or_default().trim_end();
        let right = source.get(end..c.start).unwrap_or_default().trim_start();
        if left.is_empty() {
            cut.push((o.clone(), ""));
        } else {
            let at = o.end + left.len();
            closed.insert(0, (at..at, &source[c.clone()]));
        }
        if right.is_empty() {
            cut.push((c.clone(), ""));
        } else {
            let at = c.start - right.len();
            opened.push((at..at, &source[o.clone()]));
        }
    }
    let len = |edits: &[(Range<usize>, &str)]| edits.iter().map(|(_, t)| t.len()).sum::<usize>();
    let gone = |before: usize| -> usize {
        let cut = cut.iter().filter(|(r, _)| r.end <= before);
        cut.map(|(r, _)| r.len()).sum()
    };
    let after = |at: usize| at + len(&closed) - gone(at);
    let after = if selection.is_empty() {
        let at = after(selection.start.clamp(start, end));
        at..at
    } else {
        after(start)..after(end)
    };
    let mut edits = closed;
    edits.extend(cut);
    edits.extend(opened);
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let edits: Vec<_> = (edits.into_iter())
        .map(|(range, new)| (range, new.to_string()))
        .collect();
    (!edits.is_empty()).then_some((edits, after))
}

/// What a link put on `selection`, in one line, goes around: the range, with
/// every format it cuts taken in whole, and the edits its words need inside
/// it: links in them go, brackets are escaped. None where words can't carry a
/// link: code, math, an image.
pub fn linkable(
    source: &str,
    blocks: Blocks,
    selection: Range<usize>,
) -> Option<(Range<usize>, Edits)> {
    let row = row_col(source, selection.start).0;
    let text = line(source, &line_starts(source), row).1;
    if is_plain(blocks, row, text) || row_col(source, selection.end).0 != row {
        return None;
    }
    let Marks { pairs, atoms } = Marks::of_row(source, blocks, row);
    let is = |mark: &Range<usize>, c: char| source[mark.clone()].starts_with(c);
    let selected = &source[selection.clone()];
    let words = selected.trim();
    let mut start = selection.start + (selected.len() - selected.trim_start().len());
    let mut end = start + words.len();
    if words.is_empty() {
        (start, end) = (selection.end, selection.end);
    }
    let in_code = |(o, c): &Pair| is(o, '`') && o.end <= start && end <= c.start;
    if pairs.iter().any(in_code) {
        return None;
    }
    if words.is_empty() {
        return Some((start..end, Vec::new()));
    }
    // Taking one pair in whole can cut the next.
    for _ in 0..=pairs.len() {
        for (o, c) in &pairs {
            let inside = o.end <= start && end <= c.start;
            let apart = end <= o.start || c.end <= start;
            if !apart && (!inside || is(c, ']')) {
                (start, end) = (start.min(o.start), end.max(c.end));
            }
        }
    }
    let mut edits: Edits = (pairs.iter())
        .filter(|(o, c)| is(c, ']') && start <= o.start && c.end <= end)
        .flat_map(|(o, c)| [(o.clone(), String::new()), (c.clone(), String::new())])
        .collect();
    // A bracket would end the words early.
    for (i, c) in source[start..end].char_indices() {
        let at = start + i;
        let escaped = match c {
            '[' => "&#91;",
            ']' => "&#93;",
            _ => continue,
        };
        if edits.iter().any(|(mark, _)| mark.contains(&at)) {
            continue;
        }
        let code = |(o, c): &Pair| is(o, '`') && o.end <= at && at < c.start;
        if atoms.iter().any(|atom| atom.contains(&at)) || pairs.iter().any(code) {
            return None;
        }
        edits.push((at..at + 1, escaped.to_string()));
    }
    edits.sort_by_key(|(edit, _)| edit.start);
    Some((start..end, edits))
}

/// `block` (a divider, a table) under row `row`'s block, the caret `inside`
/// it or on the line below.
pub fn block_after(
    source: &str,
    blocks: Blocks,
    row: usize,
    block: &str,
    inside: Option<usize>,
) -> Replacement {
    let starts = line_starts(source);
    let last = if let Some(table) = blocks.table_at(row) {
        table.lines.end - 1
    } else if let Some(math) = blocks.math_at(row) {
        math.range.end - 1
    } else if blocks.row_is_literal(source, row) {
        let close = blocks.fence_block_rows(source, row).1;
        close.unwrap_or(starts.len() - 1)
    } else {
        row
    };
    let last = last.min(starts.len() - 1);
    let end = line_end(source, last);
    let blank = |row: usize| line(source, &starts, row).1.trim().is_empty();
    let before = match last {
        0 if blank(0) => "",
        _ if !blank(last) => "\n\n",
        _ if blank(last - 1) => "",
        _ => "\n",
    };
    let below = (source[end..].len() - source[end..].trim_start_matches('\n').len()).min(2);
    let text = format!("{before}{block}{}", &"\n\n"[below..]);
    Replacement {
        range: end..end,
        caret: inside.map_or(text.len() + below, |at| before.len() + at),
        text,
    }
}
