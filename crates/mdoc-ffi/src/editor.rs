//! The editing rules the apps' edit mode calls, from
//! `mdoc-editor-core`, the rules the desktop editor runs.
//!
//! Plain typing is applied natively; structural keys and buttons (Enter,
//! ⇧Enter, ⌫ and ⌦, formatting toggles, Tab, Turn into, task boxes, table
//! commands, paste) call these. Each call is stateless: it takes the text and
//! a selection and returns the edits and the selection after them. The app
//! applies them, and the document session records them for Undo.
//!
//! Every offset is a UTF-8 byte offset into the text, as in
//! [`crate::markdown`]. A selection's `end` is the caret; an offset past the
//! text or inside a character is pulled back to the character before it.
//! `rendered` is true in live preview (markers hidden) and false with Show
//! Markdown on, where nothing is hidden and tables are plain lines, as in
//! desktop's raw mode.

use std::ops::Range;

use mdoc_editor_core::cells::{self, CellMove};
use mdoc_editor_core::commands::{self, InlineFormat, TableCommand};
use mdoc_editor_core::reveal::visible_markers;
use mdoc_editor_core::toolbar;
use mdoc_editor_core::turn_into::TurnKind;
use mdoc_editor_core::{Edit, EditResult};
use mdoc_markdown::tables::Align;

use crate::markdown::{MarkdownAlign, MarkdownTableStyle};
use crate::text::{EditorEdit, TextRange};

/// What a command does: its edits (none for a caret move) and the selection
/// after them, in the offsets of the edited text.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EditorChange {
    pub edits: Vec<EditorEdit>,
    pub selection: TextRange,
}

/// An inline format the toolbar and ⌘B/⌘I toggle around the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EditorInlineFormat {
    Bold,
    Italic,
    Strikethrough,
    Code,
    Highlight,
    Underline,
}

/// A block kind "Turn into" converts between.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EditorBlockKind {
    Text,
    Heading1,
    Heading2,
    Heading3,
    BulletList,
    NumberedList,
    Todo,
    Quote,
    Callout,
    CodeBlock,
    MathBlock,
}

/// A command on the table holding the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EditorTableCommand {
    InsertRowAbove,
    InsertRowBelow,
    DeleteRow,
    DuplicateRow,
    InsertColumnLeft,
    InsertColumnRight,
    DeleteColumn,
    /// The caret's column's alignment.
    Align {
        align: MarkdownAlign,
    },
    /// The table's look, written as its `<!-- table:STYLE -->` marker.
    Style {
        style: MarkdownTableStyle,
    },
    DeleteTable,
}

