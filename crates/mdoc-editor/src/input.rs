//! Source edits and input: keyboard/clipboard commands, undo grouping and IME.
//!
//! EditorState remains the single owner of source, selection and history. This
//! module keeps revision changes, diagnostic remapping and UTF-16 conversions
//! beside the input paths that use them. Structural/table edits use the same
//! history methods; painted geometry and pointer navigation stay in the parent.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
    point, px,
};
use unicode_segmentation::UnicodeSegmentation;

use mdoc_editor_core::history::{EditKind, Snapshot};
use mdoc_editor_core::paste::{PasteTarget, normalize_paste};
use mdoc_editor_core::tables as table_rules;
use mdoc_editor_core::{Edit, EditResult, delete, enter, format, hidden, lists, text, turn_into};

use super::{
    Backspace, Bold, ClearFormatting, Code, Copy, Cut, Delete, EditorEvent, EditorState, Indent,
    InsertDivider, InsertTable, Italic, LineBreak, Newline, Outdent, Paste, Redo,
    ShowCharacterPalette, Strike, TAB_INDENT, Tab, TurnKind, Underline, Undo, caret_line_pos,
    caret_off_marker_line, line_pos, markdown_syntax,
};

/// The last copy made here: what it put on the clipboard, and the Markdown a
/// paste of it in an editor brings back.
struct CopiedMarkdown {
    seen: String,
    markdown: String,
}

impl gpui::Global for CopiedMarkdown {}

impl EditorState {
    /// A host metadata change shares Undo/Redo with text without changing source,
    /// selection or emitting a text Changed event. The zero-length edit denotes
    /// a new history state rather than history travel.
    pub fn checkpoint_metadata(&mut self, revision: u64, cx: &mut Context<Self>) -> bool {
        if revision != self.content_gen {
            return false;
        }
        self.begin_history(
            false,
            vec![super::SourceEdit {
                range: 0..0,
                new_len: 0,
            }],
        );
        self.content_gen += 1;
        self.history.set_last_edit(EditKind::Other);
        self.emit_transaction(cx);
        cx.notify();
        true
    }
    /// Replace sorted, non-overlapping source ranges atomically as one undo step.
    /// Refuses stale revisions and invalid UTF-8 geometry without touching text.
    /// Selection is remapped; the operation never resets the existing undo history.
    pub fn replace_ranges(
        &mut self,
        revision: u64,
        edits: &[(Range<usize>, String)],
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_replace(revision, edits) {
            return false;
        }
        self.begin_history(false, Self::source_edits(edits));
        self.apply_ranges(edits, cx);
        true
    }

    /// Replace ranges as [`Self::replace_ranges`] does, but outside Undo: a
    /// new history state with no undo point and Redo kept, so the next Undo
    /// stores the replaced text and lands where it would have. For a host's
    /// correction of the text an action or Undo left.
    pub fn replace_untracked(
        &mut self,
        revision: u64,
        edits: &[(Range<usize>, String)],
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_replace(revision, edits) {
            return false;
        }
        self.history.advance(Self::source_edits(edits));
        self.apply_ranges(edits, cx);
        true
    }

    fn can_replace(&self, revision: u64, edits: &[(Range<usize>, String)]) -> bool {
        if revision != self.content_gen || edits.is_empty() {
            return false;
        }
        let mut end = 0;
        for (range, _) in edits {
            if range.start < end
                || range.start > range.end
                || range.end > self.content.len()
                || !self.content.is_char_boundary(range.start)
                || !self.content.is_char_boundary(range.end)
            {
                return false;
            }
            end = range.end;
        }
        true
    }

    fn source_edits(edits: &[(Range<usize>, String)]) -> Vec<super::SourceEdit> {
        edits
            .iter()
            .map(|(range, value)| super::SourceEdit {
                range: range.clone(),
                new_len: value.len(),
            })
            .collect()
    }

    fn apply_ranges(&mut self, edits: &[(Range<usize>, String)], cx: &mut Context<Self>) {
        let remap = |offset: usize| remapped(edits, offset);
        let selection = remap(self.selected_range.start)..remap(self.selected_range.end);
        let content = super::transactions::build_batch(&self.content, edits);
        for (range, replacement) in edits.iter().rev() {
            self.remap_diagnostics(range, replacement.len());
        }
        self.content = content;
        self.selected_range = selection;
        self.marked_range = None;
        self.content_gen += 1;
        self.history.set_last_edit(EditKind::Other);
        self.last_edit_keystroke = false;
        self.annotation_bounds.clear();
        self.emit_changed(cx);
        cx.notify();
    }

