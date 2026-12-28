//! Table machinery: WYSIWYG table geometry, hit-testing, editing commands, and
//! painting — split from `lib.rs`.

use crate::element::tint_runs;
use crate::markdown_syntax;
use crate::table_menu::{TableLayout, TableSpot};
use crate::{CellAlign, EditorState, LINE_HEIGHT_RATIO, TableRow};
use gpui::{
    App, Bounds, Context, Font, Hitbox, Hsla, Pixels, Point, SharedString, TextRun, Window,
    WrappedLine, fill, point, px, size,
};
use mdoc_editor_core::tables as table_rules;
use mdoc_history::Copied;
use std::ops::Range;

impl EditorState {
    /// The table's content LEFT edge in window space, horizontal scroll
    /// applied — THE single source for every x mapping on a table (paint,
    /// hit-tests, caret, selection, affordances).
    pub(crate) fn table_left(&self, t: &TableRow, row: usize, bounds: &Bounds<Pixels>) -> Pixels {
        let total: Pixels = t.col_widths.iter().copied().sum();
        let sx = self.table_sx(table_header_row(t, row), total, bounds.size.width);
        table_left_x(bounds.origin.x, bounds.size.width, total, sx, t.rtl)
    }

    /// The table cell holding `offset`, from the editor's own top-left.
    pub(crate) fn table_cell_bounds(&self, offset: usize) -> Option<Bounds<Pixels>> {
        let bounds = self.last_bounds?;
        let (row, col) = self.row_col(offset);
        let table = self.table_rows.get(row)?.as_ref()?;
        let at = table_cell_at(table, col);
        let left = self.table_left(table, row, &bounds) - bounds.left()
            + col_offset(&table.col_widths, table.cells.len(), at, table.rtl);
        let width = cell_span_width(&table.col_widths, table.cells.len(), at);
        let (top, height) = (*self.line_tops.get(row)?, *self.line_heights.get(row)?);
        Some(Bounds::new(point(left, top), size(width, height)))
    }

    /// Where annotation `id` at `offset` is drawn in its table cell, from the
    /// editor's own top-left, also where it is scrolled out of view and not
    /// painted. `None` outside a table, or once the text changed since the
    /// last paint.
    pub fn table_text_bounds(
        &self,
        id: u64,
        offset: usize,
        window: &mut Window,
    ) -> Option<Bounds<Pixels>> {
        if self.last_paint_gen != self.content_gen {
            return None;
        }
        let bounds = self.last_bounds?;
        let (row, col) = self.row_col(offset);
        let table = self.table_rows.get(row)?.as_ref()?;
        let end = (self.annotations.iter())
            .find(|a| a.id == id && a.range.contains(&offset))
            .map_or(col, |a| col + (a.range.end - offset));
        let font = (self.paint_font.clone()).unwrap_or_else(|| window.text_style().font());
        let left = self.table_left(table, row, &bounds) - bounds.left();
        let text = cell_range_boxes(table, col..end, left, &font, self.font_size, window)
            .into_iter()
            .reduce(|all, row| all.union(&row))?;
        let top = *self.line_tops.get(row)? + px(6.);
        Some(Bounds::new(text.origin + point(px(0.), top), text.size))
    }

    /// Scroll a wide table sideways so annotation `id` at `offset` shows: its
    /// whole cell, or where that is wider than the view, the annotated text.
    pub fn reveal_in_table(
        &mut self,
        id: u64,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.table_text_bounds(id, offset, window);
        self.reveal_table_cell(offset, text, cx);
    }

    /// Scroll a wide table sideways so the cell at `offset` shows, or where
    /// that is wider than the view, `text` in it.
    pub(crate) fn reveal_table_cell(
        &mut self,
        offset: usize,
        text: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let (Some(cell), Some(bounds)) = (self.table_cell_bounds(offset), self.last_bounds) else {
            return;
        };
        let (row, _) = self.row_col(offset);
        let Some(table) = self.table_rows.get(row).and_then(Option::as_ref) else {
            return;
        };
        let (mut left, mut right) = (cell.left(), cell.right());
        if let Some(text) = text.filter(|_| cell.size.width > bounds.size.width) {
            let pad = px(TABLE_CELL_PAD);
            (left, right) = (text.left() - pad, text.right() + pad);
        }
        let past = right - bounds.size.width;
        let by = if left < px(0.) {
            left
        } else if past > px(0.) {
            past.min(left)
        } else {
            return;
        };
        let header = table_header_row(table, row);
        let total: Pixels = table.col_widths.iter().copied().sum();
        let now = self.table_sx(header, total, bounds.size.width);
        let to = if table.rtl { now - by } else { now + by };
        let max = (total - bounds.size.width).max(px(0.));
        self.table_scroll_x
            .insert(header, f32::from(to.clamp(px(0.), max)));
        cx.notify();
    }

    /// The clamped horizontal scroll of the table headed at `header_row`.
    pub(crate) fn table_sx(&self, header_row: usize, total: Pixels, avail: Pixels) -> Pixels {
        let max = f32::from((total - avail).max(px(0.)));
        px(self
            .table_scroll_x
            .get(&header_row)
            .copied()
            .unwrap_or(0.)
            .clamp(0., max))
    }

    /// Horizontal wheel/trackpad over a wide table scrolls IT, not the page —
    /// vertical deltas fall through to the outer scroll container untouched.
    pub(crate) fn on_scroll_wheel(
        &mut self,
        event: &gpui::ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Vertical scrolling is the overwhelmingly common case — bail before
        // the O(lines) row walk when there's no horizontal delta.
        let dx = f32::from(event.delta.pixel_delta(px(20.)).x);
        if std::env::var_os("MDOC_WHEEL_DEBUG").is_some() {
            eprintln!("wheel: delta={:?} dx={dx}", event.delta);
        }
        if dx == 0. {
            return;
        }
        let dbg = std::env::var_os("MDOC_WHEEL_DEBUG").is_some();
        let Some(bounds) = self.last_bounds else {
            return;
        };
        // Hit-test the PAINTED table zone (grid + margin, from the last
        // paint), not the text row model — table paint runs taller than its
        // logical rows (top gutter, cell padding), which left the lower rows
        // of a tall table unresponsive to the wheel.
        let Some(&(_, header)) = self
            .table_hover_zones
            .iter()
            .find(|(z, _)| z.contains(&event.position))
        else {
            if dbg {
                eprintln!("wheel: not over a table zone");
            }
            return;
        };
        // A horizontally-dominant wheel over a table belongs to the table —
        // consume it even at the scroll ends, so leftover deltas don't spill
        // into the page. Vertical-dominant scrolling keeps feeding the page.
        if dx.abs() >= f32::from(event.delta.pixel_delta(px(20.)).y).abs() {
            cx.stop_propagation();
        }
        let Some(t) = self.table_rows.get(header).and_then(Option::as_ref) else {
            return;
        };
        if t.col_widths.is_empty() {
            return;
        }
        let total: Pixels = t.col_widths.iter().copied().sum();
        let avail = bounds.size.width;
        if total <= avail {
            if dbg {
                eprintln!("wheel: fits total={total:?} avail={avail:?}");
            }
            return;
        }
        let max = f32::from(total - avail);
        let cur = self.table_scroll_x.get(&header).copied().unwrap_or(0.);
        // An RTL table's scroll offset runs the other way (see `table_left_x`),
        // so the same physical swipe moves its content the same physical way.
        let new = if t.rtl { cur + dx } else { cur - dx }.clamp(0., max);
        if new != cur {
            self.table_scroll_x.insert(header, new);
            cx.notify();
        }
    }

    /// The gutter controls for the pointer at `pos`, from the last paint.
    pub(crate) fn table_spots_at(&self, pos: Point<Pixels>) -> Vec<TableSpot> {
        let (Some(bounds), Some(&(_, header))) = (
            self.last_bounds,
            (self.table_hover_zones.iter()).find(|(zone, _)| zone.contains(&pos)),
        ) else {
            return Vec::new();
        };
        let Some(head) = self.table_rows.get(header).and_then(Option::as_ref) else {
            return Vec::new();
        };
        let layout = TableLayout {
            rows: &self.table_rows,
            tops: &self.line_tops,
            heights: &self.line_heights,
            header,
            left: self.table_left(head, header, &bounds),
            bounds,
        };
        (layout.controls(pos, &self.table_controls).into_iter())
            .map(|(spot, ..)| spot)
            .collect()
    }

