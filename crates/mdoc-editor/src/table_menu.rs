//! What a table offers: one list of actions behind its row and column
//! handles, the "+" between two rows or columns, the right-click menu and
//! the host's commands. Nothing shows until the pointer is over the table,
//! and then only in its gutters, never over a cell.

use crate::tables::{TABLE_GUTTER, col_offset};
use crate::{CellAlign, EDGE, EditKind, EditorState, TableRow, markdown_syntax};
use gpui::{
    Anchor, AnyElement, Bounds, Context, CursorStyle, Hitbox, HitboxBehavior, Hsla, IntoElement,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, div, fill, point, prelude::*,
    px, rgb, rgba, size,
};
use mdoc_editor_core::tables as table_rules;

/// A command on the table, or the row or column, that holds the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAction {
    InsertRowAbove,
    InsertRowBelow,
    DuplicateRow,
    DeleteRow,
    InsertColumnLeft,
    InsertColumnRight,
    AlignLeft,
    AlignCenter,
    AlignRight,
    DeleteColumn,
    CopyTable,
    DeleteTable,
}

/// Run a [`TableAction`] on the caret's table. Offered only inside one.
#[derive(Clone, Copy, Debug, PartialEq, gpui::Action)]
#[action(namespace = mdoc_editor, no_json)]
pub struct EditTable(pub TableAction);

use TableAction::*;

/// A row's actions and a column's, in groups.
const ROW: &[&[TableAction]] = &[
    &[InsertRowAbove, InsertRowBelow, DuplicateRow],
    &[DeleteRow],
];
const COLUMN: &[&[TableAction]] = &[
    &[InsertColumnLeft, InsertColumnRight],
    &[AlignLeft, AlignCenter, AlignRight],
    &[DeleteColumn],
];

impl TableAction {
    fn label(self) -> &'static str {
        match self {
            InsertRowAbove => "Insert row above",
            InsertRowBelow => "Insert row below",
            DuplicateRow => "Duplicate row",
            DeleteRow => "Delete row",
            InsertColumnLeft => "Insert column left",
            InsertColumnRight => "Insert column right",
            AlignLeft => "Align left",
            AlignCenter => "Align center",
            AlignRight => "Align right",
            DeleteColumn => "Delete column",
            CopyTable => "Copy table",
            DeleteTable => "Delete table",
        }
    }

    fn deletes(self) -> bool {
        matches!(self, DeleteRow | DeleteColumn | DeleteTable)
    }
}

/// The part of a table its open menu acts on, by source line: the row, or
/// the table's header line and a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TablePart {
    Row(usize),
    Column(usize, usize),
}

impl TablePart {
    fn actions(self) -> &'static [&'static [TableAction]] {
        match self {
            TablePart::Row(_) => ROW,
            TablePart::Column(..) => COLUMN,
        }
    }
}

/// What a control in a table's gutter does when pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableSpot {
    /// Three dots: opens the part's menu.
    Handle(TablePart),
    /// "+": a row below `Row`, or a column beside `Column`, to its right
    /// when true.
    Add(TablePart, bool),
}

/// A control the pointer brought up, laid out.
pub(crate) struct TableControl {
    pub(crate) spot: TableSpot,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) hit: Hitbox,
    pub(crate) mark: Bounds<Pixels>,
}

/// A control's spot, its place, and what it marks: the line a "+" would
/// fill, or a handle's row or column.
pub(crate) type Placed = (TableSpot, Bounds<Pixels>, Bounds<Pixels>);

/// An open handle menu.
#[derive(Clone, Copy)]
pub(crate) struct TableMenu {
    /// The row or the column, which the menu leaves in sight.
    pub(crate) beside: Bounds<Pixels>,
    pub(crate) part: TablePart,
}

/// A table as laid out, from the header's line to its last.
pub(crate) struct TableLayout<'a> {
    pub(crate) rows: &'a [Option<TableRow>],
    pub(crate) tops: &'a [Pixels],
    pub(crate) heights: &'a [Pixels],
    pub(crate) header: usize,
    /// The grid's left edge, scrolled.
    pub(crate) left: Pixels,
    /// The editor's bounds.
    pub(crate) bounds: Bounds<Pixels>,
}

/// A control's side, a comfortable press; the gutter is as wide.
const CONTROL: f32 = TABLE_GUTTER;
/// How near a boundary the pointer brings up its "+", in the gutter.
const NEAR: f32 = 7.;

