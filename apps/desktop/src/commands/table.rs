//! The command table: each command the menu bar, the palette, the ⋯ menu and
//! the shortcuts sheet offer, written once with its names and what it runs.
//!
//! A command's keys are its row in the shortcuts table, which names the
//! command instead of typing its name and action again; [`Command::key`]
//! reads them from there. Which commands a list offers, in what order and
//! when, stays with the list.

use crate::{
    commands::{menus, shortcuts, text},
    document,
    document::search_session as find,
    review,
    workspace::{self, palette::shortcuts_ui},
};
use gpui::{Action, OsAction, SharedString};
use mdoc_editor::{EditTable, TableAction, TurnInto, TurnKind};

/// What a command runs.
pub(crate) type Make = fn() -> Box<dyn Action>;

/// One command: its names in each list, and the action it runs.
#[derive(Clone, Copy)]
pub(crate) struct Command {
    /// Its name in the palette and the ⋯ menu, and in the sheet unless
    /// [`Self::sheet`] says otherwise.
    pub label: &'static str,
    /// Its name in the menu bar.
    pub menu: &'static str,
    /// Its name in the shortcuts sheet.
    pub sheet: &'static str,
    /// The action it runs.
    pub make: Make,
    /// The OS action its menu bar item stands for, so the item also reaches
    /// native panels.
    pub os: Option<OsAction>,
}

impl Command {
    /// A command named `label` in every list.
    const fn new(label: &'static str, make: Make) -> Self {
        Self {
            label,
            menu: label,
            sheet: label,
            make,
            os: None,
        }
    }
    const fn menu(self, menu: &'static str) -> Self {
        Self { menu, ..self }
    }
    const fn sheet(self, sheet: &'static str) -> Self {
        Self { sheet, ..self }
    }
    const fn os(self, os: OsAction) -> Self {
        Self {
            os: Some(os),
            ..self
        }
    }

    /// The action it runs, to dispatch.
    pub(crate) fn action(&self) -> Box<dyn Action> {
        (self.make)()
    }

    /// Its key on this platform, as the shortcuts table writes it.
    pub(crate) fn key(&self) -> Option<SharedString> {
        shortcuts::label(&*self.action()).map(Into::into)
    }
}

// ---- The application menu ---------------------------------------------------------

pub(crate) const ABOUT: Command = Command::new(text::ABOUT_MDOC, || Box::new(menus::About));
pub(crate) const CHECK_FOR_UPDATES: Command = Command::new(text::CHECK_FOR_UPDATES, || {
    Box::new(workspace::CheckForUpdates)
});
pub(crate) const SETTINGS: Command =
    Command::new(text::SETTINGS, || Box::new(workspace::Settings)).menu(text::SETTINGS_MENU);
pub(crate) const HIDE_MDOC: Command = Command::new(text::HIDE_MDOC, || Box::new(menus::HideApp));
pub(crate) const HIDE_OTHERS: Command =
    Command::new(text::HIDE_OTHERS, || Box::new(menus::HideOtherApps)).menu(text::HIDE_OTHERS_MENU);
pub(crate) const SHOW_ALL: Command = Command::new(text::SHOW_ALL, || Box::new(menus::ShowAllApps));
pub(crate) const QUIT: Command =
    Command::new(text::QUIT, || Box::new(workspace::Quit)).menu(text::QUIT_MENU);

// ---- File ------------------------------------------------------------------------

pub(crate) const NEW: Command = Command::new(text::NEW_DOCUMENT, || Box::new(workspace::New))
    .menu(text::NEW_MENU)
    .sheet(text::NEW_TAB);
pub(crate) const OPEN: Command =
    Command::new(text::OPEN_FILES, || Box::new(workspace::Open)).menu(text::OPEN_MENU);
pub(crate) const OPEN_PROJECT: Command =
    Command::new(text::OPEN_A_PROJECT, || Box::new(workspace::OpenProject))
        .menu(text::OPEN_PROJECT_MENU);
pub(crate) const CONVERT_TO_MARKDOWN: Command =
    Command::new(text::CONVERT_TO_MARKDOWN, || Box::new(workspace::Import));
pub(crate) const SAVE: Command = Command::new(text::SAVE, || Box::new(document::Save));
pub(crate) const EXPORT_MARKDOWN: Command =
    Command::new(text::EXPORT_MARKDOWN, || Box::new(document::ExportMarkdown));
