//! Moving a block by its handle.
use crate::{EditorState, markdown_syntax};
use gpui::Context;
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
    fn row_kind(&self, row: usize) -> Row {
        let starts = self.line_starts();
        let line = |r: usize| &self.content[starts[r]..self.line_end(r)];
        let text = line(row).trim();
        if text.is_empty() {
            return Row::Blank;
        }
        let (first, last) = self.drag_block_rows(row);
        let item = |r: usize| markdown_syntax::list_prefix(line(r)).is_some();
        if item(first) {
            return Row::Item;
        }
        let divider = text.chars().all(|c| "-*_= ".contains(c));
        let quote = markdown_syntax::blockquote_prefix(line(row)).is_some();
        if first != last || divider || quote || text.starts_with('#') {
            return Row::Block;
        }
        // Indented under an item, it is the item's.
        let indented = |r: &usize| line(*r).starts_with([' ', '\t']) && !line(*r).trim().is_empty();
        let above = (0..=row).rev().skip_while(|r| indented(r) && !item(*r));
        match above.into_iter().next().is_some_and(|r| r < row && item(r)) {
            true => Row::Item,
            false => Row::Line,
        }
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
        let kind = |row: usize| self.row_kind(row);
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
        let lines = (first.min(bs)..end.max(be + 1)).all(|row| kind(row) == Row::Line);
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
        self.history.copying(copied);
        self.replace_range(from..to, &new, cx);
        self.selected_range = caret..caret;
        self.emit_changed(cx);
    }
}