impl TableLayout<'_> {
    /// The rows that show, with their window-space top and height.
    fn shown(&self) -> impl Iterator<Item = (usize, &TableRow, Pixels, Pixels)> {
        (self.header..self.rows.len())
            .map_while(|line| Some((line, self.rows[line].as_ref()?)))
            .take_while(|(line, row)| *line == self.header || !row.is_header)
            .filter(|(_, row)| !row.is_separator)
            .map(|(line, row)| {
                let top = self.bounds.top() + self.tops[line];
                (line, row, top, self.heights[line])
            })
    }

    /// The rect of `part` in the grid, clipped to what shows of a wide table.
    pub(crate) fn part(&self, part: TablePart) -> Option<Bounds<Pixels>> {
        let head = self.rows.get(self.header)?.as_ref()?;
        let (from, to) = (self.bounds.left(), self.bounds.right());
        let width: Pixels = head.col_widths.iter().copied().sum();
        let (top, bottom) = self.extent()?;
        let rect = match part {
            TablePart::Row(line) => {
                let (_, _, top, height) = self.shown().find(|(at, ..)| *at == line)?;
                Bounds::new(point(self.left, top), size(width, height))
            }
            TablePart::Column(_, col) => {
                let wide = *head.col_widths.get(col)?;
                let x = self.left + col_offset(&head.col_widths, usize::MAX, col, head.rtl);
                Bounds::new(point(x, top), size(wide, bottom - top))
            }
        };
        let band = Bounds::new(point(from, top), size(to - from, bottom - top));
        let shown = rect.intersect(&band);
        (shown.size.width > px(0.)).then_some(shown)
    }

    fn extent(&self) -> Option<(Pixels, Pixels)> {
        let (_, _, top, _) = self.shown().next()?;
        let (_, _, last, height) = self.shown().last()?;
        Some((top, last + height))
    }

    /// The controls for the pointer at `mouse`, with their places: the "+"
    /// alone at a boundary in a gutter, else the handles of the row and
    /// column under it. One that shows under the pointer (`shown`, from the
    /// last paint) stays until the pointer leaves it.
    pub(crate) fn controls(&self, mouse: Point<Pixels>, shown: &[Placed]) -> Vec<Placed> {
        let (Some(head), Some((top, bottom))) = (
            self.rows.get(self.header).and_then(Option::as_ref),
            self.extent(),
        ) else {
            return Vec::new();
        };
        if head.col_widths.is_empty() {
            return Vec::new();
        }
        let held = shown.iter().find(|(_, bounds, _)| bounds.contains(&mouse));
        let mouse = held.map_or(mouse, |(_, bounds, _)| bounds.center());
        let side = px(CONTROL);
        let (from, to) = (self.bounds.left(), self.bounds.right());
        let width: Pixels = head.col_widths.iter().copied().sum();
        let (left, right) = (self.left.max(from), (self.left + width).min(to));
        let gutter = if head.rtl { right } else { left - side };
        let near = px(NEAR);
        let across = mouse.x >= left.min(gutter) && mouse.x < right.max(gutter + side);
        if !across || mouse.y < top - side || mouse.y >= bottom + near {
            return Vec::new();
        }
        let in_gutter = mouse.x >= gutter && mouse.x < gutter + side;
        let above = mouse.y < top;
        // The "+" of the boundary at `x` or `y`, and the line it would fill.
        let plus = |part, after, center: Point<Pixels>, line: Bounds<Pixels>| {
            let at = Bounds::centered_at(center, size(side, side));
            vec![(TableSpot::Add(part, after), at, line)]
        };
        if in_gutter && !above {
            for (line, _, y, height) in self.shown() {
                let y = y + height;
                if (mouse.y - y).abs() <= near {
                    let rule = Bounds::new(point(left, y - px(1.)), size(right - left, px(2.)));
                    let center = point(gutter + side / 2., y);
                    return plus(TablePart::Row(line), true, center, rule);
                }
            }
        }
        let columns = || {
            head.col_widths.iter().enumerate().map(|(col, &wide)| {
                let x = self.left + col_offset(&head.col_widths, usize::MAX, col, head.rtl);
                (col, x, wide)
            })
        };
        if above && !in_gutter {
            for (col, x, wide) in columns() {
                // The edge a column ends at, and the first one's start.
                let (end, start) = if head.rtl {
                    (x, x + wide)
                } else {
                    (x + wide, x)
                };
                let edges = [Some((end, true)), (col == 0).then_some((start, false))];
                for (x, after) in edges.into_iter().flatten() {
                    if (mouse.x - x).abs() <= near && x >= left && x <= right {
                        let rule = Bounds::new(point(x - px(1.), top), size(px(2.), bottom - top));
                        let center = point(x, top - side / 2.);
                        return plus(TablePart::Column(self.header, col), after, center, rule);
                    }
                }
            }
        }
        let mut controls = Vec::new();
        let mut handle = |part, at| {
            controls.extend((self.part(part)).map(|mark| (TableSpot::Handle(part), at, mark)));
        };
        if !above
            && let Some((line, _, y, height)) = self
                .shown()
                .find(|(_, _, y, height)| mouse.y >= *y && mouse.y < *y + *height)
            // The header's place is the grip's, which moves the whole table.
            && line != self.header
        {
            let center = point(gutter + side / 2., y + height / 2.);
            let at = Bounds::centered_at(center, size(side, side.min(height)));
            handle(TablePart::Row(line), at);
        }
        if !in_gutter
            && let Some((col, x, wide)) =
                columns().find(|(_, x, wide)| mouse.x >= *x && mouse.x < *x + *wide)
        {
            let (x, end) = (x.max(left), (x + wide).min(right));
            let center = point((x + end) / 2., top - side / 2.);
            let at = Bounds::centered_at(center, size(side.min(end - x), side));
            handle(TablePart::Column(self.header, col), at);
        }
        controls
    }

    /// The controls, ready to paint and press.
    pub(crate) fn lay_out(
        &self,
        mouse: Point<Pixels>,
        shown: &[Placed],
        window: &mut Window,
    ) -> Vec<TableControl> {
        (self.controls(mouse, shown).into_iter())
            .map(|(spot, bounds, mark)| TableControl {
                spot,
                bounds,
                hit: window.insert_hitbox(bounds, HitboxBehavior::Normal),
                mark,
            })
            .collect()
    }
}