pub(crate) const COPY_MARKDOWN: Command =
    Command::new(text::COPY_MARKDOWN, || Box::new(document::CopyMarkdown));
pub(crate) const COPY_FOR_AI: Command =
    Command::new(text::COPY_FOR_AI, || Box::new(review::CopyForAi));
pub(crate) const PASTE_AI_REPLY: Command = Command::new(text::PASTE_AI_REPLY, || {
    Box::new(workspace::PasteAiResponse)
})
.menu(text::PASTE_AI_REPLY_MENU);
pub(crate) const CLOSE: Command =
    Command::new(crate::ui::text::CLOSE, || Box::new(workspace::Close));

// ---- Project ---------------------------------------------------------------------

pub(crate) const NEW_PROJECT: Command =
    Command::new(text::NEW_PROJECT, || Box::new(workspace::NewProject));
pub(crate) const MOVE_TO_PROJECT: Command =
    Command::new(text::MOVE_TO_PROJECT, || Box::new(workspace::MoveToProject));
pub(crate) const MOVE_TO_NEW_PROJECT: Command = Command::new(text::MOVE_TO_NEW_PROJECT, || {
    Box::new(workspace::MoveToNewProject)
});
pub(crate) const ADD_DOCUMENT_TO_PROJECT: Command =
    Command::new(text::ADD_DOCUMENT_TO_PROJECT, || {
        Box::new(workspace::AddDocumentToProject)
    })
    .menu(text::ADD_DOCUMENT_MENU);
pub(crate) const RENAME_PROJECT: Command =
    Command::new(text::RENAME_PROJECT, || Box::new(workspace::RenameProject));
pub(crate) const PROJECT_CATEGORIES: Command = Command::new(text::PROJECT_CATEGORIES, || {
    Box::new(workspace::ProjectCategories)
})
.menu(text::PROJECT_CATEGORIES_MENU);
pub(crate) const EXPORT_PROJECT: Command =
    Command::new(text::EXPORT_PROJECT, || Box::new(workspace::ExportProject));
pub(crate) const DELETE_PROJECT: Command =
    Command::new(text::DELETE_PROJECT, || Box::new(workspace::DeleteProject));

// ---- Edit ------------------------------------------------------------------------

pub(crate) const UNDO: Command =
    Command::new(text::UNDO, || Box::new(mdoc_editor::Undo)).os(OsAction::Undo);
pub(crate) const REDO: Command =
    Command::new(text::REDO, || Box::new(mdoc_editor::Redo)).os(OsAction::Redo);
pub(crate) const CUT: Command =
    Command::new(text::CUT, || Box::new(mdoc_editor::Cut)).os(OsAction::Cut);
pub(crate) const COPY: Command =
    Command::new(text::COPY, || Box::new(mdoc_editor::Copy)).os(OsAction::Copy);
pub(crate) const PASTE: Command =
    Command::new(text::PASTE, || Box::new(mdoc_editor::Paste)).os(OsAction::Paste);
pub(crate) const SELECT_ALL: Command =
    Command::new(text::SELECT_ALL, || Box::new(mdoc_editor::SelectAll))
        .menu(text::SELECT_ALL_MENU)
        .os(OsAction::SelectAll);
pub(crate) const FIND: Command =
    Command::new(text::FIND, || Box::new(find::FindMarkdown)).menu(text::FIND_MENU);
pub(crate) const FIND_AND_REPLACE: Command = Command::new(text::FIND_AND_REPLACE, || {
    Box::new(find::FindReplaceMarkdown)
})
.menu(text::FIND_AND_REPLACE_MENU);
pub(crate) const FIND_NEXT: Command =
    Command::new(text::FIND_NEXT, || Box::new(find::FindNextMarkdown)).menu(text::FIND_NEXT_MENU);
pub(crate) const FIND_PREVIOUS: Command =
    Command::new(text::FIND_PREVIOUS, || Box::new(find::FindPreviousMarkdown))
        .menu(text::FIND_PREVIOUS_MENU);
pub(crate) const PSEUDONYMIZE: Command =
    Command::new(text::PSEUDONYMIZE, || Box::new(review::Pseudonymize));