/// `offset` in `text`, pulled back onto a character boundary.
fn offset(text: &str, offset: u64) -> usize {
    let mut i = usize::try_from(offset)
        .unwrap_or(usize::MAX)
        .min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn selection(text: &str, range: TextRange) -> Range<usize> {
    offset(text, range.start)..offset(text, range.end)
}

fn change(result: EditResult) -> EditorChange {
    EditorChange {
        edits: result
            .edits
            .iter()
            .map(|Edit { range, text }| EditorEdit {
                range: TextRange::of(range),
                text: text.clone(),
            })
            .collect(),
        selection: TextRange::of(&result.selection),
    }
}

impl From<EditorBlockKind> for TurnKind {
    fn from(kind: EditorBlockKind) -> Self {
        match kind {
            EditorBlockKind::Text => TurnKind::Text,
            EditorBlockKind::Heading1 => TurnKind::H1,
            EditorBlockKind::Heading2 => TurnKind::H2,
            EditorBlockKind::Heading3 => TurnKind::H3,
            EditorBlockKind::BulletList => TurnKind::Bullet,
            EditorBlockKind::NumberedList => TurnKind::Numbered,
            EditorBlockKind::Todo => TurnKind::Todo,
            EditorBlockKind::Quote => TurnKind::Quote,
            EditorBlockKind::Callout => TurnKind::Callout,
            EditorBlockKind::CodeBlock => TurnKind::Code,
            EditorBlockKind::MathBlock => TurnKind::Math,
        }
    }
}

impl From<TurnKind> for EditorBlockKind {
    fn from(kind: TurnKind) -> Self {
        match kind {
            TurnKind::Text => EditorBlockKind::Text,
            TurnKind::H1 => EditorBlockKind::Heading1,
            TurnKind::H2 => EditorBlockKind::Heading2,
            TurnKind::H3 => EditorBlockKind::Heading3,
            TurnKind::Bullet => EditorBlockKind::BulletList,
            TurnKind::Numbered => EditorBlockKind::NumberedList,
            TurnKind::Todo => EditorBlockKind::Todo,
            TurnKind::Quote => EditorBlockKind::Quote,
            TurnKind::Callout => EditorBlockKind::Callout,
            TurnKind::Code => EditorBlockKind::CodeBlock,
            TurnKind::Math => EditorBlockKind::MathBlock,
        }
    }
}

/// A name's words as they read on one line: no Markdown marks, and a line end
/// is a space. For showing only: the core knows a name by its own words.
#[uniffi::export]
pub fn name_on_one_line(words: String) -> String {
    mdoc_editor_core::hidden::on_one_line(&words)
}

/// Return: a new block. Lists, tasks, numbers and quotes
/// continue, and an empty item ends its list; in a rendered table it moves
/// to the cell below, and in the last row adds a row with the caret in the
/// same column, or, on a last row whose cells are all empty, removes it and
/// leaves the table (a table of only a header keeps it); in code
/// and math it types a newline.
#[uniffi::export]
pub fn editor_enter(text: String, selection: TextRange, rendered: bool) -> EditorChange {
    let sel = self::selection(&text, selection);
    change(commands::enter(&text, sel, rendered))
}

/// ⇧Return: a line break inside the block (a hard break, `<br>` in a table
/// cell, a newline in code); Return where a break can't go.
#[uniffi::export]
pub fn editor_shift_enter(text: String, selection: TextRange, rendered: bool) -> EditorChange {
    let sel = self::selection(&text, selection);
    change(commands::shift_enter(&text, sel, rendered))
}

/// ⌫: the selection, or before the caret — a rendered image's line, the
/// paragraph break at a paragraph's start, or one character (under the
/// phone's reveal rule the character before the caret always shows). Nil at
/// the start.
#[uniffi::export]
pub fn editor_backspace(
    text: String,
    selection: TextRange,
    rendered: bool,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::backspace(&text, sel, rendered).map(change)
}

/// ⌦: as [`editor_backspace`], forward. Nil at the end.
#[uniffi::export]
pub fn editor_delete_forward(
    text: String,
    selection: TextRange,
    rendered: bool,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::delete_forward(&text, sel, rendered).map(change)
}

/// Toggle `format` (the toolbar, ⌘B, ⌘I): inside a construct of that
/// format, the caret or a selection within it, its markers come off;
/// otherwise a selection is wrapped (the same text kept selected), a caret
/// in a word wraps the word, and a caret elsewhere gets an empty pair to
/// type into. Italic on a bold selection gives bold italic (`***x***`) and
/// back, as does Bold on an italic one. Nil on a blank
/// selection, and in code or math.
#[uniffi::export]
pub fn editor_toggle_format(
    text: String,
    selection: TextRange,
    format: EditorInlineFormat,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    let format = match format {
        EditorInlineFormat::Bold => InlineFormat::Bold,
        EditorInlineFormat::Italic => InlineFormat::Italic,
        EditorInlineFormat::Strikethrough => InlineFormat::Strikethrough,
        EditorInlineFormat::Code => InlineFormat::Code,
        EditorInlineFormat::Highlight => InlineFormat::Highlight,
        EditorInlineFormat::Underline => InlineFormat::Underline,
    };
    commands::toggle_format(&text, sel, format).map(change)
}

/// Indent: the caret's list or quote item one level deeper, else spaces
/// over the selection. Nil in a rendered table (Tab moves between cells).
#[uniffi::export]
pub fn editor_indent(text: String, selection: TextRange, rendered: bool) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::indent(&text, sel, rendered).map(change)
}