/// Paint the gutter's controls: dots or a "+", with a quiet fill under the
/// pointer, and the line a "+" would fill.
pub(crate) fn paint_controls(
    controls: &[TableControl],
    (ink, hover, accent): (Hsla, Hsla, Hsla),
    mouse: Point<Pixels>,
    window: &mut Window,
) {
    for control in controls {
        let TableControl { bounds, .. } = control;
        window.set_cursor_style(CursorStyle::PointingHand, &control.hit);
        if let TableSpot::Add(..) = control.spot {
            window.paint_quad(fill(control.mark, accent));
        }
        let on = bounds.contains(&mouse);
        if on {
            let pad = px(2.);
            window.paint_quad(fill(bounds.inset(pad), hover).corner_radii(px(5.)));
        }
        let center = bounds.center();
        let mut quad = |at: Point<Pixels>, w: f32, h: f32, color| {
            let shape = Bounds::centered_at(at, size(px(w), px(h)));
            window.paint_quad(fill(shape, color).corner_radii(px(w.min(h) / 2.)));
        };
        match control.spot {
            TableSpot::Add(..) => {
                quad(center, 10., 1.5, accent);
                quad(center, 1.5, 10., accent);
            }
            TableSpot::Handle(part) => {
                let ink = if on { ink } else { ink.opacity(0.6) };
                for step in [-4.5, 0., 4.5] {
                    let off = match part {
                        TablePart::Row(_) => point(px(0.), px(step)),
                        TablePart::Column(..) => point(px(step), px(0.)),
                    };
                    quad(center + off, 2.5, 2.5, ink);
                }
            }
        }
    }
}

/// A popover menu's colours, from the host's theme.
struct Look {
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
    hover: Hsla,
    divider: Hsla,
    danger: Hsla,
    text: f32,
}

impl EditorState {
    fn menu_look(&self) -> Look {
        let style = self.markdown_style.as_ref();
        Look {
            bg: style.map_or(rgb(0x26262b).into(), |s| s.popover_bg),
            border: style.map_or(rgb(0x45454c).into(), |s| s.popover_border),
            fg: style.map_or(rgb(0xe6e6e6).into(), |s| s.popover_fg),
            hover: style.map_or(rgba(0x2f6fd628).into(), |s| s.popover_hover),
            divider: style.map_or(rgba(0xffffff2e).into(), |s| s.popover_divider),
            danger: style.map_or(rgb(0xE5484D).into(), |s| s.popover_danger),
            text: style.map_or(13., |s| s.popover_text),
        }
    }