pub(crate) const PSEUDONYMIZE_CLIPBOARD: Command =
    Command::new(text::PSEUDONYMIZE_CLIPBOARD, || {
        Box::new(workspace::PseudonymizeClipboard)
    })
    .menu(text::PSEUDONYMIZE_CLIPBOARD_MENU);
pub(crate) const RESTORE_CLIPBOARD: Command = Command::new(text::RESTORE_CLIPBOARD, || {
    Box::new(workspace::RestoreClipboard)
})
.menu(text::RESTORE_CLIPBOARD_MENU);

// ---- Format ----------------------------------------------------------------------

pub(crate) const BOLD: Command = Command::new(text::BOLD, || Box::new(mdoc_editor::Bold));
pub(crate) const ITALIC: Command = Command::new(text::ITALIC, || Box::new(mdoc_editor::Italic));
pub(crate) const UNDERLINE: Command =
    Command::new(text::UNDERLINE, || Box::new(mdoc_editor::Underline));
pub(crate) const STRIKETHROUGH: Command =
    Command::new(text::STRIKETHROUGH, || Box::new(mdoc_editor::Strike));
pub(crate) const CODE: Command = Command::new(text::CODE, || Box::new(mdoc_editor::Code));
pub(crate) const LINK: Command = Command::new(text::LINK, || Box::new(document::EditLink));
pub(crate) const CLEAR_FORMATTING: Command = Command::new(text::CLEAR_FORMATTING, || {
    Box::new(mdoc_editor::ClearFormatting)
})
.menu(text::CLEAR_FORMATTING_MENU);
pub(crate) const DIVIDER: Command =
    Command::new(text::DIVIDER, || Box::new(mdoc_editor::InsertDivider));
pub(crate) const INSERT_TABLE: Command =
    Command::new(text::INSERT_TABLE, || Box::new(mdoc_editor::InsertTable))
        .menu(text::INSERT_TABLE_MENU);
pub(crate) const INSERT_ROW_ABOVE: Command = Command::new(text::INSERT_ROW_ABOVE, || {
    Box::new(EditTable(TableAction::InsertRowAbove))
})
.menu(text::INSERT_ROW_ABOVE_MENU);
pub(crate) const INSERT_ROW_BELOW: Command = Command::new(text::INSERT_ROW_BELOW, || {
    Box::new(EditTable(TableAction::InsertRowBelow))
})
.menu(text::INSERT_ROW_BELOW_MENU);
pub(crate) const DUPLICATE_ROW: Command = Command::new(text::DUPLICATE_ROW, || {
    Box::new(EditTable(TableAction::DuplicateRow))
})
.menu(text::DUPLICATE_ROW_MENU);
pub(crate) const DELETE_ROW: Command = Command::new(text::DELETE_ROW, || {
    Box::new(EditTable(TableAction::DeleteRow))
})
.menu(text::DELETE_ROW_MENU);
pub(crate) const INSERT_COLUMN_LEFT: Command = Command::new(text::INSERT_COLUMN_LEFT, || {
    Box::new(EditTable(TableAction::InsertColumnLeft))
})
.menu(text::INSERT_COLUMN_LEFT_MENU);
pub(crate) const INSERT_COLUMN_RIGHT: Command = Command::new(text::INSERT_COLUMN_RIGHT, || {
    Box::new(EditTable(TableAction::InsertColumnRight))
})
.menu(text::INSERT_COLUMN_RIGHT_MENU);
pub(crate) const ALIGN_LEFT: Command = Command::new(text::ALIGN_LEFT, || {
    Box::new(EditTable(TableAction::AlignLeft))
})
.menu(text::ALIGN_LEFT_MENU);
pub(crate) const ALIGN_CENTER: Command = Command::new(text::ALIGN_CENTER, || {
    Box::new(EditTable(TableAction::AlignCenter))
})
.menu(text::ALIGN_CENTER_MENU);
pub(crate) const ALIGN_RIGHT: Command = Command::new(text::ALIGN_RIGHT, || {
    Box::new(EditTable(TableAction::AlignRight))
})
.menu(text::ALIGN_RIGHT_MENU);
pub(crate) const DELETE_COLUMN: Command = Command::new(text::DELETE_COLUMN, || {
    Box::new(EditTable(TableAction::DeleteColumn))
})
.menu(text::DELETE_COLUMN_MENU);
pub(crate) const COPY_TABLE: Command = Command::new(text::COPY_TABLE, || {
    Box::new(EditTable(TableAction::CopyTable))
})
.menu(text::COPY_TABLE_MENU);
pub(crate) const DELETE_TABLE: Command = Command::new(text::DELETE_TABLE, || {
    Box::new(EditTable(TableAction::DeleteTable))
})
.menu(text::DELETE_TABLE_MENU);
pub(crate) const BODY_TEXT: Command =
    Command::new(text::BODY_TEXT, || Box::new(TurnInto(TurnKind::Text)));