/// Outdent: the caret's line one level out. Nil without an indent, or in a
/// rendered table.
#[uniffi::export]
pub fn editor_outdent(text: String, selection: TextRange, rendered: bool) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::outdent(&text, sel, rendered).map(change)
}

/// Turn every block the selection touches into `kind`: blank
/// lines are skipped, and between new list or task items they go; a code
/// or math block or a callout wraps the selection in one. When every block
/// is `kind` already they all turn back into text. A selection keeps the
/// changed blocks selected. Nil when nothing changes.
#[uniffi::export]
pub fn editor_turn_into(
    text: String,
    selection: TextRange,
    kind: EditorBlockKind,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::turn_into(&text, sel, kind.into()).map(change)
}

/// The caret's block kind, which the formatting keyboard shows selected.
#[uniffi::export]
pub fn editor_block_kind(text: String, selection: TextRange) -> EditorBlockKind {
    let sel = self::selection(&text, selection);
    commands::block_kind(&text, sel).into()
}

/// Check or uncheck the caret line's task box. Nil when the line is not a
/// task.
#[uniffi::export]
pub fn editor_toggle_task(text: String, selection: TextRange) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::toggle_task(&text, sel).map(change)
}

/// Run a table command on the table holding the caret. A new row takes the
/// caret into its cell in the caret's column, a new column into its cell in
/// the caret's row. Nil outside a table or where it does not
/// apply (deleting the header row or the last column).
#[uniffi::export]
pub fn editor_table_command(
    text: String,
    selection: TextRange,
    command: EditorTableCommand,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    let command = match command {
        EditorTableCommand::InsertRowAbove => TableCommand::InsertRowAbove,
        EditorTableCommand::InsertRowBelow => TableCommand::InsertRowBelow,
        EditorTableCommand::DeleteRow => TableCommand::DeleteRow,
        EditorTableCommand::DuplicateRow => TableCommand::DuplicateRow,
        EditorTableCommand::InsertColumnLeft => TableCommand::InsertColumnLeft,
        EditorTableCommand::InsertColumnRight => TableCommand::InsertColumnRight,
        EditorTableCommand::DeleteColumn => TableCommand::DeleteColumn,
        EditorTableCommand::Align { align } => TableCommand::Align(match align {
            MarkdownAlign::Left => Align::Left,
            MarkdownAlign::Center => Align::Center,
            MarkdownAlign::Right => Align::Right,
        }),
        EditorTableCommand::Style { style } => TableCommand::Style(match style {
            MarkdownTableStyle::Grid => None,
            MarkdownTableStyle::Striped => Some("striped".into()),
            MarkdownTableStyle::Header => Some("header".into()),
            MarkdownTableStyle::Minimal => Some("minimal".into()),
        }),
        EditorTableCommand::DeleteTable => TableCommand::DeleteTable,
    };
    commands::table_command(&text, sel, &command).map(change)
}

/// A caret move in a drawn table: Tab, ⇧Tab, the arrow keys and
/// the table controls' move keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EditorTableMove {
    /// The next cell; from the last cell, out below the table as Return
    /// leaves its last row.
    Next,
    /// The previous cell; the first cell stays.
    Previous,
    /// The cell above, or out above the table.
    Up,
    /// The cell below, or out below the table.
    Down,
    /// A character left, then the previous cell.
    Left,
    /// A character right, then the next cell.
    Right,
}

/// Tab, ⇧Tab, an arrow key or a table control's move key in a drawn table
/// (live preview): the caret to another cell, or a character over. Nil
/// outside a drawn table, where the key does what it does elsewhere.
#[uniffi::export]
pub fn editor_table_move(
    text: String,
    selection: TextRange,
    by: EditorTableMove,
    rendered: bool,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    let by = match by {
        EditorTableMove::Next => CellMove::Next,
        EditorTableMove::Previous => CellMove::Previous,
        EditorTableMove::Up => CellMove::Up,
        EditorTableMove::Down => CellMove::Down,
        EditorTableMove::Left => CellMove::Left,
        EditorTableMove::Right => CellMove::Right,
    };
    commands::table_move(&text, sel, by, rendered).map(change)
}

