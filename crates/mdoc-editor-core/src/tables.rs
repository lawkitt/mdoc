//! Table commands (Word-style): insert, delete and duplicate rows; insert and
//! delete columns; column alignment; the table's style marker; deleting the
//! table. Each returns its one edit — the replaced range, its text and the
//! caret after it — and changes nothing it does not need to: no padding or
//! realigning beyond the rows a command rewrites.

use std::ops::Range;

use mdoc_markdown::syntax::{TableStyle, table_marker_text, table_style_marker};
use mdoc_markdown::tables::{Align, TableRegion, table_cell_ranges, table_cell_spans, table_cells};

use crate::Blocks;
use crate::text::{line_end, line_starts, row_col};

/// One edit with the caret after it.
pub type TableEdit = (Range<usize>, String, usize);

/// A column's edits, one a row and in order, with the caret after them: the
/// text of every other cell stays untouched, and with it what a host tracks
/// there (its replaced names).
pub type ColumnEdits = (Vec<(Range<usize>, String)>, usize);

/// A column edit applied to every row of a table (insert/delete a cell at index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColEdit {
    Insert(usize),
    Delete(usize),
}

/// The table block holding line `row` as `(header_line, separator_line,
/// end_exclusive, columns)`, or `None` outside a table.
pub fn table_block(blocks: Blocks, row: usize) -> Option<(usize, usize, usize, usize)> {
    let region = blocks.table_at(row)?;
    Some((
        region.lines.start,
        region.lines.start + 1,
        region.lines.end,
        region.aligns.len().max(1),
    ))
}

/// The table position of `offset` as `(row, cell_index, offset_within_cell)`,
/// or `None` outside a table. Lets structural edits keep the caret put.
pub fn cell_pos(source: &str, blocks: Blocks, offset: usize) -> Option<(usize, usize, usize)> {
    // Prepaint asks on every frame; stay off the whole-document line table.
    let offset = offset.min(source.len());
    let (row, line_col) = row_col(source, offset);
    table_block(blocks, row)?;
    let row_start = offset - line_col;
    let row_end = source[row_start..]
        .find('\n')
        .map_or(source.len(), |i| row_start + i);
    let line = &source[row_start..row_end];
    let ranges = table_cell_ranges(line);
    let cell = ranges
        .iter()
        .position(|r| line_col <= r.end)
        .unwrap_or(ranges.len().saturating_sub(1));
    let in_cell = ranges
        .get(cell)
        .map_or(0, |r| line_col.saturating_sub(r.start).min(r.len()));
    Some((row, cell, in_cell))
}

/// Byte offset of `(row, cell, offset_within_cell)` in `source`, clamping
/// the cell + offset to what that row actually has.
pub fn caret_pos_for_cell(source: &str, row: usize, cell: usize, in_cell: usize) -> usize {
    let starts = line_starts(source);
    let Some(&row_start) = starts.get(row) else {
        return source.len();
    };
    let line = &source[row_start..line_end(source, row)];
    let ranges = table_cell_ranges(line);
    if ranges.is_empty() {
        return row_start;
    }
    let r = &ranges[cell.min(ranges.len() - 1)];
    // Keep the caret strictly inside the cell, before its closing pipe — an
    // empty cell's trimmed range collapses onto that pipe (the line end for the
    // last cell), which would drop the caret out of the rendered table.
    let bytes = line.as_bytes();
    let last = (r.end..bytes.len())
        .find(|&i| bytes[i] == b'|')
        .map_or(bytes.len(), |pipe| pipe.saturating_sub(1));
    let mut col = (r.start + in_cell).min(last);
    // An offset carried over from another cell can fall inside a character.
    while !line.is_char_boundary(col) {
        col -= 1;
    }
    row_start + col
}

/// The column holding `offset` as the cells read it
/// ([`crate::cells::cell_at`]): a last cell left without its closing pipe
/// counts, and the spaces before a pipe belong to the cell they pad. Falls
/// back to [`cell_pos`] in a table the view does not draw.
fn caret_column(source: &str, blocks: Blocks, offset: usize) -> Option<usize> {
    crate::cells::cell_at(source, offset)
        .map(|cell| cell.column)
        .or_else(|| cell_pos(source, blocks, offset).map(|(_, cell, _)| cell))
}

fn applied(source: &str, range: &Range<usize>, text: &str) -> String {
    source[..range.start].to_owned() + text + &source[range.end..]
}