pub(crate) const HEADING_1: Command =
    Command::new(text::HEADING_1, || Box::new(TurnInto(TurnKind::H1)));
pub(crate) const HEADING_2: Command =
    Command::new(text::HEADING_2, || Box::new(TurnInto(TurnKind::H2)));
pub(crate) const HEADING_3: Command =
    Command::new(text::HEADING_3, || Box::new(TurnInto(TurnKind::H3)));
pub(crate) const BULLETED_LIST: Command =
    Command::new(text::BULLETED_LIST, || Box::new(TurnInto(TurnKind::Bullet)))
        .menu(text::BULLETED_LIST_MENU);
pub(crate) const NUMBERED_LIST: Command = Command::new(text::NUMBERED_LIST, || {
    Box::new(TurnInto(TurnKind::Numbered))
})
.menu(text::NUMBERED_LIST_MENU);
pub(crate) const CHECKLIST: Command =
    Command::new(text::CHECKLIST, || Box::new(TurnInto(TurnKind::Todo)));
pub(crate) const QUOTE: Command = Command::new(text::QUOTE, || Box::new(TurnInto(TurnKind::Quote)));
pub(crate) const CALLOUT: Command =
    Command::new(text::CALLOUT, || Box::new(TurnInto(TurnKind::Callout)));
pub(crate) const CODE_BLOCK: Command =
    Command::new(text::CODE_BLOCK, || Box::new(TurnInto(TurnKind::Code)))
        .menu(text::CODE_BLOCK_MENU);
pub(crate) const INDENT: Command = Command::new(text::INDENT, || Box::new(mdoc_editor::Indent));
pub(crate) const OUTDENT: Command = Command::new(text::OUTDENT, || Box::new(mdoc_editor::Outdent));

/// The Format menu, a list per group; the palette offers the same.
pub(crate) const FORMAT: [&[&Command]; 5] = [
    &[&BOLD, &ITALIC, &UNDERLINE, &STRIKETHROUGH, &CODE, &LINK],
    &[&BODY_TEXT, &HEADING_1, &HEADING_2, &HEADING_3],
    &[
        &BULLETED_LIST,
        &NUMBERED_LIST,
        &CHECKLIST,
        &QUOTE,
        &CALLOUT,
        &CODE_BLOCK,
        &DIVIDER,
    ],
    &[&INDENT, &OUTDENT],
    &[&CLEAR_FORMATTING],
];

/// Format › Table, under Insert Table; Search offers them in a table.
pub(crate) const TABLE: [&[&Command]; 4] = [
    &[
        &INSERT_ROW_ABOVE,
        &INSERT_ROW_BELOW,
        &DUPLICATE_ROW,
        &DELETE_ROW,
    ],
    &[&INSERT_COLUMN_LEFT, &INSERT_COLUMN_RIGHT, &DELETE_COLUMN],
    &[&ALIGN_LEFT, &ALIGN_CENTER, &ALIGN_RIGHT],
    &[&COPY_TABLE, &DELETE_TABLE],
];

// ---- View ------------------------------------------------------------------------

pub(crate) const HOME: Command = Command::new(text::HOME, || Box::new(workspace::ShowHome));
pub(crate) const COMMAND_PALETTE: Command =
    Command::new(text::COMMAND_PALETTE, || Box::new(workspace::OpenPalette))
        .menu(text::SEARCH_MENU);
pub(crate) const OUTLINE: Command =
    Command::new(text::OUTLINE, || Box::new(workspace::ToggleOutline));
pub(crate) const REVEAL_IN_LIBRARY: Command = Command::new(text::REVEAL_IN_LIBRARY, || {
    Box::new(workspace::RevealInLibrary)
});