/// Typing `typed` over the selection in a drawn table's cell (live
/// preview), as that cell's own bytes: a line break becomes `<br>`, a pipe
/// is escaped (`\|`), and backslashes keep each pipe what it was. Nil
/// outside a drawn table, where typing is plain.
#[uniffi::export]
pub fn editor_type_in_table(
    text: String,
    selection: TextRange,
    typed: String,
    rendered: bool,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    commands::type_in_table(&text, sel, &typed, rendered).map(change)
}

/// The selection kept in one cell of a drawn table (live preview), its
/// caret's: never past the cell's pipes, between a backslash and what it
/// escapes, on the `| --- |` row or the style marker. Nil outside a drawn
/// table.
#[uniffi::export]
pub fn editor_table_selection(text: String, selection: TextRange) -> Option<TextRange> {
    let sel = self::selection(&text, selection);
    cells::keep_in_cell(&text, sel).map(|range| TextRange::of(&range))
}

/// The drawn table's cell holding the caret, for the table controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EditorTableCell {
    /// The grid row: 0 is the header, then the body rows.
    pub row: u32,
    pub column: u32,
    pub rows: u32,
    pub columns: u32,
    /// The caret's column's alignment.
    pub align: MarkdownAlign,
}

/// A link at the caret: an inline `[text](url)` or a bare URL.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EditorLink {
    /// The whole link.
    pub range: TextRange,
    pub text: String,
    pub url: String,
    /// An `http` or `https` URL, the only kind the app opens.
    pub web: bool,
}

/// What the editing toolbar and the formatting keyboard show for the
/// selection.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EditorCaretState {
    /// The inline formats the caret is inside (or the selection lies
    /// within): their buttons show on.
    pub formats: Vec<EditorInlineFormat>,
    /// Inline formats apply here: not in code or math.
    pub can_format: bool,
    /// The caret's block kind, selected in "Turn into".
    pub block: EditorBlockKind,
    /// The caret's line is a bulleted or numbered item, not a task.
    pub list: bool,
    /// The caret's line is a task: whether it is checked.
    pub task: Option<bool>,
    /// Indent nests the caret's list item under the item above it.
    pub can_indent: bool,
    /// The caret's line has an indent to take away.
    pub can_outdent: bool,
    /// The caret is in a table the view draws.
    pub in_table: bool,
    /// In live preview, the drawn table's cell holding the caret: the
    /// formatting keyboard shows the table controls.
    pub cell: Option<EditorTableCell>,
    /// The link holding or touching the caret, for its Open and Edit chip.
    pub link: Option<EditorLink>,
}

impl From<InlineFormat> for EditorInlineFormat {
    fn from(format: InlineFormat) -> Self {
        match format {
            InlineFormat::Bold => EditorInlineFormat::Bold,
            InlineFormat::Italic => EditorInlineFormat::Italic,
            InlineFormat::Strikethrough => EditorInlineFormat::Strikethrough,
            InlineFormat::Code => EditorInlineFormat::Code,
            InlineFormat::Highlight => EditorInlineFormat::Highlight,
            InlineFormat::Underline => EditorInlineFormat::Underline,
        }
    }
}

