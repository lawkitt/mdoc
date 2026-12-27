//! Moving a block by its handle.
use crate::{EditorState, markdown_syntax};
use gpui::Context;
use mdoc_editor_core::{EditResult, lists};
use mdoc_history::Copied;
use std::ops::Range;

/// What a row is to a block that lands beside it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Blank,
    /// Of a list: its items stand line by line.
    Item,
    /// A line of a paragraph.
    Line,
    /// A heading, a quote, a divider, or of a table, code or a formula.
    Block,
}

impl EditorState {
    /// What row `row` of `lines` is by itself; none for text indented under
    /// what is above it.
    fn own_kind(&self, lines: &[&str], row: usize) -> Option<Row> {
        let line = lines[row];
        if line.trim().is_empty() {
            return Some(Row::Blank);
        }
        let scan = self.scan_data();
        let drawn = (scan.tables.iter())
            .any(|t| t.lines.contains(&row) || t.marker_line == Some(row))
            || (scan.math.iter()).any(|m| m.range.contains(&row) || m.marker_line == Some(row))
            || (scan.mermaid.iter()).any(|(rows, _)| rows.contains(&row));
        let code = scan.fence_odd.get(row) == Some(&true) || line.trim_start().starts_with("```");
        if drawn || code {
            return Some(Row::Block);
        }
        if markdown_syntax::list_prefix(line).is_some() {
            return Some(Row::Item);
        }
        let block = markdown_syntax::blockquote_prefix(line).is_some()
            || markdown_syntax::heading_level(line).is_some()
            || mdoc_markdown::lines::thematic_break(line);
        match block {
            true => Some(Row::Block),
            false => (!line.starts_with([' ', '\t'])).then_some(Row::Line),
        }
    }

    /// The same, where indented text is the item's or the paragraph's above.
    fn row_kind(&self, lines: &[&str], row: usize) -> Row {
        let own = |row| self.own_kind(lines, row);
        own(row).unwrap_or_else(|| match (0..row).rev().find_map(own) {
            Some(Row::Item) => Row::Item,
            _ => Row::Line,
        })
    }

    /// Land the grabbed block, rows `bs` to `be`, at boundary `t` — one
    /// undoable splice of the span between the block and the target, caret
    /// seated on the block. An empty line parts it from what it lands beside,
    /// and one stays where it was; items of a list, and the lines of one
    /// paragraph, need none among themselves.
    pub(crate) fn apply_line_drag(
        &mut self,
        bs: usize,
        be: usize,
        t: usize,
        cx: &mut Context<Self>,
    ) {
        // The drag's rows name the text it started on; an edit since (an
        // undo, a host's `set_text`) would move other lines.
        if self.read_only || self.line_drag_gen != self.content_gen {
            return;
        }
        let starts = self.line_starts();
        let n = starts.len();
        if bs >= n || be >= n {
            return; // stale rows
        }
        let text: Vec<&str> = self.content.split('\n').collect();
        let kind = |row: usize| self.row_kind(&text, row);
        // At the end, before the text's last line break.
        let t = match t >= n && kind(n - 1) == Row::Blank {
            true => n - 1,
            false => t,
        };
        if t >= bs && t <= be + 1 {
            return; // dropped onto itself — no-op
        }
        let down = t > be;
        let (above, below) = (bs.checked_sub(1), Some(be + 1).filter(|row| *row < n));
        let blank = |row: Option<usize>| row.is_none_or(|row| kind(row) == Row::Blank);
        // Of the empty lines around it, one goes with it.
        let alone = blank(above) && blank(below);
        let (mut between, mut end) = match down {
            true => (be + 1..t, t),
            false => (t..bs, be + 1),
        };
        if alone && down {
            between.start = (between.start + 1).min(between.end);
        } else if alone && above.is_some() {
            between.end -= 1;
        } else if alone && below.is_some() {
            end += 1;
        }
        let first = if down { bs } else { t };
        let rows = first.min(bs)..end.max(be + 1);
        let lines = kind(rows.start) == Row::Line
            && (rows.start + 1..rows.end)
                .all(|row| matches!(self.own_kind(&text, row), None | Some(Row::Line)));
        let part = |one: Option<usize>, other: Option<usize>, lines: bool| {
            let (Some(one), Some(other)) = (one, other) else {
                return false;
            };
            match (kind(one), kind(other)) {
                (Row::Blank, _) | (_, Row::Blank) | (Row::Item, Row::Item) => false,
                (Row::Line, Row::Line) => !lines,
                _ => true,
            }
        };
        let was = |row: usize| Some(row).filter(|row| *row < n);
        let before_first = first.checked_sub(1);
        let (head, tail) = match between.is_empty() {
            true => (None, None),
            false => (Some(between.start), Some(between.end - 1)),
        };
        // The rows in their new order; none: an empty line.
        let mut order: Vec<Option<Range<usize>>> = Vec::new();
        let gap = |order: &mut Vec<_>, one, other, lines| {
            if part(one, other, lines) {
                order.push(None);
            }
        };
        // What was above and below it was one paragraph with it, or is parted.
        let left = kind(bs) == Row::Line && bs == be;
        let block = Some(bs..be + 1);
        if down {
            gap(&mut order, before_first, head, left);
            order.push(Some(between.clone()));
            gap(&mut order, tail.or(before_first), Some(bs), lines);
            order.push(block);
            gap(&mut order, Some(be), was(end), lines);
        } else {
            gap(&mut order, before_first, Some(bs), lines);
            order.push(block);
            gap(&mut order, Some(be), head.or(was(end)), lines);
            order.push(Some(between.clone()));
            gap(&mut order, tail, was(end), left);
        }
        let from = starts[first];
        let to = if end < n {
            starts[end]
        } else {
            self.content.len()
        };
        let (mut new, mut copied, mut caret) = (String::new(), Vec::new(), from);
        for rows in order {
            let Some(rows) = rows else {
                new.push('\n');
                continue;
            };
            if rows.is_empty() {
                continue;
            }
            let source = starts[rows.start]..self.line_end(rows.end - 1);
            if rows.start == bs {
                caret = from + new.len();
            }
            copied.push(Copied {
                from: source.clone(),
                to: from + new.len(),
            });
            new.push_str(&self.content[source]);
            new.push('\n');
        }
        if end >= n {
            new.pop();
        }
        if self.content[from..to] == new {
            return;
        }
        let block = starts[bs]..self.line_end(be);
        let landed = caret..caret + block.len();
        let own = EditResult::one(from..to, new, caret);
        let after = own.apply(&self.content);
        let numbers = lists::recount(&self.content, &after, Some((block, landed)));
        // A number written anew is no copy: what is around it is.
        let copied = copied.into_iter().flat_map(|copy| {
            let shift = |at: usize| at - copy.to + copy.from.start;
            let end = copy.to + copy.from.len();
            let inside = |range: &Range<usize>| copy.to <= range.start && range.end <= end;
            let mut at = copy.to;
            let mut parts = Vec::new();
            let cuts = (numbers.iter()).filter(|(range, _)| inside(range));
            for range in cuts
                .map(|(range, _)| range.clone())
                .chain(std::iter::once(end..end))
            {
                parts.push(Copied {
                    from: shift(at)..shift(range.start),
                    to: lists::past_numbers(at, &numbers),
                });
                at = range.end;
            }
            parts
        });
        let copied = copied.filter(|copy| !copy.from.is_empty()).collect();
        self.history.copying(copied);
        self.apply_counted(lists::with_numbers(own, &numbers), cx);
    }
}