pub(crate) const TOGGLE_SIDEBAR: Command =
    Command::new(text::TOGGLE_SIDEBAR, || Box::new(workspace::ToggleSidebar))
        .menu(text::TOGGLE_SIDEBAR_MENU);
/// Focus: the sidebar and the side panel step aside; again, they return.
pub(crate) const FOCUS: Command = Command::new(text::FOCUS, || Box::new(workspace::ToggleFocus));
pub(crate) const SHOW_EDIT_VIEW: Command =
    Command::new(text::EDIT, || Box::new(document::ShowEditView));
pub(crate) const SHOW_ORIGINAL_VIEW: Command =
    Command::new(text::ORIGINAL, || Box::new(document::ShowOriginalView));
pub(crate) const SHOW_PSEUDONYMIZED_VIEW: Command = Command::new(text::PSEUDONYMIZED, || {
    Box::new(document::ShowPseudonymizedView)
});
pub(crate) const COMPARE_ORIGINAL: Command = Command::new(text::COMPARE_ORIGINAL, || {
    Box::new(document::CompareOriginal)
});
pub(crate) const SIDE_BY_SIDE: Command =
    Command::new(text::SIDE_BY_SIDE, || Box::new(document::ToggleCompare));
pub(crate) const GO_TO_NAMES: Command =
    Command::new(text::GO_TO_NAMES, || Box::new(document::GoToNames)).menu(text::GO_TO_NAMES_MENU);
pub(crate) const REPLIES: Command = Command::new(text::REPLIES, || Box::new(document::ShowReplies));
pub(crate) const NOTES: Command = Command::new(text::NOTES, || Box::new(document::ShowNotes));
pub(crate) const OPEN_SOURCE_REPLY: Command = Command::new(text::OPEN_SOURCE_REPLY, || {
    Box::new(document::OpenSourceReply)
})
.menu(text::OPEN_SOURCE_REPLY_MENU);
pub(crate) const ORIGINAL_OUTLINE: Command = Command::new(text::ORIGINAL_OUTLINE, || {
    Box::new(document::OriginalOutline)
});
pub(crate) const ORIGINAL_FIT_WIDTH: Command = Command::new(text::ORIGINAL_FIT_WIDTH, || {
    Box::new(document::OriginalFitWidth)
});
pub(crate) const ORIGINAL_FIT_PAGE: Command = Command::new(text::ORIGINAL_FIT_PAGE, || {
    Box::new(document::OriginalFitPage)
});
pub(crate) const ORIGINAL_PAPER: Command =
    Command::new(text::ORIGINAL_PAPER, || Box::new(document::OriginalPaper));
pub(crate) const ZOOM_IN: Command =
    Command::new(text::ZOOM_IN, || Box::new(document::ZoomIn)).menu(text::ZOOM_IN_MENU);
pub(crate) const ZOOM_OUT: Command =
    Command::new(text::ZOOM_OUT, || Box::new(document::ZoomOut)).menu(text::ZOOM_OUT_MENU);
pub(crate) const ACTUAL_SIZE: Command =
    Command::new(text::ACTUAL_SIZE, || Box::new(document::ZoomReset)).menu(text::ACTUAL_SIZE_MENU);

// ---- Window and Help -------------------------------------------------------------

pub(crate) const MINIMIZE: Command =
    Command::new(text::MINIMIZE, || Box::new(menus::MinimizeWindow));
pub(crate) const ZOOM_WINDOW: Command = Command::new(text::ZOOM, || Box::new(menus::ZoomWindow));
pub(crate) const SWITCH_DOCUMENT: Command = Command::new(text::SWITCH_TO_A_RECENT_DOCUMENT, || {
    Box::new(workspace::SwitchDocument)
})
.menu(text::SWITCH_DOCUMENT_MENU);
pub(crate) const SWITCH_DOCUMENT_BACK: Command = Command::new(text::SWITCH_BACKWARDS, || {
    Box::new(workspace::SwitchDocumentBack)
})
.menu(text::SWITCH_DOCUMENT_BACK_MENU);
pub(crate) const HELP: Command = Command::new(text::MDOC_HELP, || Box::new(menus::OpenHelp));
pub(crate) const KEYBOARD_SHORTCUTS: Command = Command::new(text::KEYBOARD_SHORTCUTS, || {
    Box::new(shortcuts_ui::ShowShortcuts)
})
.menu(text::KEYBOARD_SHORTCUTS_MENU);