    /// If `position` lands on a table grid row (not the separator), the source
    /// byte offset of the closest cell-content position — so a click puts the
    /// caret inside the cell rather than in the raw `| … |` source. `None`
    /// otherwise (the caller falls back to [`Self::index_for_mouse_position`]).
    pub(crate) fn table_offset_at(
        &self,
        position: Point<Pixels>,
        window: &mut Window,
    ) -> Option<usize> {
        self.table_hit(position, window).map(|(offset, _)| offset)
    }

    /// [`Self::table_offset_at`], and whether the offset ends a wrapped row
    /// of the cell (the caret's upstream affinity).
    pub(crate) fn table_hit(
        &self,
        position: Point<Pixels>,
        window: &mut Window,
    ) -> Option<(usize, bool)> {
        if self.wrapped.is_empty() || self.table_rows.iter().all(Option::is_none) {
            return None;
        }
        let bounds = self.last_bounds.as_ref()?;
        let rel_y = position.y - bounds.top();
        let mut row = self.wrapped.len() - 1;
        for i in 0..self.wrapped.len() {
            let h = self.line_h(i) * self.row_span(i) as f32;
            if rel_y < self.line_tops[i] + h {
                row = i;
                break;
            }
        }
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator || t.col_widths.is_empty() {
            return None;
        }
        // A scrolled wide table: the pointer maps to content shifted left.
        let rel = point(position.x - self.table_left(t, row, bounds), rel_y);
        // Measure at the last paint's font + size — the style stack is unwound
        // during event dispatch, so `text_style()` here reports the root style.
        let font = self
            .paint_font
            .clone()
            .unwrap_or_else(|| window.text_style().font());
        let font_size = self.font_size;
        let pad = px(TABLE_CELL_PAD);
        // Column the click is in, and its left x — through the same mirrored
        // mapping the cells were painted with, or a click lands in a different
        // cell than the one under the pointer (on an RTL table the columns run
        // the other way, so accumulating left-to-right picks the mirror image).
        let total: Pixels = t.col_widths.iter().copied().sum();
        // Columns tile the table exactly, so a clamped x always lands in one.
        let hit_x = rel.x.max(px(0.)).min(total - px(0.01));
        let mut cell = t.col_widths.len() - 1;
        for c in 0..t.col_widths.len() {
            let x = col_offset(&t.col_widths, t.cells.len(), c, t.rtl);
            if hit_x >= x && hit_x < x + cell_span_width(&t.col_widths, t.cells.len(), c) {
                cell = c;
                break;
            }
        }
        // A click in a spanned trailing column lands in the short row's last cell.
        let cell = cell.min(t.cells.len().saturating_sub(1));
        let cx = col_offset(&t.col_widths, t.cells.len(), cell, t.rtl);
        let (cf, avail, align_off) = cell_layout(t, cell, &font);
        // In-cell y: from the row's top, minus the cell's constant 6px top pad
        // (`table_row_h` = line height + 12, text centered → 6 above).
        let pad_y = px(6.);
        let target = point(
            (rel.x - cx - pad).max(px(0.)),
            rel.y - self.line_tops[row] - pad_y,
        );
        let (in_cell, upstream) =
            cell_offset_for_point(t, cell, target, avail, align_off, &cf, font_size, window);
        Some((
            self.line_starts()[row] + t.cell_ranges.get(cell)?.start + in_cell,
            upstream,
        ))
    }

    /// Up/Down through the caret cell's own visual rows — its wrapped text and
    /// `<br>` lines — at `goal`, the in-cell x a run of moves keeps, or else
    /// the caret's x: the offset on the adjacent row, its affinity and the x
    /// used. From the cell's first / last row, the same column's cell on the
    /// adjacent table row (skipping the separator), on its nearest row at
    /// that x. `None` at the table's edge (the move then leaves the table).
    pub(crate) fn table_move_visual(
        &self,
        dir: i32,
        goal: Option<Pixels>,
        window: &mut Window,
    ) -> Option<(usize, bool, Pixels)> {
        let (row, col) = self.row_col(self.cursor_offset());
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator || t.cell_ranges.is_empty() || t.col_widths.is_empty() {
            return None;
        }
        let cell = table_cell_at(t, col);
        let content = t.cells.get(cell)?;
        let range = t.cell_ranges.get(cell)?;
        let font = self
            .paint_font
            .clone()
            .unwrap_or_else(|| window.text_style().font());
        let line_h = self.font_size * LINE_HEIGHT_RATIO;
        let (cf, avail, align_off) = cell_layout(t, cell, &font);
        let lines = row_cell_lines(
            window,
            t,
            cell,
            &cf,
            self.font_size,
            Some(avail),
            Hsla::default(),
        );
        let rows: usize = lines.iter().map(|line| line.rows).sum::<usize>().max(1);
        let cursor = self.cursor_offset();
        let in_cell = col.saturating_sub(range.start).min(content.len());
        let mut passed = None;
        let (x, caret_row) = if lines.is_empty() {
            (px(0.), 0)
        } else {
            let (index, above) = cell_line_at(&lines, in_cell);
            let CellLine { line: wl, map, .. } = lines.get(index)?;
            let display = map
                .partition_point(|&offset| offset < in_cell)
                .min(map.len().saturating_sub(1));
            // The name drawn right after the caret, which Down passes whole.
            passed = (t.names.iter()).map(|(name, _)| name).find(|name| {
                name.start >= col
                    && range.contains(&name.start)
                    && map.partition_point(|&offset| offset < name.start - range.start) == display
            });
            let pos = if mdoc_markdown::syntax::contains_rtl(&wl.text) {
                // The caret's x as painted (`table_caret_pos`).
                let bidi = gpui_bidi::map_of_wrapped(wl, map.len().saturating_sub(1));
                point(px(bidi.x_for_index(display)), px(0.))
            } else {
                cell_line_pos(wl, display, line_h, self.caret_upstream())?
            };
            let row = (pos.y / line_h).round() as usize;
            (align_off(visual_row(wl, row).1) + pos.x, above + row)
        };
        let x = goal.unwrap_or(x);
        let target_row = caret_row as i64 + dir as i64;
        if (0..rows as i64).contains(&target_row) {
            return self
                .cell_hit_at(row, cell, x, Some(target_row as usize), window)
                .map(|(offset, upstream)| match passed {
                    // A later row of that name reads as its start too. (From
                    // the end of the row above, its start is a move.)
                    Some(name)
                        if dir > 0
                            && offset <= cursor - col + name.start
                            && !self.caret_upstream() =>
                    {
                        (cursor - col + name.end, false, x)
                    }
                    _ => (offset, upstream, x),
                });
        }
        // The same column on the adjacent table row.
        let mut r = row as i64 + dir as i64;
        loop {
            let nt = self.table_rows.get(usize::try_from(r).ok()?)?.as_ref()?;
            if !nt.is_separator && !nt.cell_ranges.is_empty() {
                break;
            }
            r += dir as i64;
        }
        self.cell_hit_at(r as usize, cell, x, (dir < 0).then_some(usize::MAX), window)
            .map(|(offset, upstream)| (offset, upstream, x))
    }

    /// Window-space bounds of the caret (or a selection's head) in a table
    /// cell, as painted — the caret's own row geometry
    /// ([`Self::bounds_for_offset`]) is the raw `| … |` line's, not the cell's.
    pub(crate) fn table_caret_bounds(&self, window: &mut Window) -> Option<Bounds<Pixels>> {
        let bounds = self.last_bounds?;
        let (row, col) = self.row_col(self.cursor_offset());
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator {
            return None;
        }
        let font = self
            .paint_font
            .clone()
            .unwrap_or_else(|| window.text_style().font());
        let (x, y_off, ..) = table_caret_pos(
            t,
            col,
            self.table_left(t, row, &bounds),
            &font,
            self.font_size,
            window,
            self.caret_upstream(),
        )?;
        let top = bounds.top() + self.line_tops.get(row).copied()? + px(6.) + y_off;
        let line_h = self.font_size * LINE_HEIGHT_RATIO;
        Some(Bounds::from_corners(point(x, top), point(x, top + line_h)))
    }