/// What the toolbar shows for `selection`: one call per caret move.
#[uniffi::export]
pub fn editor_caret_state(text: String, selection: TextRange, rendered: bool) -> EditorCaretState {
    let sel = self::selection(&text, selection);
    let state = toolbar::caret_state(&text, sel, rendered);
    EditorCaretState {
        formats: state.formats.into_iter().map(Into::into).collect(),
        can_format: state.can_format,
        block: state.block.into(),
        list: state.list,
        task: state.task,
        can_indent: state.can_indent,
        can_outdent: state.can_outdent,
        in_table: state.in_table,
        cell: state.cell.map(|cell| EditorTableCell {
            row: u32::try_from(cell.row).unwrap_or(u32::MAX),
            column: u32::try_from(cell.column).unwrap_or(u32::MAX),
            rows: u32::try_from(cell.rows).unwrap_or(u32::MAX),
            columns: u32::try_from(cell.columns).unwrap_or(u32::MAX),
            align: match cell.align {
                Align::Left => MarkdownAlign::Left,
                Align::Center => MarkdownAlign::Center,
                Align::Right => MarkdownAlign::Right,
            },
        }),
        link: state.link.map(|link| EditorLink {
            range: TextRange::of(&link.range),
            text: link.text,
            url: link.url,
            web: link.web,
        }),
    }
}

/// The toolbar's list button: every block the selection touches becomes a
/// bulleted item, the blank lines between them gone; when each is a
/// bulleted or numbered item already, they all turn back into text.
/// The changed blocks stay selected.
#[uniffi::export]
pub fn editor_toggle_list(text: String, selection: TextRange) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    toolbar::toggle_list(&text, sel).map(change)
}

/// The toolbar's task button: on one task line its box checks or unchecks;
/// otherwise every block the selection touches becomes a task, or, when
/// each is a task already, they all turn back into text.
#[uniffi::export]
pub fn editor_task_button(text: String, selection: TextRange) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    toolbar::task_button(&text, sel).map(change)
}

/// The link sheet's Done: `[link_text](url)` over the link at the caret or
/// over the selection, the caret after it. An empty URL takes the caret's
/// link away and keeps its text. Nil with no URL and no link.
#[uniffi::export]
pub fn editor_set_link(
    text: String,
    selection: TextRange,
    link_text: String,
    url: String,
) -> Option<EditorChange> {
    let sel = self::selection(&text, selection);
    toolbar::set_link(&text, sel, &link_text, &url).map(change)
}

/// The formatting keyboard's Rule: `---` as a block of its own after the
/// caret's line, the caret below it.
#[uniffi::export]
pub fn editor_insert_rule(text: String, selection: TextRange) -> EditorChange {
    let sel = self::selection(&text, selection);
    change(toolbar::insert_rule(&text, sel))
}

/// The formatting keyboard's Table: an empty two-column table (a header
/// row and a body row) after the caret's line, the caret in its first cell.
#[uniffi::export]
pub fn editor_insert_table(text: String, selection: TextRange) -> EditorChange {
    let sel = self::selection(&text, selection);
    change(toolbar::insert_table(&text, sel))
}

/// Paste `pasted` (plain text, or [`crate::markdown::pasted_markdown`]'s
/// result) over the selection, normalised as desktop does: line endings, a
/// rendered table cell's line breaks and pipes, `$$` fences.
#[uniffi::export]
pub fn editor_paste(
    text: String,
    selection: TextRange,
    pasted: String,
    rendered: bool,
) -> EditorChange {
    let sel = self::selection(&text, selection);
    change(commands::paste(&text, sel, pasted, rendered))
}