    /// Whether the caret is in a table whose commands can run.
    pub fn can_edit_table(&self) -> bool {
        !self.read_only && self.table_allows(CopyTable)
    }

    /// Whether a selection starts or ends in a table, and not all of it is
    /// in that one.
    pub(crate) fn selection_leaves_table(&self) -> bool {
        let data = self.scan_data();
        let table = |at| (data.blocks().table_at(self.row_col(at).0)).map(|t| t.lines.start);
        table(self.selected_range.start) != table(self.selected_range.end)
    }

    /// Run `action` on the caret's table, one undo step.
    pub(crate) fn edit_table(&mut self, action: TableAction, cx: &mut Context<Self>) {
        self.close_menus();
        if !self.table_allows(action) || (self.read_only && action != CopyTable) {
            return;
        }
        // Its own undo step, also beside typing or another command.
        self.history.set_last_edit(EditKind::Other);
        match action {
            InsertRowAbove => self.insert_table_row(false, cx),
            InsertRowBelow => self.insert_table_row(true, cx),
            DuplicateRow => self.duplicate_table_row(cx),
            DeleteRow => self.delete_table_row(cx),
            InsertColumnLeft => self.edit_table_columns(Some(false), cx),
            InsertColumnRight => self.edit_table_columns(Some(true), cx),
            AlignLeft => self.set_caret_table_align(CellAlign::Left, cx),
            AlignCenter => self.set_caret_table_align(CellAlign::Center, cx),
            AlignRight => self.set_caret_table_align(CellAlign::Right, cx),
            DeleteColumn => self.edit_table_columns(None, cx),
            CopyTable => self.copy_table(cx),
            DeleteTable => self.delete_table(cx),
        }
        self.history.set_last_edit(EditKind::Other);
        self.reveal_caret = true;
        cx.notify();
    }

    /// Whether `action` would change the caret's table: the selection is in
    /// the one row, column or table it acts on, the header row stays first
    /// and is never deleted, nor is the last column.
    fn table_allows(&self, action: TableAction) -> bool {
        let data = self.scan_data();
        let cell = |at| table_rules::cell_pos(&self.content, data.blocks(), at);
        let (Some((row, col, _)), Some((last_row, last_col, _)), Some(region)) = (
            cell(self.selected_range.start),
            cell(self.selected_range.end),
            self.caret_table_region(),
        ) else {
            return false;
        };
        if self.selection_leaves_table() {
            return false;
        }
        match action {
            InsertRowAbove | DeleteRow => row == last_row && row != region.lines.start,
            InsertRowBelow | DuplicateRow => row == last_row,
            DeleteColumn => col == last_col && region.aligns.len() > 1,
            InsertColumnLeft | InsertColumnRight | AlignLeft | AlignCenter | AlignRight => {
                col == last_col
            }
            CopyTable | DeleteTable => true,
        }
    }

    /// Whether a table handle's menu is open.
    pub fn table_menu_open(&self) -> bool {
        self.table_menu.is_some()
    }

    /// A press on a gutter control: its menu, or a new row or column with
    /// the caret in it.
    pub(crate) fn press_table_control(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(&(spot, bounds, mark)) = self
            .table_controls
            .iter()
            .find(|(_, bounds, _)| bounds.contains(&position))
        else {
            return false;
        };
        let (TableSpot::Handle(part) | TableSpot::Add(part, _)) = spot;
        // The commands work from the caret: it goes to the part, unless it
        // is there already.
        let caret = self.caret_table_cell_pos();
        let (row, cell) = match part {
            TablePart::Row(row) => (row, caret.map_or(0, |(_, cell, _)| cell)),
            TablePart::Column(header, col) => {
                // A row that has the column, the caret's if it can be: in a
                // shorter one the command would act on another column.
                let data = self.scan_data();
                let has = |row: &usize| {
                    let line = self.content.split('\n').nth(*row).unwrap_or_default();
                    *row != header + 1 && markdown_syntax::table_cell_ranges(line).len() > col
                };
                let lines = (data.blocks().table_at(header)).map(|t| t.lines.clone());
                let row = lines.and_then(|lines| {
                    let here = caret.map(|(row, ..)| row).filter(|row| lines.contains(row));
                    here.into_iter().chain(lines).find(has)
                });
                let Some(row) = row else { return true };
                (row, col)
            }
        };
        // A selection goes too: it may reach into other rows and columns.
        if !self.selected_range.is_empty()
            || caret.is_none_or(|(at, in_cell, _)| (at, in_cell) != (row, cell))
        {
            let offset = self.caret_pos_for_cell(row, cell, 0);
            self.move_to(offset, cx);
        }
        if let TableSpot::Add(..) = spot {
            self.table_added_at = Some(position);
            self.table_hover = Default::default();
        }
        match spot {
            TableSpot::Add(TablePart::Row(_), _) => self.edit_table(InsertRowBelow, cx),
            TableSpot::Add(TablePart::Column(..), true) => self.edit_table(InsertColumnRight, cx),
            TableSpot::Add(TablePart::Column(..), false) => self.edit_table(InsertColumnLeft, cx),
            TableSpot::Handle(part) => {
                let beside = match part {
                    TablePart::Row(_) => {
                        let at = point(bounds.left(), mark.top());
                        Bounds::new(at, size(bounds.size.width, mark.size.height))
                    }
                    TablePart::Column(..) => mark,
                };
                self.menus_at = None;
                self.table_menu = Some(TableMenu { beside, part });
                cx.notify();
            }
        }
        true
    }