    /// Replace byte `range` with `text` as ONE recorded (undoable) edit, leaving the caret
    /// after the inserted text. Unlike [`Self::set_text`] this preserves — and extends — the
    /// undo history, so a host writing back a structural edit (e.g. a committed `$$…$$`
    /// formula) lands as a normal undo step rather than clobbering the history.
    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        // Snap to char boundaries (start down, end up) so a stale/shifted range — e.g. one
        // captured before a prior formula commit moved the bytes — can't panic mid-UTF-8.
        let len = self.content.len();
        let mut start = range.start.min(len);
        while start > 0 && !self.content.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = range.end.clamp(start, len);
        while end < len && !self.content.is_char_boundary(end) {
            end += 1;
        }
        let range = start..end;
        self.record_edit(&range, text);
        self.content.replace_range(range.clone(), text);
        self.remap_diagnostics(&range, text.len());
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        // Don't coalesce a following keystroke into this structural replacement.
        self.history.set_last_edit(EditKind::Other);
        self.emit_changed(cx);
        cx.notify();
    }

    /// Replace the whole document; resets the caret to the start.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content_gen += 1;
        self.content = text.into();
        // Diagnostic ranges belong to the old text; the host recomputes them.
        self.diagnostics.clear();
        self.menu = None;
        // Never park the loaded caret on a collapsed marker line (`<!-- table/
        // math:… -->`): the first focus would reveal it raw mid-interaction.
        // This is the ONE passive parking path — every other caret write is a
        // deliberate placement (which SHOULD reveal markers for editing).
        let caret = self.seat(caret_off_marker_line(&self.content, 0), true);
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        // A programmatic load isn't undoable to the prior document.
        self.history.reset();
        self.last_transaction = None;
        self.position_cache.borrow_mut().clear();
        cx.notify();
    }

    /// Keep diagnostics valid across an edit at `edited` (the replaced byte
    /// range) that inserted `new_len` bytes: spans before the edit are left
    /// alone, spans after it are shifted by the size delta, and spans that
    /// overlap the edited text are dropped (that text changed, so they're
    /// stale). The host still recomputes the edited region on its own schedule —
    /// this just keeps the *other* spans correct so they don't all flicker off
    /// on every keystroke.
    pub(super) fn remap_diagnostics(&mut self, edited: &Range<usize>, new_len: usize) {
        let delta = new_len as isize - (edited.end - edited.start) as isize;
        self.diagnostics.retain_mut(|d| {
            if d.range.end <= edited.start {
                true
            } else if d.range.start >= edited.end {
                d.range.start = (d.range.start as isize + delta) as usize;
                d.range.end = (d.range.end as isize + delta) as usize;
                true
            } else {
                false
            }
        });
    }

    // --- Editing -------------------------------------------------------------

    pub(super) fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if self.selected_range.is_empty() {
            // Word-style image deletion: with the caret on an image row — or at
            // the start of the line just below one — remove the whole picture
            // (line + newline) as one edit, never stepping into its hidden
            // markdown character by character.
            let off = self.seen_edge(true);
            let (row, col) = self.row_col(off);
            if let Some(range) = self.image_row_range(row).or_else(|| {
                (col == 0 && row > 0)
                    .then(|| self.image_row_range(row - 1))
                    .flatten()
            }) {
                self.replace_range(range, "", cx);
                self.emit_changed(cx);
                return;
            }
            // The words a name is drawn in lose their last letter. Any other
            // name goes as one: the first ⌫ selects it, the next deletes it.
            if let Some(edit) = self.name_without_letter(off, true) {
                self.replace_exact(edit, cx);
                self.correcting_name();
                return;
            }
            if let Some(name) = self
                .live_name_spans()
                .iter()
                .find(|s| s.range.end == off)
                .map(|s| s.range.clone())
            {
                self.set_selection(name, cx);
                return;
            }
            // A plain-text field removes one character, whatever it is.
            if self.plain {
                let prev = self.previous_boundary(off);
                if off != prev {
                    self.select_to(prev, cx);
                    self.replace_text_in_range(None, "", window, cx);
                }
                return;
            }
            if col <= self.hidden_prefix(row) && self.delete_divider(row, true, cx) {
                return;
            }
            // At a paragraph's start, one ⌫ undoes Enter's paragraph break
            // instead of leaving two soft-joined lines.
            let body =
                markdown_syntax::blockquote_prefix(&self.content[off - col..self.line_end(row)]);
            if (col == 0 || Some(col) == body)
                && let Some((range, caret)) = self.break_delete_range(row, false)
            {
                self.delete_break(range, caret, cx);
                return;
            }
            self.delete_seen(off, true, window, cx);
            return;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    /// The edit just made corrects a name: what is typed or deleted on from
    /// the caret is the same undo step.
    fn correcting_name(&mut self) {
        let caret = self.selected_range.end;
        self.history.set_last_edit(EditKind::Correcting(caret));
    }

    /// The caret, at its line's start (`back`) or end where only hidden marks
    /// part them.
    fn seen_edge(&self, back: bool) -> usize {
        let off = self.cursor_offset();
        if self.plain || self.markdown_style.is_none() {
            return off;
        }
        hidden::seen_edge(&self.content, self.scan_data().blocks(), off, back)
    }

    /// Delete what is seen before (`back`) or after `off`: never a hidden
    /// mark by itself, and never part of a name.
    fn delete_seen(&mut self, off: usize, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let scan = self.scan_data();
        let range = match hidden::delete_at(&self.content, scan.blocks(), off, back) {
            Some(hidden::Deletion::Range(range)) => range,
            Some(hidden::Deletion::Caret(at)) => return self.move_to(at, cx),
            Some(hidden::Deletion::Unmark) => return self.unmark(window, cx),
            None if back => self.previous_boundary(off)..off,
            None => off..self.next_boundary(off),
        };
        if range.is_empty() || self.select_name_in(&range, cx) {
            return;
        }
        self.selected_range = range;
        self.selection_reversed = false;
        self.replace_text_in_range(None, "", window, cx);
    }

    /// Delete the divider above (`back`) or below `row`, if one is there.
    fn delete_divider(&mut self, row: usize, back: bool, cx: &mut Context<Self>) -> bool {
        let scan = self.scan_data();
        let Some(range) = hidden::divider_beside(&self.content, scan.blocks(), row, back) else {
            return false;
        };
        let col = self.cursor_offset() - self.line_starts()[row];
        let caret = if back { col } else { 0 };
        let edit = hidden::Replacement {
            range,
            text: String::new(),
            caret,
        };
        self.replace_exact(edit, cx);
        true
    }

    /// ⌫ at the start of a block's text: a nested item moves out one level,
    /// anything else becomes plain text.
    fn unmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let off = self.cursor_offset();
        let (row, col) = self.row_col(off);
        let line = &self.content[off - col..self.line_end(row)];
        if markdown_syntax::list_prefix(line).is_some_and(|(_, indent, ..)| indent > 0) {
            self.outdent(&Outdent, window, cx);
            return;
        }
        let in_code = self.scan_data().blocks().in_fence(row);
        if !in_code && let Some(edit) = hidden::unquote(&self.content, row) {
            self.replace_exact(edit, cx);
            return;
        }
        // The caret stays before the text it was before.
        let rest = self.line_end(row) - off;
        let row = if in_code {
            self.turn_into(TurnKind::Text, cx);
            row - 1
        } else {
            // With its number goes an item: its list counts again. Text that
            // then reads as an item itself ("2026. Budget") is no number.
            let text = &self.content[off..self.line_end(row)];
            let item = markdown_syntax::list_prefix(text).is_some();
            let scan = self.scan_data();
            let at = self.selected_range.clone();
            if let Some(result) =
                turn_into::turn_selection(&self.content, scan.blocks(), at, TurnKind::Text)
            {
                let result = match item {
                    true => result,
                    false => lists::counted(&self.content, result),
                };
                self.apply_counted(result, cx);
            }
            self.row_col(self.cursor_offset()).0
        };
        self.move_to(self.line_end(row).saturating_sub(rest), cx);
    }

    /// A name that a one-character deletion of `range` would cut: selected
    /// whole instead, as the next key deletes it.
    fn select_name_in(&mut self, range: &std::ops::Range<usize>, cx: &mut Context<Self>) -> bool {
        let Some(name) = (self.live_name_spans().iter())
            .find(|s| s.range.start < range.end && range.start < s.range.end)
            .map(|s| s.range.clone())
        else {
            return false;
        };
        self.set_selection(name, cx);
        true
    }

    pub(super) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if self.selected_range.is_empty() {
            // Word-style, mirroring `backspace`: the caret on an image row — or
            // at the end of the line just above one — removes the whole picture.
            let off = self.seen_edge(false);
            let (row, _) = self.row_col(off);
            if let Some(range) = self.image_row_range(row).or_else(|| {
                (off == self.line_end(row))
                    .then(|| self.image_row_range(row + 1))
                    .flatten()
            }) {
                self.replace_range(range, "", cx);
                self.emit_changed(cx);
                return;
            }
            if let Some(edit) = self.name_without_letter(off, false) {
                self.replace_exact(edit, cx);
                self.correcting_name();
                return;
            }
            if let Some(name) = self
                .live_name_spans()
                .iter()
                .find(|s| s.range.start == off)
                .map(|s| s.range.clone())
            {
                self.set_selection(name, cx);
                return;
            }
            if self.plain {
                let next = self.next_boundary(off);
                if off != next {
                    self.select_to(next, cx);
                    self.replace_text_in_range(None, "", window, cx);
                }
                return;
            }
            if off == self.line_end(row) && self.delete_divider(row, false, cx) {
                return;
            }
            // At a paragraph's end, ⌦ joins the next paragraph (see backspace).
            if off == self.line_end(row)
                && let Some((mut range, caret)) = self.break_delete_range(row, true)
            {
                if self.markdown_style.is_some() {
                    range = delete::joined(&self.content, self.scan_data().blocks(), range);
                }
                self.delete_break(range, caret, cx);
                return;
            }
            self.delete_seen(off, false, window, cx);
            return;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    pub(super) fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if self.plain {
            self.replace_text_in_range(None, "\n", window, cx);
            return;
        }
        // Inside a table, a raw newline would split the row's `| … |` markup.
        // Enter instead moves to the cell directly below (next row, same column,
        // spreadsheet-style); in the last row it adds a row, or from an empty
        // last row exits onto a fresh line below the table.
        if self.caret_in_table() {
            if let Some(off) = self.table_move_vertical(1)
                && self
                    .table_rows
                    .get(self.row_col(off).0)
                    .and_then(Option::as_ref)
                    .is_some_and(|t| !t.is_separator)
            {
                self.move_to(off, cx);
                return;
            }
            if let Some((range, text, caret)) = table_rules::return_in_last_row(
                &self.content,
                self.scan_data().blocks(),
                self.cursor_offset(),
            ) {
                let into = caret - range.start;
                self.edit(range, &text, into, window, cx);
                return;
            }
            let (row, _) = self.row_col(self.cursor_offset());
            let mut last = row;
            while self
                .table_rows
                .get(last + 1)
                .and_then(Option::as_ref)
                .is_some()
            {
                last += 1;
            }
            let starts = self.line_starts();
            let end = starts.get(last + 1).map_or(self.content.len(), |&s| s - 1);
            // A blank line ends the table: a line right below it would be read
            // as another row (GFM).
            self.edit(end..end, "\n\n", 2, window, cx);
            return;
        }
        let (row, _) = self.row_col(self.cursor_offset());
        // Code and display math are literal: every newline counts as typed.
        if self.row_is_literal(row) {
            self.replace_text_in_range(None, "\n", window, cx);
            return;
        }
        // Everywhere else Enter makes a new block, so the copied
        // Markdown breaks where the editor shows a break. A selection is
        // replaced by a plain paragraph break.
        if !self.selected_range.is_empty() {
            self.replace_text_in_range(None, "\n\n", window, cx);
            return;
        }
        // Enter before a heading's text moves the heading down.
        let off = self.cursor_offset();
        let (row, col) = self.row_col(off);
        let line = &self.content[off - col..self.line_end(row)];
        if col > 0
            && col < line.len()
            && markdown_syntax::heading_level(line).is_some()
            && col == self.hidden_prefix(row)
        {
            let edit = hidden::Replacement {
                range: off - col..off - col,
                text: "\n\n".into(),
                caret: 2 + col,
            };
            self.replace_exact(edit, cx);
            return;
        }
        let (range, text, caret) = self.enter_edit();
        self.counts = true;
        self.edit(range, &text, caret, window, cx);
        self.counts = false;
    }

    /// `edits`, an action's own, as one undo step and one change: what is
    /// known of names and notes follows exact edits, not a second change.
    pub(super) fn apply_counted(&mut self, result: EditResult, cx: &mut Context<Self>) {
        let edits: hidden::Edits = (result.edits.into_iter())
            .map(|edit| (edit.range, edit.text))
            .collect();
        self.begin_history(false, Self::source_edits(&edits));
        self.apply_ranges(&edits, cx);
        self.selected_range = result.selection;
        self.selection_reversed = false;
        self.goal_x = None;
        self.reveal_caret = true;
    }

    /// Enter's one edit at a collapsed caret outside tables, code and math:
    /// the replaced range, its text and the caret's offset into that text.
    fn enter_edit(&self) -> (Range<usize>, String, usize) {
        enter::enter_edit(&self.content, self.cursor_offset())
    }

    /// Replace `range` with `text` as one undo step, leaving the caret
    /// `caret` bytes into the inserted text.
    pub(super) fn edit(
        &mut self,
        range: Range<usize>,
        text: &str,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        self.selected_range = range;
        self.selection_reversed = false;
        self.replace_text_in_range(None, text, window, cx);
        if caret != text.len() {
            self.move_to(self.cursor_offset() - (text.len() - caret), cx);
        }
    }

    /// ⇧Enter: a line break inside the block. In prose, lists and
    /// quotes it's a CommonMark hard break (`\` then a newline, the list or
    /// quote prefix kept); in a table cell `<br>`; in code and math a plain
    /// newline. Headings can't hold a break, and a break needs text before it
    /// on the line, so both fall back to Enter.
    pub(super) fn line_break(
        &mut self,
        _: &LineBreak,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        if self.plain {
            self.replace_text_in_range(None, "\n", window, cx);
            return;
        }
        if self.caret_in_table() {
            self.replace_text_in_range(None, "<br>", window, cx);
            return;
        }
        let (row, _) = self.row_col(self.cursor_offset());
        if self.row_is_literal(row) {
            self.replace_text_in_range(None, "\n", window, cx);
            return;
        }
        match enter::line_break(&self.content, self.selected_range.start) {
            Some(text) => self.replace_text_in_range(None, &text, window, cx),
            None => self.newline(&Newline, window, cx),
        }
    }

    /// Whether logical line `row` is literal text, where Enter types a plain
    /// newline: a fenced code block (fences included) or display math.
    fn row_is_literal(&self, row: usize) -> bool {
        self.scan_data().blocks().row_is_literal(&self.content, row)
    }

    /// What ⌫ at the body start of `row` (or ⌦, with `forward`, at its end)
    /// removes around a paragraph break: the range and where the
    /// caret lands ([`delete::break_delete_range`]).
    fn break_delete_range(&self, row: usize, forward: bool) -> Option<(Range<usize>, usize)> {
        delete::break_delete_range(&self.content, self.scan_data().blocks(), row, forward)
    }

    /// Apply [`Self::break_delete_range`] as its own undo step, not part of a
    /// preceding ⌫/⌦ run.
    fn delete_break(&mut self, range: Range<usize>, caret: usize, cx: &mut Context<Self>) {
        let own = EditResult::one(range, "", caret);
        self.apply_counted(lists::counted(&self.content, own), cx);
        self.history.set_last_edit(EditKind::Other);
    }

    /// Toggle an inline wrapping marker (`**` bold, `*` italic, `` ` `` code)
    /// around the selection — the symmetric case of [`Self::toggle_wrap_pair`].
    fn toggle_wrap(&mut self, marker: &str, cx: &mut Context<Self>) {
        self.toggle_wrap_pair(marker, marker, cx);
    }

    /// Toggle an open/close marker pair (`<u>`/`</u>`, or a symmetric `**`)
    /// around the selection, or for what is typed next at a bare caret. Unwraps when the
    /// selection is already wrapped (markers just inside or just outside it),
    /// otherwise wraps — keeping the same text selected so presses toggle.
    /// Whitespace at either end stays outside new markers: CommonMark does not
    /// render `**delta **` as bold (#77). Existing markers unwrap as selected
    /// (`<u> delta </u>`) or once the whitespace is trimmed (`**delta** `).
    fn toggle_wrap_pair(&mut self, open: &str, close: &str, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if self.selected_range.is_empty() {
            self.format_caret(open, close, cx);
            return;
        }
        let Some((range, new, new_sel)) =
            format::toggle_wrap_pair(&self.content, self.selected_range.clone(), open, close)
        else {
            return;
        };
        self.record_edit(&range, &new);
        self.content.replace_range(range.clone(), &new);
        self.selected_range = new_sel;
        self.selection_reversed = false;
        self.goal_x = None;
        self.remap_diagnostics(&range, new.len());
        self.emit_changed(cx);
        cx.notify();
    }

    /// A format shortcut at a bare caret changes what is typed next; the
    /// caret stays where it is seen.
    fn format_caret(&mut self, open: &str, close: &str, cx: &mut Context<Self>) {
        if self.plain || self.markdown_style.is_none() {
            return;
        }
        let off = self.cursor_offset();
        let at = (off, self.content_gen);
        let mut formats = (self.typing_formats.take())
            .filter(|next| next.at == at)
            .map_or_else(Vec::new, |next| next.formats);
        if let Some(i) = formats.iter().position(|(o, ..)| o == open) {
            formats.remove(i);
        } else {
            let scan = self.scan_data();
            match hidden::format_at(&self.content, scan.blocks(), off, open) {
                Some(hidden::CaretFormat::Step(to)) => self.selected_range = to..to,
                Some(hidden::CaretFormat::Start) => {
                    formats.push((open.into(), close.into(), true));
                }
                Some(hidden::CaretFormat::Stop) => {
                    formats.push((open.into(), close.into(), false));
                }
                None => {}
            }
        }
        if !formats.is_empty() {
            let at = (self.cursor_offset(), self.content_gen);
            self.typing_formats = Some(super::TypingFormats { at, formats });
        }
        cx.notify();
    }

    /// `new` for `range` as the edit that keeps every hidden mark whole, with
    /// the formats chosen for what is typed next.
    fn seen_edit(&mut self, range: Range<usize>, new: &str) -> hidden::Replacement {
        let as_is = || hidden::Replacement {
            range: range.clone(),
            text: new.to_string(),
            caret: new.len(),
        };
        let next = self.typing_formats.take();
        if self.plain || self.markdown_style.is_none() {
            return as_is();
        }
        let scan = self.scan_data();
        if range.is_empty() && !new.is_empty() && !new.contains('\n') {
            // The third backtick opens a code block, the caret in it.
            let (row, col) = self.row_col(range.start);
            let line = &self.content[range.start - col..self.line_end(row)];
            if col == 2 && !scan.blocks().in_fence(row) {
                let typed = match (line, new) {
                    ("``", "`") => Some(("`\n\n```", 2)),
                    // The third dash draws a divider, the caret below it.
                    ("--", "-") => Some(("-\n\n", 3)),
                    _ => None,
                };
                if let Some((text, caret)) = typed {
                    return hidden::Replacement {
                        range,
                        text: text.into(),
                        caret,
                    };
                }
            }
            if let Some(next) = next.filter(|next| next.at == (range.start, self.content_gen)) {
                // A space can't start a format: it waits for the next character.
                if new.trim().is_empty() {
                    let at = (range.start + new.len(), self.content_gen + 1);
                    self.typing_formats = Some(super::TypingFormats { at, ..next });
                    return as_is();
                }
                return hidden::type_formatted(&self.content, range.start, new, &next.formats);
            }
        }
        hidden::replace(&self.content, scan.blocks(), range, new)
    }

    /// One recorded edit, exactly as given: for commands that write whole
    /// Markdown themselves.
    pub(super) fn replace_exact(&mut self, edit: hidden::Replacement, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let range = self.widen_to_names(edit.range);
        let caret = range.start + edit.caret;
        if self.counts && !self.plain {
            let own = EditResult::one(range.clone(), edit.text.clone(), caret);
            let counted = lists::counted(&self.content, own.clone());
            if counted != own {
                return self.apply_counted(counted, cx);
            }
        }
        let new_text = edit.text.as_str();
        self.record_edit(&range, new_text);
        self.content =
            self.content[0..range.start].to_owned() + new_text + &self.content[range.end..];
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.goal_x = None;
        // Keep unaffected diagnostics valid across the edit (shift those after
        // it, drop those it overlapped); the host recomputes the edited region.
        self.remap_diagnostics(&range, new_text.len());
        self.reveal_caret = true;
        self.emit_changed(cx);
        cx.notify();
    }

    /// Row `row`'s hidden prefix, where the caret never rests.
    pub(super) fn hidden_prefix(&self, row: usize) -> usize {
        if self.plain || self.markdown_style.is_none() {
            return 0;
        }
        hidden::prefix_len(&self.content, self.scan_data().blocks(), row)
    }

    pub(super) fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_wrap("**", cx);
    }

    pub(super) fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_wrap("*", cx);
    }

    pub(super) fn code(&mut self, _: &Code, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_wrap("`", cx);
    }

    pub(super) fn strike(&mut self, _: &Strike, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_wrap("~~", cx);
    }

    /// Take every format off the selection, or off the formatted words at the
    /// caret; links stay.
    pub(super) fn clear_formatting(
        &mut self,
        _: &ClearFormatting,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only || self.plain || self.markdown_style.is_none() {
            return;
        }
        self.typing_formats = None;
        let blocks = self.scan_data();
        let cleared = hidden::clear(&self.content, blocks.blocks(), self.selected_range.clone());
        if let Some((edits, selection)) = cleared
            && self.replace_ranges(self.content_gen, &edits, cx)
        {
            self.selected_range = selection;
            self.selection_reversed = false;
            cx.notify();
        }
    }

    /// A divider under the caret's block.
    pub(super) fn insert_divider(
        &mut self,
        _: &InsertDivider,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only || self.plain {
            return;
        }
        let row = self.row_col(self.selected_range.end).0;
        let blocks = self.scan_data();
        let edit = hidden::block_after(&self.content, blocks.blocks(), row, "---", None);
        self.replace_exact(edit, cx);
    }

    /// An empty table under the caret's block, the caret in its first cell.
    pub(super) fn insert_table(&mut self, _: &InsertTable, _: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.plain {
            return;
        }
        let row = self.row_col(self.selected_range.end).0;
        let table = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |";
        let blocks = self.scan_data();
        let edit = hidden::block_after(&self.content, blocks.blocks(), row, table, Some(2));
        self.replace_exact(edit, cx);
    }

    /// Whether the selection, or what is typed at the caret, already has what
    /// `action` gives: a format, or a block kind.
    pub fn is_on(&self, action: &dyn gpui::Action) -> bool {
        if self.plain || self.markdown_style.is_none() {
            return false;
        }
        let action = action.as_any();
        let scan = self.scan_data();
        if let Some(kind) = action.downcast_ref::<super::TurnInto>() {
            let row = self.row_col(self.selected_range.start).0;
            return mdoc_editor_core::turn_into::block_kind_at(&self.content, scan.blocks(), row)
                == kind.0;
        }
        let open = if action.is::<Bold>() {
            "**"
        } else if action.is::<Italic>() {
            "*"
        } else if action.is::<Underline>() {
            "<u>"
        } else if action.is::<Strike>() {
            "~~"
        } else if action.is::<Code>() {
            "`"
        } else {
            return false;
        };
        // What a shortcut chose for what is typed next.
        let next = (self.typing_formats.as_ref())
            .filter(|next| next.at == (self.cursor_offset(), self.content_gen))
            .and_then(|next| next.formats.iter().find(|(o, ..)| o == open));
        next.map_or_else(
            || hidden::is_formatted(&self.content, scan.blocks(), &self.selected_range, open),
            |(_, _, on)| *on,
        )
    }

    pub(super) fn underline(&mut self, _: &Underline, _: &mut Window, cx: &mut Context<Self>) {
        // Markdown has no underline — the `<u>` tag, which both views honor.
        self.toggle_wrap_pair("<u>", "</u>", cx);
    }

    /// Tab: the next cell in a table, one level in for the selected items, or
    /// spaces at a caret in other text.
    pub(super) fn tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret_in_table() {
            match self.table_cell_nav(true).filter(|_| !self.read_only) {
                // The last cell: on into a new row.
                Some(offset) if offset == self.cursor_offset() => {
                    self.insert_table_row(true, cx);
                }
                Some(offset) => self.move_to(offset, cx),
                None => {}
            }
        } else if !self.shift_rows(false, cx) && self.selected_range.is_empty() {
            self.replace_text_in_range(None, &" ".repeat(TAB_INDENT), window, cx);
        }
    }

    /// The selected list items and quotes one level in; other text stays.
    pub(super) fn indent(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        self.shift_rows(false, cx);
    }

    /// ⇧Tab: the previous cell in a table, or the selected lines one level out.
    pub(super) fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        if self.caret_in_table() {
            if !self.read_only
                && let Some(offset) = self.table_cell_nav(false)
            {
                self.move_to(offset, cx);
            }
        } else {
            self.shift_rows(true, cx);
        }
    }

    /// Move the selected rows one level out, or in where they are items or
    /// quotes. Whether any moved.
    fn shift_rows(&mut self, out: bool, cx: &mut Context<Self>) -> bool {
        if self.read_only {
            return false;
        }
        let scan = self.scan_data();
        let blocks = scan.blocks();
        let first = self.row_col(self.selected_range.start).0;
        let (mut last, col) = self.row_col(self.selected_range.end);
        // A selection up to a line's start leaves that line alone.
        last -= usize::from(last > first && col == 0);
        let starts = self.line_starts();
        let edits: hidden::Edits = (first..=last)
            .filter(|row| !blocks.row_in_table(*row) && (first == last || !blocks.in_fence(*row)))
            .filter_map(|row| {
                let start = starts[row];
                if out {
                    let (range, _) = format::outdent(&self.content, start, TAB_INDENT)?;
                    return Some((range, String::new()));
                }
                match format::indent(&self.content, start, TAB_INDENT) {
                    _ if blocks.in_fence(row) => None,
                    format::IndentEdit::Item { range, text, .. } => Some((range, text)),
                    format::IndentEdit::Spaces(_) => None,
                }
            })
            .collect();
        if edits.is_empty() {
            return false;
        }
        // The selection goes with the rows, then with their numbers.
        let shifted = EditResult {
            edits: (edits.iter().cloned())
                .map(|(range, text)| Edit { range, text })
                .collect(),
            selection: remapped(&edits, self.selected_range.start)
                ..remapped(&edits, self.selected_range.end),
        };
        let reversed = self.selection_reversed;
        self.apply_counted(lists::counted(&self.content, shifted), cx);
        self.selection_reversed = reversed;
        true
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        // A copied FILE also carries its path as text; inserting that string
        // is never what a paste meant. Treat file and image clipboards as
        // not-ours: fall through so a host binding on the same keys
        // (mdoc's image/file paste) can run.
        let has_files = item.as_ref().is_some_and(|i| {
            i.entries()
                .iter()
                .any(|e| matches!(e, gpui::ClipboardEntry::ExternalPaths(_)))
        });
        match item.and_then(|i| i.text()).filter(|_| !has_files) {
            Some(text) if self.paste_link(&text, cx) => {}
            Some(text) => {
                let copied = cx.try_global::<CopiedMarkdown>();
                let copied = copied.filter(|copied| copied.seen == text && !self.plain);
                let text = copied.map_or(text, |copied| copied.markdown.clone());
                self.insert_pasted(text, window, cx)
            }
            None => cx.propagate(),
        }
    }

    /// Insert `text` at the caret as a paste would, without the clipboard:
    /// a host that already holds the text (mdoc's Paste text as new tab,
    /// issue #300) needn't wait for this editor to take focus.
    pub fn insert_pasted(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let target = PasteTarget {
            plain: self.plain,
            table_cell: !self.plain && self.caret_in_table(),
            markdown: self.markdown_style.is_some(),
        };
        let text = normalize_paste(text, target);
        self.replace_text_in_range(None, &text, window, cx);
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            self.copy_seen(self.copy_range(), cx);
        }
    }

    /// Copy what `range` shows. Its formats stay in this app, for a paste here:
    /// a link's address is nothing the reader saw go.
    pub(super) fn copy_seen(&self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let seen = self.visible_text(range.clone());
        let markdown = self.display_text(range.clone());
        self.write_clipboard(range, seen.clone(), false, cx);
        cx.set_global(CopiedMarkdown { seen, markdown });
    }

    /// Copy the selection's Markdown as written: marks, addresses and
    /// aliases (the context menu's "Copy as Markdown").
    pub(crate) fn copy_markdown(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            let range = self.widen_to_names(self.copy_range());
            let text = self.content[range.clone()].to_string();
            self.write_clipboard(range, text, true, cx);
        }
    }

    /// Write `text`, what `range` copies as, with the host's copy metadata:
    /// its copy check's for that range, when it set one, or the fixed metadata.
    fn write_clipboard(
        &self,
        range: std::ops::Range<usize>,
        text: String,
        written: bool,
        cx: &mut Context<Self>,
    ) {
        let metadata = match &self.copy_check {
            Some(check) => check(&self.content, range.clone(), written, cx).metadata,
            None => self.copy_metadata.clone(),
        };
        cx.write_to_clipboard(match metadata {
            Some(metadata) => ClipboardItem::new_string_with_metadata(text.clone(), metadata),
            None => ClipboardItem::new_string(text.clone()),
        });
        cx.emit(crate::EditorEvent::Copied { range, text });
    }

    /// The range a Copy of the selection takes; empty without a selection.
    pub fn copy_selection_range(&self) -> std::ops::Range<usize> {
        if self.selected_range.is_empty() {
            return self.selected_range.clone();
        }
        self.copy_range()
    }

    /// What a copy takes: the selection, with the first line's hidden prefix
    /// when it starts right after it and goes on past the line, so a whole
    /// list or section keeps its first mark as it keeps the others.
    pub(crate) fn copy_range(&self) -> std::ops::Range<usize> {
        let range = self.selected_range.clone();
        let (row, col) = self.row_col(range.start);
        if col > 0 && col == self.hidden_prefix(row) && range.end > self.line_end(row) {
            return range.start - col..range.end;
        }
        range
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            self.copy_seen(self.selected_range.clone(), cx);
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    pub(super) fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    // --- Undo / redo ---------------------------------------------------------

    /// Read-only stops typing alone: the host may still have changed the text.
    pub fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.history.undo(&self.content, self.selected_range.end) {
            self.travel_to(prev, cx);
        }
    }

    pub fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.history.redo(&self.content, self.selected_range.end) {
            self.travel_to(next, cx);
        }
    }

    /// Restore a state Undo or Redo handed back.
    fn travel_to(&mut self, s: Snapshot, cx: &mut Context<Self>) {
        let changed = self.content != s.content;
        self.restore(s);
        if changed {
            self.emit_changed(cx);
        } else {
            self.emit_transaction(cx);
        }
        cx.notify();
    }

    pub(super) fn restore(&mut self, s: Snapshot) {
        // A snapshot swaps the whole text, so diagnostics would keep offsets
        // into the text being replaced — after undoing a batch of replacements
        // they'd land inside multi-byte characters. Remap them through the one
        // region that differs (common prefix/suffix kept).
        let (edited, new_len) = changed_region(&self.content, &s.content);
        self.remap_diagnostics(&edited, new_len);
        self.content_gen += 1;
        self.content = s.content;
        let caret = s.caret.min(self.content.len());
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
    }

    /// Snapshot the pre-edit state for undo, coalescing a run of single-grapheme
    /// inserts (or a run of deletes) into one undo step so typing isn't undone
    /// one character at a time.
    pub(super) fn record_edit(&mut self, range: &Range<usize>, new_text: &str) {
        self.content_gen += 1;
        // The forward caret (selection end), so undoing a backspace lands the
        // caret after the restored text rather than inside it.
        self.history
            .record(&self.content, self.selected_range.end, range, new_text);
        // A keystroke is one typed grapheme (incl. typed over a selection — that's
        // an auto-pair "wrap") or a single-char backspace. Multi-char edits (paste,
        // table ops, …) are not, so auto-pairing skips them.
        self.last_edit_keystroke = (new_text != "\n" && new_text.graphemes(true).count() == 1)
            || (new_text.is_empty() && self.content[range.clone()].graphemes(true).count() == 1);
    }

    /// Make the current state an undo point and start a new branch.
    fn push_undo_point(&mut self) {
        self.history
            .push_undo_point(&self.content, self.selected_range.end);
    }

    fn begin_history(&mut self, coalesce: bool, edits: Vec<super::SourceEdit>) {
        self.history
            .begin(coalesce, edits, &self.content, self.selected_range.end);
    }

    /// Undo and Redo start here: no earlier text can come back.
    pub fn forget_history(&mut self) {
        self.history.reset();
        self.last_transaction = None;
    }

    pub fn history_id(&self) -> u64 {
        self.history.history_id()
    }
    /// The states Undo and Redo reach from here, for hosts that travel the
    /// history by counting presses.
    pub fn history_path(&self) -> mdoc_history::HistoryPath {
        self.history.path()
    }
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
    /// Undo for hosts acting from outside the editor (e.g. a side panel).
    pub fn undo_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undo(&Undo, window, cx);
    }
    pub fn redo_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.redo(&Redo, window, cx);
    }
    pub fn last_transaction(&self) -> Option<&std::sync::Arc<super::EditorTransaction>> {
        self.last_transaction.as_ref()
    }
    pub(super) fn emit_changed(&mut self, cx: &mut Context<Self>) {
        self.emit_transaction(cx);
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }
    fn emit_transaction(&mut self, cx: &mut Context<Self>) {
        if let Some(transaction) = self.history.take_transaction(self.content_gen) {
            let transaction = std::sync::Arc::new(transaction);
            self.last_transaction = Some(transaction.clone());
            cx.emit(EditorEvent::Transaction(transaction));
        }
    }

    // --- UTF-16 + grapheme boundaries (IME / cursor movement) ----------------

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = self.utf16_resume(offset, false);
        for ch in self.content[utf8..].chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        self.utf16_anchor.set((self.content_gen, utf8, utf16));
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let (mut utf8, mut utf16) = self.utf16_resume(offset, true);
        for ch in self.content[utf8..].chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        self.utf16_anchor.set((self.content_gen, utf8, utf16));
        utf16
    }

    /// Where a conversion can start: the saved anchor when it's from the
    /// current content generation and at/before the target (`by_utf8` picks
    /// which unit the target is in), else the document start. IME composition
    /// converts monotonically-close offsets many times per keystroke, so this
    /// turns O(document) scans into O(distance-from-anchor).
    fn utf16_resume(&self, target: usize, by_utf8: bool) -> (usize, usize) {
        let (generation, utf8, utf16) = self.utf16_anchor.get();
        let anchor_pos = if by_utf8 { utf8 } else { utf16 };
        if generation == self.content_gen && anchor_pos <= target && utf8 <= self.content.len() {
            (utf8, utf16)
        } else {
            (0, 0)
        }
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    pub(super) fn previous_boundary(&self, offset: usize) -> usize {
        text::previous_boundary(&self.content, offset)
    }

    pub(super) fn next_boundary(&self, offset: usize) -> usize {
        text::next_boundary(&self.content, offset)
    }
}