    /// The offset at in-cell `x` on visual row `row_in_cell` (clamped to the
    /// cell's last; `None`: the first) of table row `row`'s cell `cell`
    /// (clamped to the row's last), and its affinity.
    fn cell_hit_at(
        &self,
        row: usize,
        cell: usize,
        x: Pixels,
        row_in_cell: Option<usize>,
        window: &mut Window,
    ) -> Option<(usize, bool)> {
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        let cell = cell.min(t.cell_ranges.len().checked_sub(1)?);
        let font = self
            .paint_font
            .clone()
            .unwrap_or_else(|| window.text_style().font());
        let line_h = self.font_size * LINE_HEIGHT_RATIO;
        let (cf, avail, align_off) = cell_layout(t, cell, &font);
        let rows: usize = row_cell_lines(
            window,
            t,
            cell,
            &cf,
            self.font_size,
            Some(avail),
            Hsla::default(),
        )
        .iter()
        .map(|line| line.rows)
        .sum::<usize>()
        .max(1);
        let target_row = row_in_cell.unwrap_or(0).min(rows - 1);
        let target = point(x, line_h * (target_row as f32 + 0.5));
        let (offset, upstream) = cell_offset_for_point(
            t,
            cell,
            target,
            avail,
            align_off,
            &cf,
            self.font_size,
            window,
        );
        Some((
            self.line_starts()[row] + t.cell_ranges[cell].start + offset,
            upstream,
        ))
    }

    /// Whether the caret is currently inside an editable table cell (not the
    /// separator) — so Tab navigates cells instead of indenting.
    pub(crate) fn caret_in_table(&self) -> bool {
        let (row, _) = self.row_col(self.cursor_offset());
        self.table_rows
            .get(row)
            .and_then(Option::as_ref)
            .is_some_and(|t| !t.is_separator)
    }

    /// Cell-aware vertical caret move inside a table: keep the same column (cell +
    /// the offset within that cell) on the adjacent row, skipping the `|---|`
    /// separator. `None` when the caret isn't in a table cell, or the move would
    /// leave the table — the caller then does a normal vertical move (exiting it).
    pub(crate) fn table_move_vertical(&self, dir: i32) -> Option<usize> {
        let (row, col) = self.row_col(self.cursor_offset());
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator || t.cell_ranges.is_empty() {
            return None;
        }
        let cell = table_cell_at(t, col);
        let intra = col.saturating_sub(t.cell_ranges[cell].start);
        let starts = self.line_starts();
        let mut r = row as isize + dir as isize;
        loop {
            if r < 0 {
                return None;
            }
            let ru = r as usize;
            match self.table_rows.get(ru) {
                Some(Some(nt)) if !nt.is_separator && !nt.cell_ranges.is_empty() => {
                    let tc = cell.min(nt.cell_ranges.len() - 1);
                    let cr = &nt.cell_ranges[tc];
                    let at = starts[ru] + cr.start + intra.min(cr.end - cr.start);
                    return Some(self.content.floor_char_boundary(at));
                }
                Some(Some(_)) => r += dir as isize, // separator — skip past it
                // A non-table row next to the table: exit onto it at the same byte
                // column (clamped to a char boundary). Done here rather than via
                // `move_vertical`, whose handling of the table's top gutter would
                // otherwise trap an upward exit back onto the header row.
                Some(None) => {
                    let end = self.line_end(ru);
                    // Skip the table's own `<!-- table:STYLE -->` style-marker line
                    // (a hidden directive) so an upward exit lands on real content,
                    // the way a downward move already skips its zero-height row.
                    if markdown_syntax::table_style_marker(&self.content[starts[ru]..end]).is_some()
                    {
                        r += dir as isize;
                        continue;
                    }
                    let mut target = starts[ru] + col.min(end - starts[ru]);
                    while !self.content.is_char_boundary(target) {
                        target -= 1;
                    }
                    return Some(target);
                }
                None => return None, // past the document edge — let move_vertical exit
            }
        }
    }

    /// Cell-aware horizontal caret move inside a table: step a character within the
    /// cell, hopping to the adjacent cell (the next/previous row's edge cell at a
    /// row boundary) so the caret never has to cross the hidden `|`/padding.
    /// `None` when the caret isn't in a table cell or the move would leave it.
    pub(crate) fn table_move_horizontal(&self, dir: i32) -> Option<usize> {
        let (row, col) = self.row_col(self.cursor_offset());
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator || t.cell_ranges.is_empty() {
            return None;
        }
        let cell = table_cell_at(t, col);
        let starts = self.line_starts();
        let cur = self.cursor_offset();
        let cell_start = starts[row] + t.cell_ranges[cell].start;
        let cell_end = starts[row] + t.cell_ranges[cell].end;
        if dir > 0 {
            if cur < cell_end {
                return Some(self.next_boundary(cur).min(cell_end));
            }
            if cell + 1 < t.cell_ranges.len() {
                return Some(starts[row] + t.cell_ranges[cell + 1].start);
            }
            // Last cell of the row → first cell of the next table row, else exit.
            for (r, slot) in self.table_rows.iter().enumerate().skip(row + 1) {
                match slot.as_ref() {
                    Some(nt) if !nt.is_separator && !nt.cell_ranges.is_empty() => {
                        return Some(starts[r] + nt.cell_ranges[0].start);
                    }
                    Some(_) => continue,
                    None => break,
                }
            }
            None
        } else {
            if cur > cell_start {
                return Some(self.previous_boundary(cur).max(cell_start));
            }
            if cell > 0 {
                return Some(starts[row] + t.cell_ranges[cell - 1].end);
            }
            // First cell of the row → last cell of the previous table row, else exit.
            for (r, slot) in self.table_rows.iter().enumerate().take(row).rev() {
                match slot.as_ref() {
                    Some(pt) if !pt.is_separator && !pt.cell_ranges.is_empty() => {
                        return Some(starts[r] + pt.cell_ranges[pt.cell_ranges.len() - 1].end);
                    }
                    Some(_) => continue,
                    None => break,
                }
            }
            None
        }
    }

    /// Target source offset to move the caret to the next (`forward`) / previous
    /// table cell, crossing rows (skipping the separator). Stays put at the table's
    /// final/first cell. `None` when the caret isn't in a table cell.
    pub(crate) fn table_cell_nav(&self, forward: bool) -> Option<usize> {
        let (row, col) = self.row_col(self.cursor_offset());
        let t = self.table_rows.get(row).and_then(Option::as_ref)?;
        if t.is_separator {
            return None;
        }
        // By its pipes: blanks at its end are the cell's own.
        let cell = mdoc_editor_core::cells::cell_at(&self.content, self.cursor_offset())
            .map_or_else(|| table_cell_at(t, col), |cell| cell.column);
        let starts = self.line_starts();
        let usable = |tr: &TableRow| !tr.is_separator && !tr.cell_ranges.is_empty();
        if forward {
            if cell + 1 < t.cell_ranges.len() {
                return Some(starts[row] + t.cell_ranges[cell + 1].start);
            }
            for (r, slot) in self.table_rows.iter().enumerate().skip(row + 1) {
                match slot.as_ref() {
                    Some(nt) if usable(nt) => return Some(starts[r] + nt.cell_ranges[0].start),
                    Some(_) => continue,
                    None => break,
                }
            }
        } else {
            if cell > 0 {
                return Some(starts[row] + t.cell_ranges[cell - 1].start);
            }
            for (r, slot) in self.table_rows.iter().enumerate().take(row).rev() {
                match slot.as_ref() {
                    Some(pt) if usable(pt) => {
                        return Some(starts[r] + pt.cell_ranges[pt.cell_ranges.len() - 1].start);
                    }
                    Some(_) => continue,
                    None => break,
                }
            }
        }
        Some(self.cursor_offset()) // at the boundary — no-op move (don't indent)
    }

    /// The alignment of the table column the caret sits in.
    pub(crate) fn caret_table_align(&self) -> Option<CellAlign> {
        let (_, cell, _) = self.caret_table_cell_pos()?;
        Some(match self.caret_table_region()?.aligns.get(cell) {
            Some(markdown_syntax::Align::Center) => CellAlign::Center,
            Some(markdown_syntax::Align::Right) => CellAlign::Right,
            _ => CellAlign::Left,
        })
    }

    /// Set the alignment of the caret's table column by rewriting that table's
    /// `|---|` separator row; the caret stays put. No-op outside a table cell.
    pub(crate) fn set_caret_table_align(&mut self, align: CellAlign, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let (row, col) = self.row_col(self.cursor_offset());
        let Some(t) = self.table_rows.get(row).and_then(Option::as_ref) else {
            return;
        };
        if t.is_separator {
            return;
        }
        let cell = table_cell_at(t, col);
        // Read the table's columns from the current content (fresh), so repeated
        // clicks build on the latest alignment, not a stale painted snapshot.
        let align = match align {
            CellAlign::Left => markdown_syntax::Align::Left,
            CellAlign::Center => markdown_syntax::Align::Center,
            CellAlign::Right => markdown_syntax::Align::Right,
        };
        let Some((range, new_sep, caret)) = table_rules::set_align(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
            cell,
            align,
        ) else {
            return;
        };
        self.record_edit(&range, &new_sep);
        self.content =
            self.content[..range.start].to_owned() + &new_sep + &self.content[range.end..];
        self.selected_range = caret..caret;
        self.remap_diagnostics(&range, new_sep.len());
        self.emit_changed(cx);
        cx.notify();
    }