/// Insert an empty row above/below the caret's row; the caret moves into the
/// new row's cell in its own column. `None` outside a table.
pub fn insert_row(source: &str, blocks: Blocks, cursor: usize, below: bool) -> Option<TableEdit> {
    let (row, _, _) = cell_pos(source, blocks, cursor)?;
    let cell = caret_column(source, blocks, cursor)?;
    let (header, sep, _end, cols) = table_block(blocks, row)?;
    // From the header a new row always lands below the separator (the first
    // body row); above/below a body row is literal.
    let after = if row == header {
        sep
    } else if below {
        row
    } else {
        (row - 1).max(sep)
    };
    let new_row = format!("\n|{}", "  |".repeat(cols));
    let pos = line_end(source, after);
    let range = pos..pos;
    let caret = caret_pos_for_cell(&applied(source, &range, &new_row), after + 1, cell, 0);
    Some((range, new_row, caret))
}

/// Return in a table's last row: a new row below it, the caret
/// in the new row's cell in its own column. On a last body row whose cells
/// are all empty that row goes and the caret leaves the table onto a fresh
/// line below it ([`crate::enter::table_exit_edit`]), as an empty item ends
/// a list; a table of only a header row keeps it and is left the same way.
/// `None` outside a table's last row.
pub fn return_in_last_row(source: &str, blocks: Blocks, cursor: usize) -> Option<TableEdit> {
    let (row, _, _) = cell_pos(source, blocks, cursor)?;
    let (header, sep, end, _cols) = table_block(blocks, row)?;
    let last = if end == sep + 1 { header } else { end - 1 };
    if row != last {
        return None;
    }
    let line = &source[line_starts(source)[row]..line_end(source, row)];
    if table_cells(line).iter().any(|c| !c.trim().is_empty()) {
        return insert_row(source, blocks, cursor, true);
    }
    let (range, text) = if row == header {
        let (range, text, _) = crate::enter::table_exit_edit(source, end - 1);
        (range, text)
    } else {
        // The empty row and its newline give way to the exit's blank line.
        (
            line_end(source, row - 1)..line_end(source, row),
            "\n\n".into(),
        )
    };
    let caret = range.start + text.len();
    Some((range, text, caret))
}

/// Delete the caret's table row (body rows only — the header + separator stay).
/// The caret keeps its cell + in-cell offset, landing on the row that takes the
/// deleted row's place. `None` outside a table body row.
pub fn delete_row(source: &str, blocks: Blocks, cursor: usize) -> Option<TableEdit> {
    let (row, cell, in_cell) = cell_pos(source, blocks, cursor)?;
    let (header, sep, end, _cols) = table_block(blocks, row)?;
    if row == header || row == sep {
        return None;
    }
    let start = line_starts(source)[row];
    let line_end = line_end(source, row);
    // Remove the line + its trailing newline; for the last line, eat the
    // preceding newline instead so no blank line is left behind.
    let range = if line_end < source.len() {
        start..line_end + 1
    } else {
        start.saturating_sub(1)..line_end
    };
    // Stay at the same cell/offset, on the row now at this position (shifted
    // up), or the header if no body rows remain.
    let target = if end <= sep + 2 {
        header
    } else {
        row.min(end - 2)
    };
    let caret = caret_pos_for_cell(&applied(source, &range, ""), target, cell, in_cell);
    Some((range, String::new(), caret))
}

/// Delete the whole table the caret is in — its grid lines plus an optional
/// `<!-- table:STYLE -->` marker line directly above — joining the surrounding
/// text. The caret lands where the table was.
pub fn delete_table(source: &str, blocks: Blocks, cursor: usize) -> Option<TableEdit> {
    let (row, _) = row_col(source, cursor);
    let (header, _sep, end, _cols) = table_block(blocks, row)?;
    let starts = line_starts(source);
    let mut first = header;
    if first > 0 && table_style_marker(&source[starts[first - 1]..starts[first] - 1]).is_some() {
        first -= 1;
    }
    let line_end_last = line_end(source, end - 1);
    // Remove the table's lines + the trailing newline; at the document end, eat
    // the preceding newline instead so no blank line is left behind.
    let range = if line_end_last < source.len() {
        starts[first]..line_end_last + 1
    } else {
        starts[first].saturating_sub(1)..line_end_last
    };
    let caret = range.start.min(source.len() - range.len());
    Some((range, String::new(), caret))
}

/// Duplicate the caret's row below itself (the header duplicates as the
/// first body row). The caret lands in the copy, same cell + offset.
pub fn duplicate_row(source: &str, blocks: Blocks, cursor: usize) -> Option<TableEdit> {
    let (row, cell, in_cell) = cell_pos(source, blocks, cursor)?;
    let (_header, sep, _end, _cols) = table_block(blocks, row)?;
    if row == sep {
        return None;
    }
    let starts = line_starts(source);
    let line = &source[starts[row]..line_end(source, row)];
    // A duplicated header lands below the separator (as a body row).
    let after = if row + 1 == sep { sep } else { row };
    let insert = format!("\n{line}");
    let pos = line_end(source, after);
    let range = pos..pos;
    let caret = caret_pos_for_cell(&applied(source, &range, &insert), after + 1, cell, in_cell);
    Some((range, insert, caret))
}