impl EntityInputHandler for EditorState {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // An edit never cuts a name: one it touches inside goes whole.
        let range = self.widen_to_names(range);
        // With a line break goes the item below it, or its place in a list.
        self.counts |= new_text.is_empty() && self.content[range.clone()].contains('\n');
        let edit = self.seen_edit(range, new_text);
        let on_name = self.typed_on_name(&edit);
        self.replace_exact(on_name.clone().unwrap_or_else(|| edit.clone()), cx);
        self.counts = false;
        if on_name.is_some() && edit.text.graphemes(true).count() == 1 {
            self.correcting_name();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // What a composition replaces goes first, its marks kept whole.
        let replaces = self.marked_range.is_none() && !range.is_empty();
        let range = if replaces {
            let edit = self.seen_edit(range, "");
            self.replace_exact(edit, cx);
            self.selected_range.clone()
        } else {
            range
        };
        // Composition updates retain the existing editor undo contract: only
        // the commit records a snapshot. Hosts still receive every exact change.
        // The state a composition starts from is an undo point too, so Undo
        // still reaches a host's step just before it (a decision).
        if self.marked_range.is_none() && !new_text.is_empty() && !replaces {
            self.push_undo_point();
        }
        self.content_gen += 1;
        self.history.advance(vec![super::SourceEdit {
            range: range.clone(),
            new_len: new_text.len(),
        }]);
        self.content =
            self.content[0..range.start].to_owned() + new_text + &self.content[range.end..];
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        // The selection inside a composition counts UTF-16 units from the
        // start of `new_text`, not of the document (Windows sends the IME
        // caret this way; AppKit's `setMarkedText` defines it so too). Read
        // against the document it landed mid-character once the composed
        // text was multi-byte, and the next edit's slice aborted the app on
        // the first Japanese keystroke.
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| {
                range.start + utf16_to_byte(new_text, r.start)
                    ..range.start + utf16_to_byte(new_text, r.end)
            })
            .unwrap_or_else(|| {
                let caret = range.start + new_text.len();
                caret..caret
            });
        self.remap_diagnostics(&range, new_text.len());
        self.reveal_caret = true;
        self.emit_changed(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let (row, col) = self.row_col(range.start);
        let lh = self.line_h(row);
        let line = self.wrapped.get(row)?;
        let map = self.bidi_map(row);
        // The caret's own position draws by its affinity.
        let upstream = range.start == self.cursor_offset() && self.caret_upstream();
        let p = caret_line_pos(line, map, self.display_col(row, col), lh, upstream)?;
        let top = bounds.top() + self.line_tops.get(row).copied().unwrap_or(px(0.)) + p.y;
        let x = bounds.left() + p.x + self.row_origin_x(row);
        // Span the whole range when it stays on one wrap row (the common IME
        // composition), so the candidate window anchors under the marked TEXT
        // rather than a zero-width bar at its start. Multi-row ranges keep the
        // start-anchored bar.
        let (erow, ecol) = self.row_col(range.end);
        let x2 = if erow == row && range.end > range.start {
            line_pos(line, map, self.display_col(row, ecol), lh)
                .filter(|e| e.y == p.y)
                .map(|e| bounds.left() + e.x + self.row_origin_x(row))
                .unwrap_or(x)
        } else {
            x
        };
        Some(Bounds::from_corners(
            point(x, top),
            point(x2.max(x), top + lh),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        if self.layout_is_stale() {
            return None;
        }
        Some(self.offset_to_utf16(self.index_for_mouse_position(point)))
    }
}

/// `utf16` code units into `text`, as a byte offset: clamped to
/// `text.len()`, and never inside a character.
fn utf16_to_byte(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= utf16 {
            return byte;
        }
        units += ch.len_utf16();
    }
    text.len()
}

/// The byte range of `old` that differs from `new` (after the longest common
/// prefix and suffix, both on char boundaries) and that region's length in
/// `new`, for remapping offsets through a whole-text swap.
fn changed_region(old: &str, new: &str) -> (Range<usize>, usize) {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !(old.is_char_boundary(pre) && new.is_char_boundary(pre)) {
        pre -= 1;
    }
    let max_suf = a.len().min(b.len()) - pre;
    let mut suf = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max_suf)
        .take_while(|(x, y)| x == y)
        .count();
    while !(old.is_char_boundary(a.len() - suf) && new.is_char_boundary(b.len() - suf)) {
        suf -= 1;
    }
    (pre..a.len() - suf, b.len() - suf - pre)
}