/// The marker ranges live preview shows for the selection under the phone's
/// reveal rule: the construct the caret touches shows its
/// markers, and the line prefix (`#`, `>`, a bullet) shows on the caret's
/// line; a selection shows every marker on its lines. Every other marker
/// span stays hidden.
#[uniffi::export]
pub fn editor_visible_markers(text: String, selection: TextRange) -> Vec<TextRange> {
    let sel = self::selection(&text, selection);
    visible_markers(&text, sel)
        .iter()
        .map(TextRange::of)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_session::{
        Category, DocumentOrigin, DocumentSession, MentionState, ReviewAction, ReviewSnapshot,
    };

    fn at(text: &str, needle: &str) -> TextRange {
        let start = text.find(needle).unwrap() as u64;
        TextRange {
            start,
            end: start + needle.len() as u64,
        }
    }

    /// A column added to or taken from a table leaves the other cells' names
    /// as they are: replaced mentions, not bare aliases, through Undo and
    /// Redo.
    #[test]
    fn column_commands_keep_the_tables_names() {
        use crate::editor::{EditorTableCommand, editor_table_command};
        let text = "| Who | For | When |\n| --- | --- | --- |\n| Ann Lee | Northwind Ltd | May |\n\nAnn Lee signed.\n";
        // Each replaced mention's text and its real name.
        let names = |snapshot: &ReviewSnapshot| -> Vec<(String, String)> {
            (snapshot.mentions.iter())
                .filter(|m| m.state == MentionState::Replaced)
                .map(|m| {
                    let range = m.range.start as usize..m.range.end as usize;
                    (snapshot.text[range].to_owned(), m.original.clone())
                })
                .collect()
        };
        let pair = |alias: &str, name: &str| (alias.to_owned(), name.to_owned());
        let (ann, org) = (pair("PERSON_1", "Ann Lee"), pair("ORG_2", "Northwind Ltd"));
        let all = [ann.clone(), org, ann.clone()];
        let folder = std::env::temp_dir().join(format!("mdoc-ffi-table-{}", std::process::id()));
        for (command, row, left) in [
            (
                EditorTableCommand::InsertColumnLeft,
                "| PERSON_1 |  | ORG_2 | May |",
                &all[..],
            ),
            (
                EditorTableCommand::InsertColumnRight,
                "| PERSON_1 | ORG_2 |  | May |",
                &all[..],
            ),
            (
                EditorTableCommand::DeleteColumn,
                "| PERSON_1 | May |",
                &[ann.clone(), ann.clone()][..],
            ),
        ] {
            let root = folder.join(format!("{command:?}")).display().to_string();
            let vault = crate::vault::Vault::open(root, vec![3; 32]).unwrap();
            let session = DocumentSession::new(vault);
            let origin = DocumentOrigin::Ordinary;
            (session.import_text_as(text.into(), "Deal".into(), origin)).unwrap();
            for (name, category) in [
                ("Ann Lee", Category::Person),
                ("Northwind Ltd", Category::Organization),
            ] {
                let (range, category) = (at(text, name), Some(category));
                (session.review(ReviewAction::Mark { range, category })).unwrap();
            }
            let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
            assert_eq!(names(&replaced), all);
            let caret = at(&replaced.text, "ORG_2");
            let change = editor_table_command(replaced.text.clone(), caret, command).unwrap();
            session
                .format_text(change.edits, replaced.text_revision)
                .unwrap();
            let edited = session.discover().unwrap();
            assert!(edited.text.contains(row), "{command:?}: {}", edited.text);
            assert_eq!(names(&edited), left, "{command:?}");
            let undone = session.review(ReviewAction::Undo).unwrap();
            assert_eq!(undone.text, replaced.text);
            assert_eq!(names(&undone), all, "{command:?} undone");
            let redone = session.review(ReviewAction::Redo).unwrap();
            assert_eq!(redone.text, edited.text);
            assert_eq!(names(&redone), left, "{command:?} redone");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn caret(offset: u64) -> TextRange {
        TextRange {
            start: offset,
            end: offset,
        }
    }

    fn range(start: u64, end: u64) -> TextRange {
        TextRange { start, end }
    }

    /// `text` with `change` applied, and the selection after it.
    fn applied(text: &str, change: &EditorChange) -> (String, TextRange) {
        let mut out = text.to_string();
        for edit in change.edits.iter().rev() {
            out.replace_range(
                edit.range.start as usize..edit.range.end as usize,
                &edit.text,
            );
        }
        (out, change.selection)
    }

    #[test]
    fn selections_outside_the_text_or_inside_a_character_are_pulled_back() {
        // "д" is two bytes: offset 1 falls inside it.
        assert_eq!(selection("дa", range(1, 99)), 0..3);
        let c = editor_enter("- a".into(), caret(u64::MAX), true);
        assert_eq!(applied("- a", &c).0, "- a\n- ");
    }
}