/// Set the alignment of column `cell` of the table holding the caret by
/// rewriting that table's `|---|` separator row; the caret stays put. `None`
/// outside a table or past its columns.
pub fn set_align(
    source: &str,
    blocks: Blocks,
    cursor: usize,
    cell: usize,
    align: Align,
) -> Option<TableEdit> {
    let (row, _) = row_col(source, cursor);
    let region = blocks.table_at(row)?;
    let mut aligns = region.aligns.clone();
    if cell >= aligns.len() {
        return None;
    }
    aligns[cell] = align;
    let sep_row = region.lines.start + 1;
    let mut new_sep = String::from("|");
    for a in &aligns {
        new_sep.push_str(match a {
            Align::Left => " :-- |",
            Align::Center => " :-: |",
            Align::Right => " --: |",
        });
    }
    let starts = line_starts(source);
    let sep_start = starts[sep_row];
    let sep_end = starts.get(sep_row + 1).map_or(source.len(), |&s| s - 1);
    let delta = new_sep.len() as isize - (sep_end - sep_start) as isize;
    let caret = if cursor >= sep_end {
        (cursor as isize + delta).max(0) as usize
    } else {
        cursor
    };
    Some((sep_start..sep_end, new_sep, caret))
}

/// The marker text that gives `region` the style named `name` (`None` =
/// Grid, the default), keeping its drag-resized `cols=` widths.
pub fn style_marker(region: &TableRegion, name: Option<&str>) -> Option<String> {
    let style = TableStyle::from_name(name.unwrap_or("grid")).unwrap_or_default();
    table_marker_text(style, region.col_widths_attr.as_deref())
}

/// Rewrite (or insert/remove) the marker line above `region` to say
/// `marker` (`None` = no marker needed). `cell_pos` is the caret's table
/// position, which it keeps; without one the caret (`old_caret`) shifts by
/// the edit. `None` when neither a marker nor a new one exists.
pub fn rewrite_marker(
    source: &str,
    region: &TableRegion,
    marker: Option<String>,
    cell_pos: Option<(usize, usize, usize)>,
    old_caret: usize,
) -> Option<TableEdit> {
    let starts = line_starts(source);
    let (range, new) = match (region.marker_line, marker) {
        // Marker present → replace its line, or remove it (with the newline).
        (Some(m), Some(text)) => (starts[m]..line_end(source, m), text),
        (Some(m), None) => (starts[m]..line_end(source, m) + 1, String::new()),
        // No marker → insert one above the header.
        (None, Some(text)) => (
            starts[region.lines.start]..starts[region.lines.start],
            format!("{text}\n"),
        ),
        (None, None) => return None,
    };
    // The marker edit adds/removes one line ABOVE the table (or replaces in
    // place) — shift the caret's row index to keep it in its cell.
    let row_shift: isize = match (region.marker_line, new.is_empty()) {
        (Some(_), true) => -1,
        (None, false) => 1,
        _ => 0,
    };
    let edited = applied(source, &range, &new);
    let caret = match cell_pos {
        Some((row, cell, in_cell)) => {
            let same_row = (row as isize + row_shift).max(0) as usize;
            caret_pos_for_cell(&edited, same_row, cell, in_cell)
        }
        // Caret wasn't in this table (e.g. a border drag from elsewhere):
        // keep it where it was, shifted by the edit's byte delta — seating
        // it "in a cell" would land it on the marker line and reveal it.
        None => {
            let delta = new.len() as isize - (range.end - range.start) as isize;
            if old_caret >= range.end {
                (old_caret as isize + delta).max(0) as usize
            } else if old_caret > range.start {
                range.start + new.len()
            } else {
                old_caret
            }
        }
    };
    let caret = caret.min(edited.len());
    Some((range, new, caret))
}