/// Where `offset` is after `edits`: at the end of one that it was in.
fn remapped(edits: &[(Range<usize>, String)], offset: usize) -> usize {
    let mut delta = 0isize;
    for (range, replacement) in edits {
        if offset < range.start {
            break;
        }
        if offset <= range.end {
            return (range.start as isize + delta) as usize + replacement.len();
        }
        delta += replacement.len() as isize - range.len() as isize;
    }
    (offset as isize + delta) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SelectAll;

    #[gpui::test]
    fn math_is_ordinary_text_for_deletion(cx: &mut gpui::TestAppContext) {
        // Mdoc has no math editor, so Backspace edits math character by
        // character instead of taking the formula or its block.
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |e, window, cx| {
            e.set_markdown_style(crate::markdown_syntax::search_style(), cx);
            e.set_text("a $x$ b", cx);
            e.set_cursor(5, cx);
            e.backspace(&Backspace, window, cx);
            assert_eq!(e.text(), "a $x b", "only the closing `$` is deleted");

            e.set_text("$$\nx\n$$\nafter", cx);
            e.set_cursor(e.text().find("after").unwrap(), cx);
            e.backspace(&Backspace, window, cx);
            assert_eq!(e.text(), "$$\nx\n$$after", "the block stays");
        });
    }

    #[gpui::test]
    fn read_only_blocks_typing_paste_and_cut_but_copies(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("Anna\n- [ ] task", cx);
            editor.set_read_only(true, cx);
            editor.replace_text_in_range(None, "x", window, cx);
            cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
            editor.paste(&Paste, window, cx);
            editor.select_all(&SelectAll, window, cx);
            editor.indent(&Indent, window, cx);
            assert_eq!(editor.text(), "Anna\n- [ ] task");
            editor.copy_markdown(window, cx);
            assert!(
                cx.read_from_clipboard()
                    .unwrap()
                    .text()
                    .unwrap()
                    .contains("Anna")
            );
            // The host still sets the text it shows.
            editor.set_text("Boris", cx);
            assert_eq!(editor.text(), "Boris");
        });
    }
    #[gpui::test]
    fn a_copy_check_marks_each_copy_by_the_range_it_takes(cx: &mut gpui::TestAppContext) {
        const TEXT: &str = "Anna Petrova agreed.";
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            // Over the fixed metadata: a range holding "Anna" is marked.
            editor.set_copy_metadata(Some("fixed".into()));
            editor.on_copy_check(|text, range, _, _| crate::CopyCheck {
                metadata: text[range].contains("Anna").then(|| "marked".into()),
                action: None,
            });
            type CopyFn = fn(&mut EditorState, &mut Window, &mut Context<EditorState>);
            let copies: [CopyFn; 3] = [
                |e, w, cx| e.copy(&Copy, w, cx),
                |e, w, cx| e.copy_markdown(w, cx),
                |e, w, cx| e.cut(&Cut, w, cx),
            ];
            for copy in copies {
                for (range, marked) in [(0..12, Some("marked")), (13..19, None)] {
                    editor.set_text(TEXT, cx);
                    editor.set_selection(range.clone(), cx);
                    copy(editor, window, cx);
                    let item = cx.read_from_clipboard().unwrap();
                    assert_eq!(item.text().as_deref(), Some(&TEXT[range]));
                    assert_eq!(item.metadata().map(String::as_str), marked);
                }
            }
        });
    }
    /// In a table as in a paragraph, a copy takes the name as drawn, Copy as
    /// Markdown the alias, and the host is told which.
    #[gpui::test]
    fn copy_as_markdown_keeps_aliases(cx: &mut gpui::TestAppContext) {
        const TEXT: &str = "PERSON_1 signed.\n\n| Who |\n| --- |\n| PERSON_1 |";
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text(TEXT, cx);
            let spans = (TEXT.match_indices("PERSON_1"))
                .map(|(at, alias)| crate::NameSpan {
                    range: at..at + alias.len(),
                    display: Some("Anna".into()),
                    markdown: Some("Anna".into()),
                })
                .collect();
            editor.set_name_spans(editor.revision(), spans, cx);
            editor.on_copy_check(|_, _, written, _| crate::CopyCheck {
                metadata: (!written).then(|| "drawn".into()),
                action: None,
            });
            for at in [0, TEXT.rfind("PERSON_1").unwrap()] {
                // Cut into the name: it goes whole.
                editor.set_selection(at..at + 3, cx);
                editor.copy(&Copy, window, cx);
                let item = cx.read_from_clipboard().unwrap();
                assert_eq!(item.text().as_deref(), Some("Anna"));
                assert_eq!(item.metadata().map(String::as_str), Some("drawn"));
                editor.copy_markdown(window, cx);
                let item = cx.read_from_clipboard().unwrap();
                assert_eq!(item.text().as_deref(), Some("PERSON_1"));
                assert_eq!(item.metadata(), None);
            }
        });
    }
    #[gpui::test]
    fn unicode_typing_selection_and_clipboard_keep_undo_groups(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("", cx);
            editor.replace_text_in_range(None, "я", window, cx);
            editor.replace_text_in_range(None, "👩‍💻", window, cx);
            assert_eq!(editor.selection(), editor.text().len()..editor.text().len());
            editor.undo(&Undo, window, cx);
            assert_eq!(editor.text(), "");
            editor.redo(&Redo, window, cx);
            assert_eq!(editor.text(), "я👩‍💻");

            editor.select_all(&SelectAll, window, cx);
            editor.copy_markdown(window, cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("я👩‍💻")
            );
            cx.write_to_clipboard(ClipboardItem::new_string("paste\n日本語".into()));
            editor.paste(&Paste, window, cx);
            assert_eq!(editor.text(), "paste\n日本語");
            editor.undo(&Undo, window, cx);
            assert_eq!(editor.text(), "я👩‍💻");
            // A structural edit after undo starts a new branch; redo cannot
            // resurrect the discarded paste.
            editor.replace_range(0..editor.text().len(), "branch", cx);
            editor.redo(&Redo, window, cx);
            assert_eq!(editor.text(), "branch");
        });
    }

    #[gpui::test]
    fn undo_reaches_the_step_before_a_composition(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("Anna", cx);
            // A host's step (a decision), then a dead-key composition.
            editor.replace_range(0..4, "PERSON_1", cx);
            let decided = editor.history_id();
            editor.set_cursor(editor.text().len(), cx);
            editor.replace_and_mark_text_in_range(None, "´", None, window, cx);
            editor.replace_text_in_range(None, "é", window, cx);
            assert_eq!(editor.text(), "PERSON_1é");
            let presses = editor.history_path().steps_to(decided).unwrap();
            assert!(presses < 0);
            for _ in 0..presses.unsigned_abs() {
                editor.undo(&Undo, window, cx);
            }
            assert_eq!(editor.history_id(), decided);
            assert_eq!(editor.text(), "PERSON_1");
            editor.undo(&Undo, window, cx);
            assert_eq!(editor.text(), "Anna");
        });
    }

    #[gpui::test]
    fn ime_ranges_follow_composition_and_source_revisions(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("a😀б", cx);
            let mut actual = None;
            assert_eq!(
                editor
                    .text_for_range(1..3, &mut actual, window, cx)
                    .as_deref(),
                Some("😀")
            );
            assert_eq!(actual, Some(1..3));
            editor.replace_and_mark_text_in_range(Some(1..3), "漢", None, window, cx);
            assert_eq!(editor.text(), "a漢б");
            assert_eq!(editor.marked_text_range(window, cx), Some(1..2));
            editor.replace_and_mark_text_in_range(None, "漢字", None, window, cx);
            assert_eq!(editor.text(), "a漢字б");
            assert_eq!(editor.marked_text_range(window, cx), Some(1..3));
            editor.replace_text_in_range(None, "日本", window, cx);
            assert_eq!(editor.text(), "a日本б");
            assert_eq!(editor.marked_text_range(window, cx), None);
            assert_eq!(
                editor.selected_text_range(false, window, cx).unwrap().range,
                3..3
            );

            // Conversion anchors must follow undo and programmatic loads,
            // rather than retaining offsets into an earlier source revision.
            editor.undo(&Undo, window, cx);
            assert_eq!(
                editor
                    .text_for_range(1..3, &mut actual, window, cx)
                    .as_deref(),
                Some("漢字")
            );
            editor.set_text("😀x", cx);
            assert_eq!(
                editor
                    .text_for_range(0..2, &mut actual, window, cx)
                    .as_deref(),
                Some("😀")
            );
            assert_eq!(actual, Some(0..2));
        });
    }

    #[gpui::test]
    fn copy_metadata_tags_every_copy_and_cut(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("Anna Petrova", cx);
            editor.select_all(&SelectAll, window, cx);
            editor.copy(&Copy, window, cx);
            assert_eq!(cx.read_from_clipboard().unwrap().metadata(), None);
            editor.set_copy_metadata(Some("tag".into()));
            type CopyFn = fn(&mut EditorState, &mut Window, &mut Context<EditorState>);
            let copies: [CopyFn; 3] = [
                |e, w, cx| e.copy(&Copy, w, cx),
                |e, w, cx| e.copy_markdown(w, cx),
                |e, w, cx| e.cut(&Cut, w, cx),
            ];
            for copy in copies {
                cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
                editor.select_all(&SelectAll, window, cx);
                copy(editor, window, cx);
                let item = cx.read_from_clipboard().unwrap();
                assert_eq!(item.text().as_deref(), Some("Anna Petrova"));
                assert_eq!(item.metadata().map(String::as_str), Some("tag"));
                editor.set_text("Anna Petrova", cx);
            }
            editor.set_copy_metadata(None);
            editor.select_all(&SelectAll, window, cx);
            editor.copy(&Copy, window, cx);
            assert_eq!(cx.read_from_clipboard().unwrap().metadata(), None);
        });
    }

    /// Japanese input after existing text: AppKit and Windows report the
    /// caret inside a composition in UTF-16 units of the composed text. Read
    /// against the document it landed inside か, and the next edit's slice
    /// aborted the app on the first keystroke.
    #[gpui::test]
    fn ime_composition_caret_counts_within_the_composed_text(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |editor, window, cx| {
            editor.set_text("abc", cx);
            editor.set_cursor(3, cx);
            // "ka" composes か with the caret after it: 1..1 of the composition.
            editor.replace_and_mark_text_in_range(None, "か", Some(1..1), window, cx);
            assert_eq!(editor.text(), "abcか");
            assert_eq!(editor.selection(), 6..6);
            editor.replace_and_mark_text_in_range(None, "かな", Some(2..2), window, cx);
            assert_eq!(editor.text(), "abcかな");
            assert_eq!(editor.selection(), 9..9);
            editor.replace_text_in_range(None, "仮名", window, cx);
            // Typing on after the commit edits at the caret.
            editor.replace_text_in_range(None, "!", window, cx);
            assert_eq!(editor.text(), "abc仮名!");
        });
    }

    // Input between a content change and the next paint: hit-testing reads
    // the layout the last paint left, which still describes the old text.

    /// Sixty short lines, so a press low in the note lands on a row that a
    /// shorter replacement no longer has.
    fn sixty_lines() -> String {
        (0..60).map(|i| format!("Line {i}\n")).collect()
    }

    fn paint(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    /// An editor showing `text`, painted once, and the window position of the
    /// painted text at `offset`.
    fn painted_at<'a>(
        cx: &'a mut gpui::TestAppContext,
        text: &str,
        offset: usize,
    ) -> (
        gpui::Entity<EditorState>,
        Point<Pixels>,
        &'a mut gpui::VisualTestContext,
    ) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |e, window, cx| {
            e.set_text(text, cx);
            e.set_cursor(offset, cx);
            e.focus(window, cx);
        });
        paint(cx);
        let caret = editor
            .read_with(cx, |e, _| e.caret_bounds())
            .expect("the caret was painted");
        let position = point(caret.left() + px(2.), caret.top() + caret.size.height / 2.);
        (editor, position, cx)
    }

    /// Runs `act` on the editor and delivers a left click at `position` in the
    /// same update, before anything can repaint.
    fn click_before_paint(
        editor: &gpui::Entity<EditorState>,
        position: Point<Pixels>,
        act: impl FnOnce(&mut EditorState, &mut Window, &mut Context<EditorState>),
        cx: &mut gpui::VisualTestContext,
    ) {
        cx.update(|window, cx| {
            editor.update(cx, |e, cx| act(e, window, cx));
            for event in [
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button: gpui::MouseButton::Left,
                    position,
                    modifiers: gpui::Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                }),
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                    button: gpui::MouseButton::Left,
                    position,
                    modifiers: gpui::Modifiers::none(),
                    click_count: 1,
                }),
            ] {
                window.dispatch_event(event, cx);
            }
        });
    }

    /// A host opening another note with `set_text` (from a link click, say)
    /// and a click arriving before the repaint: the click lands on a row the
    /// new note doesn't have. Once painted, the same click counts again.
    #[gpui::test]
    fn a_click_after_set_text_waits_for_the_new_layout(cx: &mut gpui::TestAppContext) {
        let text = sixty_lines();
        let (editor, position, cx) = painted_at(cx, &text, text.find("Line 40").unwrap());
        click_before_paint(&editor, position, |e, _, cx| e.set_text("a\nb", cx), cx);
        editor.update_in(cx, |e, window, cx| {
            assert!(e.selection().end <= e.text().len());
            e.replace_text_in_range(None, "!", window, cx);
        });
        assert!(editor.read_with(cx, |e, _| e.text().contains('!')));
        paint(cx);
        click_before_paint(&editor, position, |_, _, _| {}, cx);
        // Below the note: the start of its last row.
        let last_row = editor.read_with(cx, |e, _| e.text().rfind('\n').unwrap() + 1);
        assert_eq!(
            editor.read_with(cx, |e, _| e.selection()),
            last_row..last_row
        );
    }

    /// The editor's own edit path: an edit that keeps the line count but
    /// shortens every line, then a click where a long line's end was. The
    /// caret must not land past the new text.
    #[gpui::test]
    fn a_click_after_an_edit_shortens_lines_stays_in_the_text(cx: &mut gpui::TestAppContext) {
        let text: String = (0..30)
            .map(|i| format!("Line {i} with a long tail of words\n"))
            .collect();
        let (editor, position, cx) = painted_at(cx, &text, text.rfind("words").unwrap());
        click_before_paint(
            &editor,
            position,
            |e, window, cx| {
                let all = e.text().encode_utf16().count();
                e.replace_text_in_range(Some(0..all), &"x\n".repeat(30), window, cx);
            },
            cx,
        );
        editor.update_in(cx, |e, window, cx| {
            e.replace_text_in_range(None, "y", window, cx);
            assert_eq!(e.text(), "x\n".repeat(30) + "y");
        });
    }

    /// Down right after an edit removed every row below the caret: the
    /// painted rows below are gone.
    #[gpui::test]
    fn arrow_keys_after_an_edit_walk_the_new_text(cx: &mut gpui::TestAppContext) {
        let text = sixty_lines();
        let (editor, _, cx) = painted_at(cx, &text, 0);
        cx.update(|window, cx| {
            editor.update(cx, |e, cx| {
                let all = e.text().encode_utf16().count();
                e.replace_text_in_range(Some(0..all), "x", window, cx);
            });
            window.dispatch_action(Box::new(crate::Down), cx);
        });
        assert_eq!(editor.read_with(cx, |e, _| e.selection()), 1..1);
        cx.update(|window, cx| window.dispatch_action(Box::new(crate::Up), cx));
        assert_eq!(editor.read_with(cx, |e, _| e.selection()), 0..0);
    }

    /// The same in a table: Down from a body cell right after the note was
    /// replaced, before the table's painted rows are gone.
    #[gpui::test]
    fn arrow_keys_after_replacing_a_table_walk_the_new_text(cx: &mut gpui::TestAppContext) {
        let text = "| one | two |\n| --- | --- |\n| red | blue |\n| green | grey |\n";
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |e, window, cx| {
            e.set_markdown_style(crate::markdown_syntax::search_style(), cx);
            e.set_text(text, cx);
            e.set_cursor(text.find("red").unwrap(), cx);
            e.focus(window, cx);
        });
        paint(cx);
        cx.update(|window, cx| {
            editor.update(cx, |e, cx| {
                let all = e.text().encode_utf16().count();
                e.replace_text_in_range(Some(0..all), "x", window, cx);
            });
            window.dispatch_action(Box::new(crate::Down), cx);
        });
        assert_eq!(editor.read_with(cx, |e, _| e.selection()), 1..1);
    }
}