    /// Apply a table command's edit as one undo step, leaving the caret at
    /// `caret` and closing the table menu.
    fn apply_table_edit(&mut self, (range, text, caret): table_rules::TableEdit) {
        if self.read_only {
            return;
        }
        self.record_edit(&range, &text);
        self.content = self.content[..range.start].to_owned() + &text + &self.content[range.end..];
        self.remap_diagnostics(&range, text.len());
        self.selected_range = caret..caret;
        self.table_menu = None;
    }

    /// Insert an empty row above/below the caret's row (Word-style); the caret
    /// moves into the new row's first cell. No-op outside a table.
    pub(crate) fn insert_table_row(&mut self, below: bool, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(edit) = table_rules::insert_row(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
            below,
        ) else {
            return;
        };
        self.apply_table_edit(edit);
        let (row, _) = self.row_col(self.cursor_offset());
        let first = table_rules::caret_pos_for_cell(&self.content, row, 0, 0);
        self.selected_range = first..first;
        self.emit_changed(cx);
        cx.notify();
    }

    /// Delete the caret's table row (body rows only — the header + separator stay).
    /// The caret keeps its cell + in-cell offset, landing on the row that takes the
    /// deleted row's place. No-op outside a table.
    pub(crate) fn delete_table_row(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(edit) = table_rules::delete_row(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
        ) else {
            return;
        };
        self.apply_table_edit(edit);
        self.emit_changed(cx);
        cx.notify();
    }

    /// Delete the whole table the caret is in — its grid lines plus an optional
    /// `<!-- table:STYLE -->` marker line directly above — joining the surrounding
    /// text. The caret lands where the table was.
    pub(crate) fn delete_table(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(edit) = table_rules::delete_table(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
        ) else {
            return;
        };
        self.apply_table_edit(edit);
        self.selection_reversed = false;
        self.goal_x = None;
        self.emit_changed(cx);
        cx.notify();
    }

    /// The caret row's table region, when inside one.
    pub(crate) fn caret_table_region(&self) -> Option<markdown_syntax::TableRegion> {
        let (row, _) = self.row_col(self.cursor_offset());
        self.scan_data()
            .tables
            .iter()
            .find(|r| r.lines.contains(&row))
            .cloned()
    }

    /// Duplicate the caret's row below itself (the header duplicates as the
    /// first body row). The caret lands in the copy, same cell + offset.
    pub(crate) fn duplicate_table_row(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some(edit) = table_rules::duplicate_row(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
        ) else {
            return;
        };
        // The copy keeps what the row's names are.
        let (row, _) = self.row_col(self.cursor_offset());
        self.history.copying(vec![Copied {
            from: self.line_starts()[row]..self.line_end(row),
            to: edit.0.start + 1,
        }]);
        self.apply_table_edit(edit);
        self.emit_changed(cx);
        cx.notify();
    }

    /// Copy the caret's table: cells parted by tabs, as spreadsheets paste
    /// them; pasted here, the table with its style.
    pub(crate) fn copy_table(&mut self, cx: &mut Context<Self>) {
        let Some(region) = self.caret_table_region() else {
            return;
        };
        let Some(range) = table_rules::table_source_range(&self.content, &region) else {
            return;
        };
        self.table_menu = None;
        self.copy_seen(range, cx);
        cx.notify();
    }

    /// Rewrite (or insert/remove) the marker line above `region` to say
    /// `marker` (`None` = no marker needed). The caret keeps its cell. One
    /// undo step.
    fn rewrite_table_marker(
        &mut self,
        region: &markdown_syntax::TableRegion,
        marker: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let Some(edit) = table_rules::rewrite_marker(
            &self.content,
            region,
            marker,
            self.caret_table_cell_pos(),
            self.selected_range.start,
        ) else {
            return;
        };
        self.apply_table_edit(edit);
        self.emit_changed(cx);
        cx.notify();
    }