/// The edits that insert or delete a cell in every row of the table holding
/// line `row`. A row too short to have the cell stays as it is. `None` (no
/// edit) outside a table or when a delete would remove the last column.
fn column_edits(
    source: &str,
    blocks: Blocks,
    row: usize,
    edit: ColEdit,
) -> Option<Vec<(Range<usize>, String)>> {
    let (header, sep, end, cols) = table_block(blocks, row)?;
    if cols <= 1 && matches!(edit, ColEdit::Delete(_)) {
        return None;
    }
    let starts = line_starts(source);
    let edits: Vec<_> = (header..end)
        .filter_map(|row| {
            let line = &source[starts[row]..line_end(source, row)];
            let cells = table_cell_spans(line);
            let new = if row == sep { " --- |" } else { "  |" };
            let (range, text) = match edit {
                ColEdit::Insert(at) if at < cells.len() => {
                    (cells[at].start..cells[at].start, new.to_string())
                }
                ColEdit::Insert(at) if at == cells.len() => {
                    let end = line.trim_end().len();
                    // A last cell left without its closing pipe gets one.
                    let open = cells.last().is_some_and(|cell| cell.end >= end);
                    (end..end, format!("{}{new}", if open { " |" } else { "" }))
                }
                ColEdit::Delete(0) if cells.len() == 1 => (cells[0].clone(), "  ".into()),
                ColEdit::Delete(at) => {
                    let cell = cells.get(at)?;
                    let pipe = usize::from(line[cell.end..].starts_with('|'));
                    (cell.start..cell.end + pipe, String::new())
                }
                ColEdit::Insert(_) => return None,
            };
            Some((starts[row] + range.start..starts[row] + range.end, text))
        })
        .collect();
    (!edits.is_empty()).then_some(edits)
}

fn applied_all(source: &str, edits: &[(Range<usize>, String)]) -> String {
    let (mut out, mut from) = (String::with_capacity(source.len()), 0);
    for (range, text) in edits {
        out.push_str(&source[from..range.start]);
        out.push_str(text);
        from = range.end;
    }
    out + &source[from..]
}

/// [`column_edits`] as one edit of the whole table.
pub fn rewrite_table_columns(
    source: &str,
    blocks: Blocks,
    row: usize,
    edit: ColEdit,
) -> Option<(Range<usize>, String)> {
    let edits = column_edits(source, blocks, row, edit)?;
    let range = edits.first()?.0.start..edits.last()?.0.end;
    let new = applied_all(source, &edits);
    let text = new[range.start..new.len() - (source.len() - range.end)].to_string();
    Some((range, text))
}

/// Insert an empty column left/right of the caret's column (a cell added to
/// every row; the separator gets a default-left marker). The caret moves
/// into the new column's cell in its own row. `None` outside a
/// table.
pub fn insert_column(
    source: &str,
    blocks: Blocks,
    cursor: usize,
    right: bool,
) -> Option<ColumnEdits> {
    let (row, _, _) = cell_pos(source, blocks, cursor)?;
    let cell = caret_column(source, blocks, cursor)?;
    let at = if right { cell + 1 } else { cell };
    let edits = column_edits(source, blocks, row, ColEdit::Insert(at))?;
    let caret = caret_pos_for_cell(&applied_all(source, &edits), row, at, 0);
    Some((edits, caret))
}

/// Delete the caret's column from every row; the caret stays near where the
/// column was. `None` outside a table, or on the last remaining column.
pub fn delete_column(source: &str, blocks: Blocks, cursor: usize) -> Option<ColumnEdits> {
    let (row, _, in_cell) = cell_pos(source, blocks, cursor)?;
    let cell = caret_column(source, blocks, cursor)?;
    let edits = column_edits(source, blocks, row, ColEdit::Delete(cell))?;
    let caret = caret_pos_for_cell(&applied_all(source, &edits), row, cell, in_cell);
    Some((edits, caret))
}

/// The source of `region` with any `<!-- table:STYLE -->` marker above it
/// (what Copy table copies).
pub fn table_source_range(source: &str, region: &TableRegion) -> Option<Range<usize>> {
    let starts = line_starts(source);
    let first = region.marker_line.unwrap_or(region.lines.start);
    let &start = starts.get(first)?;
    Some(start..line_end(source, region.lines.end - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BlockScan;

    const T: &str = "| a | b |\n| --- | --- |\n| 1 | 2 |\nafter";

    fn run(source: &str, f: impl Fn(&str, Blocks) -> Option<TableEdit>) -> Option<(String, usize)> {
        let scan = BlockScan::new(source);
        let (range, text, caret) = f(source, scan.view())?;
        Some((applied(source, &range, &text), caret))
    }

    #[test]
    fn rows_insert_delete_and_duplicate() {
        let (out, caret) = run(T, |s, b| insert_row(s, b, 2, true)).unwrap();
        assert_eq!(out, "| a | b |\n| --- | --- |\n|  |  |\n| 1 | 2 |\nafter");
        assert_eq!(caret, 26);
        let body = T.find("2 |").unwrap();
        let (out, caret) = run(T, |s, b| delete_row(s, b, body)).unwrap();
        assert_eq!(out, "| a | b |\n| --- | --- |\nafter");
        assert_eq!(caret, caret_pos_for_cell(&out, 0, 1, 0));
        assert_eq!(run(T, |s, b| delete_row(s, b, 2)), None);
        let (out, _) = run(T, |s, b| duplicate_row(s, b, body)).unwrap();
        assert_eq!(out, "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 1 | 2 |\nafter");
    }
}