    /// A row of a menu, running `action`.
    pub(crate) fn table_item(&self, action: TableAction, cx: &mut Context<Self>) -> AnyElement {
        let look = self.menu_look();
        let allowed = self.table_allows(action);
        let checked = match action {
            AlignLeft => self.caret_table_align() == Some(CellAlign::Left),
            AlignCenter => self.caret_table_align() == Some(CellAlign::Center),
            AlignRight => self.caret_table_align() == Some(CellAlign::Right),
            _ => false,
        };
        let fg = if action.deletes() {
            look.danger
        } else {
            look.fg
        };
        div()
            .id(("table-action", action as usize))
            .flex_shrink_0()
            .px(px(10.))
            .py(px(3.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .text_color(if allowed { fg } else { look.fg.opacity(0.4) })
            .child(SharedString::new_static(action.label()))
            .children(checked.then(|| div().text_size(px(11.)).child("\u{2713}")))
            .when(allowed, |row| {
                row.hover(move |s| s.bg(look.hover)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |editor, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        editor.edit_table(action, cx);
                    }),
                )
            })
            .into_any_element()
    }

    /// The rows of a row's or a column's menu, a line between groups.
    pub(crate) fn table_items(&self, part: TablePart, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let divider = self.menu_look().divider;
        let mut rows = Vec::new();
        for group in part.actions() {
            if !rows.is_empty() {
                let line = div().flex_shrink_0().h(px(1.)).my(px(4.)).bg(divider);
                rows.push(line.into_any_element());
            }
            rows.extend(group.iter().map(|action| self.table_item(*action, cx)));
        }
        rows
    }

    /// The menu a handle opened.
    pub(crate) fn table_menu_popup(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let TableMenu { beside, part } = self.table_menu?;
        // Under a row, else above it; right of a column, else left of it.
        let (room, gap) = (window.viewport_size(), px(4.));
        let (anchor, corner) = match part {
            TablePart::Row(_) if beside.bottom() + px(150.) < room.height => {
                (beside.bottom_left() + point(px(0.), gap), Anchor::TopLeft)
            }
            TablePart::Row(_) => (beside.origin - point(px(0.), gap), Anchor::BottomLeft),
            TablePart::Column(..) if beside.right() + px(200.) < room.width => {
                (beside.top_right() + point(gap, px(0.)), Anchor::TopLeft)
            }
            TablePart::Column(..) => (beside.origin - point(gap, px(0.)), Anchor::TopRight),
        };
        let look = self.menu_look();
        let rows = self.table_items(part, cx);
        let menu = div()
            .id("table-menu")
            .occlude()
            .min_w(px(180.))
            .cursor(CursorStyle::Arrow)
            .bg(look.bg)
            .border_1()
            .border_color(look.border)
            .rounded(px(6.))
            .shadow_md()
            .overflow_hidden()
            .text_color(look.fg)
            .text_size(px(look.text))
            .flex()
            .flex_col()
            .py(px(4.))
            .on_mouse_down_out(cx.listener(|editor, _: &MouseDownEvent, _, cx| {
                editor.table_menu = None;
                cx.notify();
            }))
            .children(rows);
        Some(gpui::deferred(
            gpui::anchored()
                .position(anchor)
                .anchor(corner)
                .snap_to_window_with_margin(EDGE)
                .child(menu),
        ))
    }
}