    /// Persist a finished column-border drag: every column's current display
    /// width goes into the marker's `cols=` list (style preserved).
    /// Double-click on a column border: auto-fit the column to its widest
    /// content (Excel's AutoFit). Measures the region with explicit widths
    /// stripped, then persists the natural width through the same marker path
    /// as a drag release.
    pub(crate) fn autofit_table_col(
        &mut self,
        header_row: usize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut region) = self
            .scan_data()
            .tables
            .iter()
            .find(|r| r.lines.start == header_row)
            .cloned()
        else {
            return;
        };
        region.col_widths_attr = None; // natural, content-measured widths
        let content = self.content.clone();
        let lines: Vec<&str> = content.split('\n').collect();
        // Measure with the PAINT font — the shaping that lays the table out
        // uses it, and the root font event dispatch reports has different
        // metrics (autofit widths were off by the family drift).
        let font = self
            .paint_font
            .clone()
            .unwrap_or_else(|| window.text_style().font());
        let natural = table_column_widths(
            &lines,
            &self.line_starts(),
            &self.display_substitutions(),
            &self.annotation_text_colors(),
            &region,
            window,
            &font,
            self.font_size,
            Hsla::default(),
            None,
        );
        let Some(&w) = natural.get(col) else {
            return;
        };
        let Some(table) = self.table_rows.get(header_row).and_then(Option::as_ref) else {
            return;
        };
        let widths = std::rc::Rc::new(table.col_widths.clone());
        // Ceil: the marker serializes widths as whole px (`w.round()`), and a
        // fraction-of-a-pixel shortfall wraps the widest cell's last word.
        self.commit_table_col_widths(
            TableColResize {
                header_row,
                col,
                start_x: px(0.),
                orig: 0.,
                width: f32::from(w).ceil(),
                widths,
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn commit_table_col_widths(
        &mut self,
        resize: TableColResize,
        cx: &mut Context<Self>,
    ) {
        let Some(region) = self
            .scan_data()
            .tables
            .iter()
            .find(|r| r.lines.start == resize.header_row)
            .cloned()
        else {
            return;
        };
        // Start from the captured display allocation even if no frame was painted
        // between the last mouse move and release.
        let mut widths: Vec<f32> = resize.widths.iter().map(|w| f32::from(*w)).collect();
        if let Some(w) = widths.get_mut(resize.col) {
            *w = resize.width.max(24.);
        }
        let marker = mdoc_markdown::syntax::table_marker_text(region.style, Some(&widths));
        self.rewrite_table_marker(&region, marker, cx);
    }

    /// The caret's table position as `(row, cell_index, offset_within_cell)`, or
    /// `None` outside a table. Lets structural edits keep the caret put.
    pub(crate) fn caret_table_cell_pos(&self) -> Option<(usize, usize, usize)> {
        table_rules::cell_pos(
            &self.content,
            self.scan_data().blocks(),
            self.cursor_offset(),
        )
    }

    /// Byte offset of `(row, cell, offset_within_cell)` in the current content,
    /// clamping the cell + offset to what that row actually has.
    pub(crate) fn caret_pos_for_cell(&self, row: usize, cell: usize, in_cell: usize) -> usize {
        table_rules::caret_pos_for_cell(&self.content, row, cell, in_cell)
    }

    /// Insert an empty column left/right of the caret's column, or delete the
    /// caret's, as one undo step that leaves every other cell untouched.
    /// No-op outside a table, or deleting the last remaining column.
    pub(crate) fn edit_table_columns(
        &mut self,
        insert_right: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let (data, cursor) = (self.scan_data(), self.cursor_offset());
        let edits = match insert_right {
            Some(right) => table_rules::insert_column(&self.content, data.blocks(), cursor, right),
            None => table_rules::delete_column(&self.content, data.blocks(), cursor),
        };
        if let Some((edits, caret)) = edits
            && self.replace_ranges(self.content_gen, &edits, cx)
        {
            self.selected_range = caret..caret;
            self.selection_reversed = false;
        }
    }
}

/// Content-fit column widths for a table region (W4c): each column sized to its
/// widest cell (header measured bold) + padding, with a minimum. A table wider
/// than the viewport is NOT scaled down — it scrolls horizontally in place.
/// `tints` count: gpui shapes the text on each side of a colour change on its
/// own, so a tinted cell is drawn a little wider.
#[allow(clippy::too_many_arguments)]
pub(crate) fn table_column_widths(
    lines: &[&str],
    starts: &[usize],
    names: &[(Range<usize>, SharedString)],
    mut tints: &Tints,
    region: &markdown_syntax::TableRegion,
    window: &mut Window,
    base_font: &Font,
    font_size: Pixels,
    color: Hsla,
    col_resize: Option<&TableColResize>,
) -> Vec<Pixels> {
    // Reader parity: a row with MORE cells than the header widens the grid —
    // extra columns render (the short rows' last cells span the remainder)
    // instead of hiding the excess.
    let cols = region
        .lines
        .clone()
        .filter(|&li| li != region.lines.start + 1)
        .map(|li| markdown_syntax::table_cells(lines[li]).len())
        .max()
        .unwrap_or(0)
        .max(region.aligns.len())
        .max(1);
    let pad = px(TABLE_CELL_PAD);
    let mut widths = vec![px(0.); cols];
    for li in region.lines.clone() {
        if li == region.lines.start + 1 {
            continue; // skip the |---| separator
        }
        let font = cell_font(base_font, li == region.lines.start);
        let end = starts[li] + lines[li].len();
        let line_names = line_local_names(names, starts[li], end);
        let line_tints = next_line_tints(&mut tints, starts[li], end);
        let cells = markdown_syntax::table_cell_ranges(lines[li]);
        for (c, cell) in cells.into_iter().enumerate().take(cols) {
            let names = cell_names(&line_names, &cell);
            let tints = tints_within(&line_tints, &cell);
            let content = &lines[li][cell];
            // A `<br>` cell is as wide as its widest line.
            for line in shape_cell_lines(
                window, content, &font, font_size, None, color, &tints, &names,
            ) {
                widths[c] = widths[c].max(line.line.width() + pad * 2.);
            }
        }
    }
    for w in &mut widths {
        // Whole pixels: a rounding error short wraps the widest cell.
        *w = w.ceil().max(px(48.));
    }
    // Explicit widths — the marker's `cols=` list (drag-to-resize persisted),
    // then the live drag — override the measurement (floored so a column can't
    // vanish). Content-measured columns keep the 48px floor above.
    if let Some(attr) = &region.col_widths_attr {
        for (c, w) in attr.iter().enumerate().take(cols) {
            widths[c] = px(w.max(24.));
        }
    }
    if let Some(r) = col_resize.filter(|r| r.header_row == region.lines.start)
        && r.col < cols
    {
        // A wrapped table's untouched columns must retain their display widths,
        // rather than jumping back to unwrapped content measurements on press.
        widths.clone_from(&r.widths);
        widths[r.col] = px(r.width.max(24.));
    }
    // Natural measurement is independent of the viewport. The view allocator
    // wraps un-sized tables; explicit widths retain horizontal scrolling.
    widths
}

/// View-only allocation. Short columns keep their natural width; long columns
/// have a readable maximum and wrap further when the pane narrows. Explicit
/// source widths and live drags bypass this function.
pub(crate) fn fit_table_widths(widths: &mut [Pixels], available: Pixels, font_size: Pixels) {
    // A wide editor should not turn prose cells into page-wide single lines when
    // Original is hidden. Scale the limit with the text size, not pane width.
    let maximum = font_size * TABLE_COLUMN_MAX_EM;
    for width in widths.iter_mut() {
        *width = (*width).min(maximum);
    }
    let total: Pixels = widths.iter().copied().sum();
    if total <= available || widths.is_empty() {
        return;
    }
    let floors: Vec<_> = widths.iter().map(|w| (*w).min(px(120.))).collect();
    let minimum: Pixels = floors.iter().copied().sum();
    if minimum > available {
        widths.copy_from_slice(&floors);
        return;
    }
    let extra = f32::from(total - minimum);
    let remaining = f32::from(available - minimum);
    for (width, floor) in widths.iter_mut().zip(floors) {
        *width = floor
            + px(if extra > 0. {
                remaining * f32::from(*width - floor) / extra
            } else {
                0.
            });
    }
}

/// Maximum automatic column width in font-size units (roughly 60-70 characters).
const TABLE_COLUMN_MAX_EM: f32 = 32.;

/// Horizontal inset (px) of a table cell's text from its column's left edge.
pub(crate) const TABLE_CELL_PAD: f32 = 10.;
/// Left indent for tables, so per-row delete "−" handles sit in a gutter beside the
/// grid instead of over the first cell (issue #16).
pub(crate) const TABLE_GUTTER: f32 = 24.;

/// The font a table cell is rendered with — bold in the header row.
fn cell_font(font: &Font, is_header: bool) -> Font {
    let mut f = font.clone();
    if is_header {
        f.weight = gpui::FontWeight::BOLD;
    }
    f
}

/// Names drawn in other wording, by source range.
type Names = [(Range<usize>, SharedString)];

/// The names wholly inside `start..end` of the source, from `start`.
pub(crate) fn line_local_names(
    names: &Names,
    start: usize,
    end: usize,
) -> Vec<(Range<usize>, SharedString)> {
    names[names.partition_point(|(r, _)| r.end <= start)..]
        .iter()
        .take_while(|(r, _)| r.start < end)
        .filter(|(r, _)| r.start >= start && r.end <= end)
        .map(|(r, name)| (r.start - start..r.end - start, name.clone()))
        .collect()
}

/// A line's names wholly inside its `cell`, from the cell's start.
fn cell_names(names: &Names, cell: &Range<usize>) -> Vec<(Range<usize>, SharedString)> {
    line_local_names(names, cell.start, cell.end)
}

/// Text colours by source range, in source order.
type Tints = [(Range<usize>, Hsla)];

/// The part of `tints` inside `within`, from its start.
fn tints_within(tints: &Tints, within: &Range<usize>) -> Vec<(Range<usize>, Hsla)> {
    (tints.iter())
        .take_while(|(r, _)| r.start < within.end)
        .filter_map(|(r, tint)| {
            let (s, e) = (r.start.max(within.start), r.end.min(within.end));
            (s < e).then(|| (s - within.start..e - within.start, *tint))
        })
        .collect()
}

/// The colours of the line at `start..end`, from its start. `rest` drops the
/// ones that end before it, so ask for lines in source order.
pub(crate) fn next_line_tints(
    rest: &mut &Tints,
    start: usize,
    end: usize,
) -> Vec<(Range<usize>, Hsla)> {
    while let [(first, _), later @ ..] = *rest
        && first.end <= start
    {
        *rest = later;
    }
    tints_within(rest, &(start..end))
}

/// Byte ranges of the `<br>`, `<br/>` and `<br />` tags in a table cell:
/// the shared rule, which the phones' grids draw too.
pub(crate) fn cell_breaks(content: &str) -> Vec<Range<usize>> {
    mdoc_markdown::tables::table_cell_breaks(content)
}

/// One line of a table cell, shaped at the cell's width: what stands between
/// two `<br>`, or one visual row of it when it wraps and holds right-to-left
/// text, which gpui does not wrap in reading order.
pub(crate) struct CellLine {
    pub(crate) line: WrappedLine,
    /// Display index → byte offset within the whole cell.
    pub(crate) map: Vec<usize>,
    /// The line's byte range within the cell, tags excluded. One that only
    /// goes on with a name begun above starts past every offset, so the
    /// name's start is found on its first line.
    pub(crate) range: Range<usize>,
    /// Visual rows the segment takes (its wraps + 1).
    pub(crate) rows: usize,
}

/// Row `t`'s cell `c` as its lines, each name in the wording and colour it
/// is drawn in. Every path of a drawn table shapes a cell through this, so
/// its height, paint, caret, clicks and underlines agree.
fn row_cell_lines(
    window: &mut Window,
    t: &TableRow,
    c: usize,
    font: &Font,
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
) -> Vec<CellLine> {
    let (Some(content), Some(range)) = (t.cells.get(c), t.cell_ranges.get(c)) else {
        return Vec::new();
    };
    let tints = tints_within(&t.tints, range);
    let names = cell_names(&t.names, range);
    shape_cell_lines(
        window, content, font, font_size, wrap, color, &tints, &names,
    )
}

/// A cell's styled display, runs and display-to-source map: `names` drawn in
/// their wording and runs recoloured over `tints` (cell-local source ranges).
fn cell_runs(
    content: &str,
    font: &Font,
    color: Hsla,
    tints: &[(Range<usize>, Hsla)],
    names: &Names,
) -> (String, Vec<TextRun>, Vec<usize>) {
    let mut style = markdown_syntax::search_style();
    style.code = color;
    style.link = color;
    style.mono = font.clone();
    let mut shown = markdown_syntax::hidden_runs(content, font, color, &[], 0, &style);
    if !names.is_empty() {
        shown = markdown_syntax::splice_names(&shown.0, &shown.1, &shown.2, names);
    }
    if !tints.is_empty() {
        shown.1 = tint_runs(&shown.0, &shown.1, Some(&shown.2), tints);
    }
    shown
}

/// Shape a cell as its `<br>`-separated lines. The whole cell is styled first,
/// so bold or a link spanning a `<br>` keeps its formatting on both lines; the
/// styled text is then cut at the tags.
#[allow(clippy::too_many_arguments)]
fn shape_cell_lines(
    window: &mut Window,
    content: &str,
    font: &Font,
    font_size: Pixels,
    wrap: Option<Pixels>,
    color: Hsla,
    tints: &[(Range<usize>, Hsla)],
    names: &Names,
) -> Vec<CellLine> {
    let (display, runs, map) = cell_runs(content, font, color, tints, names);
    let shown = |at: usize| map.partition_point(|&m| m < at).min(display.len());
    // Where the source goes on from display byte `from`, within its line.
    let goes_on = |from: usize, to: usize| {
        let before = map[from.saturating_sub(1)];
        let own = map[from..=to].iter().find(|&&m| from == 0 || m > before);
        own.copied().unwrap_or(usize::MAX)
    };
    // The tags, which show literally: each one's display bytes, with its
    // source range unless it is in a name's wording.
    let mut tags: Vec<(Range<usize>, Option<Range<usize>>)> = (cell_breaks(content).into_iter())
        .filter(|tag| {
            !names
                .iter()
                .any(|(name, _)| name.start <= tag.start && tag.end <= name.end)
        })
        .map(|tag| (shown(tag.start)..shown(tag.end), Some(tag)))
        .collect();
    for (name, wording) in names {
        let at = shown(name.start);
        if display[at..].starts_with(&**wording) {
            let own = cell_breaks(wording).into_iter();
            tags.extend(own.map(|tag| (at + tag.start..at + tag.end, None)));
        }
    }
    tags.sort_by_key(|(tag, _)| tag.start);
    // Each line: its display bytes and its source range between tags.
    let mut lines = Vec::new();
    let (mut from, mut source_from) = (0, Some(0));
    for (tag, source) in tags {
        let start = source_from.unwrap_or_else(|| goes_on(from, tag.start));
        let end = source
            .as_ref()
            .map_or(map[tag.start], |source| source.start);
        lines.push((from..tag.start, start..end));
        from = tag.end;
        source_from = source.map(|source| source.end);
    }
    let start = source_from.unwrap_or_else(|| goes_on(from, display.len()));
    lines.push((from..display.len(), start..content.len()));
    let mut shaped = Vec::new();
    for (bytes, range) in lines {
        let (text, line_runs, line_map) = if bytes.is_empty() {
            // An empty line still takes a row; shape a space for its geometry.
            let run = TextRun {
                len: 1,
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let at = match range.start {
                usize::MAX => map[bytes.start],
                at => at,
            };
            (" ".to_string(), vec![run], vec![at, at])
        } else {
            let mut cut = Vec::new();
            let mut at = 0;
            for run in &runs {
                let (a, b) = (at.max(bytes.start), (at + run.len).min(bytes.end));
                if a < b {
                    cut.push(TextRun {
                        len: b - a,
                        ..run.clone()
                    });
                }
                at += run.len;
            }
            (
                display[bytes.clone()].to_string(),
                cut,
                map[bytes.start..=bytes.end].to_vec(),
            )
        };
        let line = window
            .text_system()
            .shape_text(text.clone().into(), font_size, &line_runs, wrap, None)
            .ok()
            .and_then(|lines| lines.into_iter().next());
        let Some(line) = line else {
            continue;
        };
        let rows = line.wrap_boundaries().len() + 1;
        if rows > 1 && mdoc_markdown::syntax::contains_rtl(&text) {
            for row in gpui_bidi::layout_rows(&text, &line_runs, wrap, font_size, window) {
                let (from, to) = (row.start, row.start + row.len);
                let start = match from {
                    0 => range.start,
                    _ => goes_on(bytes.start + from, bytes.start + to),
                };
                shaped.push(CellLine {
                    line: row.line,
                    range: start..line_map[to],
                    map: line_map[from..=to].to_vec(),
                    rows: 1,
                });
            }
            continue;
        }
        shaped.push(CellLine {
            line,
            map: line_map,
            range,
            rows,
        });
    }
    shaped
}

/// The cell line holding byte `offset`: an offset inside a `<br>` tag belongs
/// to the end of the line before it. Returns the line's index and the rows above it.
fn cell_line_at(lines: &[CellLine], offset: usize) -> (usize, usize) {
    let index = lines
        .iter()
        .rposition(|line| line.range.start <= offset)
        .unwrap_or(0);
    (index, lines[..index].iter().map(|line| line.rows).sum())
}

/// A wide table's scroll thumb — its visual rect, (padded) grab rect, and
/// the mapping from thumb travel to content scroll. Built in prepaint (with
/// a hand-cursor hitbox), drawn in paint, committed for drag hit-tests.
#[derive(Clone, Copy)]
pub(crate) struct TableThumb {
    pub(crate) track: Bounds<Pixels>,
    pub(crate) rect: Bounds<Pixels>,
    pub(crate) grab: Bounds<Pixels>,
    /// Header row — the table's `table_scroll_x` key.
    pub(crate) header: usize,
    /// Content px scrolled per px of thumb travel.
    pub(crate) factor: f32,
    pub(crate) color: Hsla,
}

/// The table content's LEFT x, given the note column's `origin`/`width`, the
/// table's `total` width and its already-clamped horizontal scroll `sx`.
///
/// LTR starts at the column's left edge, level with the text, and scrolls
/// leftward. An RTL table mirrors it (#66): the grid hugs the RIGHT edge and
/// its scroll reveals content to the left. Either way the row handles live
/// in the page's margin beside the grid, `TABLE_GUTTER` wide.
///
/// The single source for every x on a table: paint, hit-tests, the caret,
/// the resize bands and the add/delete affordances all derive from it, so
/// they cannot drift apart.
pub(crate) fn table_left_x(
    origin: Pixels,
    width: Pixels,
    total: Pixels,
    sx: Pixels,
    rtl: bool,
) -> Pixels {
    if rtl {
        origin + width - total + sx
    } else {
        origin - sx
    }
}

/// The header row of the table that `t` (the grid row at line `row`) belongs
/// to — the key of its horizontal-scroll entry.
fn table_header_row(t: &TableRow, row: usize) -> usize {
    match t.body_index {
        Some(b) => row.saturating_sub(b + 2),
        None if t.is_separator => row.saturating_sub(1),
        None => row,
    }
}

/// The width available to cell `c` of a row with `cells_len` cells: a short
/// row's LAST cell spans the remaining columns (reader parity — e.g. a
/// two-cell header over a wider body), otherwise its own column.
/// Distance from the table's LEFT edge to column `c`'s left edge.
///
/// Mirrored for an RTL table, so column 0 sits at the right — matching the
/// reader's `flex_row_reverse`. Every place that turns a column into an x goes
/// through this: paint, caret, selection bands, resize grips. They have to
/// agree, or clicking lands in a different cell than the one drawn there.
pub(crate) fn col_offset(col_widths: &[Pixels], cells_len: usize, c: usize, rtl: bool) -> Pixels {
    let before: Pixels = col_widths[..c.min(col_widths.len())].iter().copied().sum();
    if !rtl {
        return before;
    }
    let total: Pixels = col_widths.iter().copied().sum();
    total - before - cell_span_width(col_widths, cells_len, c)
}

pub(crate) fn cell_span_width(col_widths: &[Pixels], cells_len: usize, c: usize) -> Pixels {
    if c + 1 == cells_len && cells_len < col_widths.len() {
        col_widths[c..].iter().copied().sum()
    } else {
        col_widths.get(c).copied().unwrap_or(px(0.))
    }
}

pub(crate) fn table_row_wrap_rows(
    window: &mut Window,
    t: &TableRow,
    font: &Font,
    font_size: Pixels,
) -> usize {
    let pad = px(TABLE_CELL_PAD);
    let cf = cell_font(font, t.is_header);
    let mut rows = 1;
    for c in 0..t.cells.len() {
        let cw = cell_span_width(&t.col_widths, t.cells.len(), c);
        if cw == px(0.) {
            continue;
        }
        let avail = (cw - pad * 2.).max(px(8.));
        let lines = row_cell_lines(window, t, c, &cf, font_size, Some(avail), Hsla::default());
        rows = rows.max(lines.iter().map(|line| line.rows).sum());
    }
    rows
}

/// The cell a source column `col` (line-local) falls in for a table row — clamped
/// to the nearest cell when `col` is in a pipe/space between cells.
/// A cell's font, text width and per-line alignment offset, as painted.
/// Each `<br>` line aligns on its own; alignment shifts only unwrapped
/// content (a wrapped line fills its width).
fn cell_layout(
    t: &TableRow,
    cell: usize,
    font: &Font,
) -> (Font, Pixels, impl Fn(Pixels) -> Pixels) {
    let pad = px(TABLE_CELL_PAD);
    let cw = cell_span_width(&t.col_widths, t.cells.len(), cell);
    let avail = (cw - pad * 2.).max(px(8.));
    let align = t.aligns.get(cell).cloned();
    let rtl = t.rtl;
    let align_off = move |full_w: Pixels| {
        if full_w > avail {
            px(0.)
        } else {
            match align {
                Some(markdown_syntax::Align::Center) => (avail - full_w).max(px(0.)) / 2.,
                Some(markdown_syntax::Align::Right) => (avail - full_w).max(px(0.)),
                // Unaligned cells follow the table's direction — same rule the
                // paint uses, so the hit-test matches what's on screen.
                _ if rtl => (avail - full_w).max(px(0.)),
                _ => px(0.),
            }
        }
    };
    (cell_font(font, t.is_header), avail, align_off)
}

/// Where visual row `row` of `line` starts and ends, as display indices, and
/// its width: each row is aligned in its cell on its own.
fn visual_row(line: &WrappedLine, row: usize) -> (Range<usize>, Pixels) {
    let layout = &line.unwrapped_layout;
    let wrap = |k: usize| {
        let wrap = line.wrap_boundaries().get(k)?;
        Some(layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index)
    };
    let start = row.checked_sub(1).and_then(wrap).unwrap_or(0);
    let Some(end) = wrap(row) else {
        return (start..line.len(), layout.width - layout.x_for_index(start));
    };
    let width = layout.x_for_index(end) - layout.x_for_index(start);
    (start..end, width)
}

/// A caret's position in one shaped cell line with affinity: on a wrap
/// boundary, the upper row's end upstream, else the lower row's start.
fn cell_line_pos(
    wl: &WrappedLine,
    display: usize,
    line_h: Pixels,
    upstream: bool,
) -> Option<Point<Pixels>> {
    if !upstream
        && let Some(k) = wl
            .wrap_boundaries()
            .iter()
            .position(|w| wl.unwrapped_layout.runs[w.run_ix].glyphs[w.glyph_ix].index == display)
    {
        return Some(point(px(0.), line_h * (k + 1) as f32));
    }
    wl.position_for_index(display, line_h)
}

fn table_cell_at(t: &TableRow, col: usize) -> usize {
    t.cell_ranges
        .iter()
        .position(|r| col <= r.end)
        .unwrap_or(t.cell_ranges.len().saturating_sub(1))
}

/// Screen position of the caret at source column `col` (line-local) inside a
/// table row's rendered cells: `(x, cell_index, in_cell_offset)`. Mirrors
/// `paint_table_row`'s layout (cumulative column widths + pad + alignment).
pub(crate) fn table_caret_pos(
    t: &TableRow,
    col: usize,
    left: Pixels,
    font: &Font,
    font_size: Pixels,
    window: &mut Window,
    upstream: bool,
) -> Option<(Pixels, Pixels, usize, usize)> {
    if t.cell_ranges.is_empty() {
        return None;
    }
    let pad = px(TABLE_CELL_PAD);
    let cell = table_cell_at(t, col);
    let range = t.cell_ranges.get(cell)?;
    let content = t.cells.get(cell)?;
    let in_cell = col.saturating_sub(range.start).min(content.len());
    let cell_x = left + col_offset(&t.col_widths, t.cell_ranges.len(), cell, t.rtl);
    // The header is bold, so shape with the bold font or the caret lands left of
    // the (wider) bold glyphs; position_for_index gives the exact kerned x — and,
    // shaped at the cell's width, the wrap row's y for drag-narrowed columns.
    let (cf, avail, align_off) = cell_layout(t, cell, font);
    let line_h = font_size * LINE_HEIGHT_RATIO;
    let lines = row_cell_lines(
        window,
        t,
        cell,
        &cf,
        font_size,
        Some(avail),
        Hsla::default(),
    );
    let (index, above) = cell_line_at(&lines, in_cell);
    let CellLine {
        line: wl,
        map: source_map,
        range,
        ..
    } = lines.get(index)?;
    let in_line = in_cell.min(range.end);
    let display_offset = source_map
        .partition_point(|&offset| offset < in_line)
        .min(source_map.len().saturating_sub(1));
    let mut pos = cell_line_pos(wl, display_offset, line_h, upstream).unwrap_or_default();
    let align_off = align_off(visual_row(wl, (pos.y / line_h).round() as usize).1);
    pos.y += line_h * above as f32;
    // A cell holding right-to-left text needs the same index↔x map the rest of
    // the editor uses: gpui's `position_for_index` collapses every offset in an
    // RTL run onto one x, which is a caret that won't move through the word.
    // Such a line is one visual row.
    if mdoc_markdown::syntax::contains_rtl(&wl.text) {
        let map = gpui_bidi::map_of_wrapped(wl, source_map.len().saturating_sub(1));
        pos.x = px(map.x_for_index(display_offset));
    }
    Some((cell_x + pad + align_off + pos.x, pos.y, cell, in_cell))
}

/// The byte offset within `content` whose rendered x (from the text's left edge)
/// is closest to `target` — hit-tests a click inside a table cell, using the
/// shaped line so it matches the kerned glyphs.
#[allow(clippy::too_many_arguments)]
fn cell_offset_for_point(
    t: &TableRow,
    cell: usize,
    target: Point<Pixels>,
    wrap: Pixels,
    align: impl Fn(Pixels) -> Pixels,
    font: &Font,
    font_size: Pixels,
    window: &mut Window,
) -> (usize, bool) {
    let line_h = font_size * LINE_HEIGHT_RATIO;
    let lines = row_cell_lines(
        window,
        t,
        cell,
        font,
        font_size,
        Some(wrap),
        Hsla::default(),
    );
    // The `<br>` line under the pointer: rows stack from the cell's top.
    let mut top = px(0.);
    let mut found = None;
    for (i, line) in lines.iter().enumerate() {
        let height = line_h * line.rows as f32;
        if target.y < top + height || i + 1 == lines.len() {
            found = Some(line);
            break;
        }
        top += height;
    }
    let Some(CellLine {
        line: wl,
        map: source_map,
        ..
    }) = found
    else {
        return (0, false);
    };
    let y = (target.y - top)
        .max(px(0.))
        .min(wl.size(line_h).height - px(1.));
    let row = (f32::from(y) / f32::from(line_h).max(1.0)).floor().max(0.) as usize;
    let x = (target.x - align(visual_row(wl, row).1)).max(px(0.));
    if mdoc_markdown::syntax::contains_rtl(&wl.text) {
        // Same reason as the caret above, in reverse.
        let map = gpui_bidi::map_of_wrapped(wl, source_map.len().saturating_sub(1));
        return (
            source_map[map.index_for_x(f32::from(x)).min(source_map.len() - 1)],
            false,
        );
    }
    let (Ok(i) | Err(i)) = wl.closest_index_for_position(point(x, y), line_h);
    // Past a wrapped row's end: that row's wrap boundary, kept on the row.
    let ends_row = wl
        .wrap_boundaries()
        .get(row)
        .is_some_and(|w| wl.unwrapped_layout.runs[w.run_ix].glyphs[w.glyph_ix].index == i);
    (source_map[i.min(source_map.len() - 1)], ends_row)
}

/// Where the source columns `cols` of a row are drawn, `left` being the
/// table's: a box for each visual row of each cell they reach, the spaces at
/// its ends left out, its top from the row's first line of text.
pub(crate) fn cell_range_boxes(
    t: &TableRow,
    cols: Range<usize>,
    left: Pixels,
    font: &Font,
    font_size: Pixels,
    window: &mut Window,
) -> Vec<Bounds<Pixels>> {
    let line_h = font_size * LINE_HEIGHT_RATIO;
    let mut boxes = Vec::new();
    for (c, cell) in t.cell_ranges.iter().enumerate() {
        let (from, to) = (cols.start.max(cell.start), cols.end.min(cell.end));
        if from >= to {
            continue;
        }
        let (from, to) = (from - cell.start, to - cell.start);
        let x = left + col_offset(&t.col_widths, t.cells.len(), c, t.rtl) + px(TABLE_CELL_PAD);
        let (cf, avail, align_off) = cell_layout(t, c, font);
        let mut top = px(0.);
        let lines = row_cell_lines(window, t, c, &cf, font_size, Some(avail), Hsla::default());
        for CellLine {
            line, map, rows, ..
        } in lines
        {
            let shown = |at: usize| map.partition_point(|&offset| offset < at).min(line.len());
            let (a, b) = (shown(from), shown(to));
            let text: &str = &line.text;
            let layout = &line.unwrapped_layout;
            let mut add = |row: usize, x0: Pixels, x1: Pixels, row_w: Pixels| {
                let origin = point(x + align_off(row_w) + x0, top + line_h * row as f32);
                boxes.push(Bounds::new(origin, size(x1 - x0, line_h)));
            };
            if mdoc_markdown::syntax::contains_rtl(text) {
                let bidi = gpui_bidi::map_of_wrapped(&line, line.len());
                let word = text.get(a..b).unwrap_or_default().trim_end();
                for (x0, x1) in bidi.rects_for_range(a..a + word.len()) {
                    add(0, px(x0), px(x1), line.width());
                }
            } else {
                for row in 0..rows {
                    let (shown, width) = visual_row(&line, row);
                    let (a, b) = (a.max(shown.start), b.min(shown.end));
                    if a >= b {
                        continue;
                    }
                    let word = text[a..b].trim_start();
                    let a = b - word.len();
                    let b = a + word.trim_end().len();
                    if a < b {
                        let x = |index| layout.x_for_index(index) - layout.x_for_index(shown.start);
                        add(row, x(a), x(b), width);
                    }
                }
            }
            top += line_h * rows as f32;
        }
    }
    boxes
}

/// Paint a table row as a grid (W4c): a top border (+ bottom on the last row),
/// a left border per column + a right outer border, and each cell's text aligned
/// within its (content-fit) column. A separator row is a single horizontal rule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_table_row(
    t: &TableRow,
    origin: Point<Pixels>,
    row_h: Pixels,
    font: &Font,
    font_size: Pixels,
    line_h: Pixels,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    use markdown_syntax::TableStyle;
    let thick = px(1.);
    // The collapsed `|---|` separator draws nothing — the outer box + the next
    // row's top divider form the header/body border.
    if t.is_separator {
        return;
    }
    let style = t.style;
    let vlines = matches!(style, TableStyle::Grid);
    // A single rule under the header (Striped/Minimal) vs a divider under every
    // row (Grid) vs none (Header).
    let header_rule = matches!(style, TableStyle::Striped | TableStyle::Minimal);
    let table_w = t.col_widths.iter().sum();
    // Row shading (painted first, behind everything): the header for the Header
    // style; alternate body rows for Striped.
    let shaded = match style {
        TableStyle::Header => t.is_header,
        TableStyle::Striped => t.body_index.is_some_and(|b| b % 2 == 1),
        _ => false,
    };
    if shaded {
        window.paint_quad(fill(Bounds::new(origin, size(table_w, row_h)), t.shade));
    }
    // Horizontal divider at the row's top: under every row (Grid, header excepted —
    // the box covers it), or just under the header (Striped/Minimal: the first body
    // row's top), or never (Header).
    let top_divider = if matches!(style, TableStyle::Grid) {
        !t.is_header
    } else {
        header_rule && t.body_index == Some(0)
    };
    if top_divider {
        window.paint_quad(fill(Bounds::new(origin, size(table_w, thick)), t.border));
    }
    let pad = px(TABLE_CELL_PAD);
    let mut cell_font = font.clone();
    if t.is_header {
        cell_font.weight = gpui::FontWeight::BOLD;
    }
    for (c, &cw) in t.col_widths.iter().enumerate() {
        let x = origin.x + col_offset(&t.col_widths, t.cells.len(), c, t.rtl);
        // Inner cell separator at the left of every cell except the first (Grid
        // only; the other styles drop vertical lines). A short row draws no
        // dividers past its last cell — that cell spans the remaining columns.
        if vlines && c > 0 && c < t.cells.len() {
            // The divider goes on the column's LEADING edge — its right on an
            // RTL table, where reading starts.
            let dx = if t.rtl { x + cw - thick } else { x };
            window.paint_quad(fill(
                Bounds::new(point(dx, origin.y), size(thick, row_h)),
                t.border,
            ));
        }
        if t.cells.get(c).is_some_and(|s| !s.is_empty()) {
            // Shaped at the cell's width so a drag-narrowed column word-wraps
            // (the row height already reserves the wrap rows). Top-anchored at
            // the single-line pad, not centered — wraps grow downward. A short
            // row's last cell spans the remaining columns.
            let cw = cell_span_width(&t.col_widths, t.cells.len(), c);
            let avail = (cw - pad * 2.).max(px(8.));
            let align = match t.aligns.get(c) {
                Some(markdown_syntax::Align::Center) => gpui::TextAlign::Center,
                Some(markdown_syntax::Align::Right) => gpui::TextAlign::Right,
                // No explicit alignment: follow the table's direction, so
                // RTL cells start at the right like their text does.
                _ if t.rtl => gpui::TextAlign::Right,
                _ => gpui::TextAlign::Left,
            };
            let clip = Bounds::new(
                point(x + pad, origin.y + px(6.)),
                size(avail, (row_h - px(12.)).max(line_h)),
            );
            let mut y = origin.y + px(6.);
            for line in row_cell_lines(window, t, c, &cell_font, font_size, Some(avail), color) {
                let _ = line
                    .line
                    .paint(point(x + pad, y), line_h, align, Some(clip), window, cx);
                y += line_h * line.rows as f32;
            }
        }
    }
}

/// An in-progress table column-border drag (issue #16): identifies the column
/// by its table's header line + index, and carries the live width the shaping
/// applies each frame; release writes it into the marker's `cols=` list.
#[derive(Clone)]
pub(crate) struct TableColResize {
    header_row: usize,
    col: usize,
    start_x: Pixels,
    orig: f32,
    width: f32,
    /// Display widths at the start of the drag, after viewport fitting.
    widths: std::rc::Rc<Vec<Pixels>>,
}

impl TableColResize {
    /// A drag of column `col`'s border in the table at `header_row`, grabbed
    /// at `start_x` while the column was `width` wide.
    pub(crate) fn start(
        header_row: usize,
        col: usize,
        start_x: Pixels,
        width: f32,
        widths: std::rc::Rc<Vec<Pixels>>,
    ) -> Self {
        Self {
            header_row,
            col,
            start_x,
            orig: width,
            width,
            widths,
        }
    }

    /// The pointer moved to `x`: the grab width plus the travel, floored so
    /// the column can't vanish.
    pub(crate) fn track(&mut self, x: Pixels) {
        self.width = (self.orig + f32::from(x - self.start_x)).max(24.);
    }

    /// Whether the column is to be another width than before.
    pub(crate) fn moved(&self) -> bool {
        self.width != self.orig
    }

    pub(crate) fn header_row(&self) -> usize {
        self.header_row
    }

    pub(crate) fn col(&self) -> usize {
        self.col
    }

    pub(crate) fn width(&self) -> f32 {
        self.width
    }

    pub(crate) fn widths(&self) -> &[Pixels] {
        &self.widths
    }
}

/// A column-resize grip: a slim band over one column's right border in the
/// hovered table (issue #16). Dragging it resizes that column live.
pub(crate) struct ColResizeGrip {
    pub(crate) band: Bounds<Pixels>,
    pub(crate) hit: Hitbox,
    pub(crate) header_row: usize,
    pub(crate) col: usize,
    pub(crate) width: f32,
    /// The border's x + the table's vertical extent, for painting the accent
    /// line while hovered/dragged.
    pub(crate) x: Pixels,
    pub(crate) top: Pixels,
    pub(crate) bottom: Pixels,
    pub(crate) accent: Hsla,
}
