//! The palette's actions: opening and closing it, its rows (the actions,
//! the page's, the headings, and what a query finds in the Vault), moving
//! the selection and running the chosen row.

use super::text;
use super::{Command, PALETTE, PageAction, Palette, Row};
use crate::commands::table;
use crate::ui::style;
use crate::ui::text_field::SearchInput;
use crate::ui::text_field::SearchInputEvent;
use crate::workspace::Workspace;
use crate::workspace::home;
use crate::workspace::object_menu::{MenuOf, ObjectMenu};
use gpui::Context;
use gpui::Focusable;
use gpui::Window;
use gpui::prelude::*;
use mdoc_store::document_id::VaultId;
use std::collections::HashMap;

impl Workspace {
    pub(in crate::workspace) fn open_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let input = cx.new(|cx| {
            SearchInput::new(cx)
                .with_theme(self.window.theme.clone())
                .with_key_context(PALETTE)
                .with_placeholder(text::SEARCH_OR_RUN)
        });
        let changes = cx.subscribe(&input, |this, _, _: &SearchInputEvent, cx| {
            if let Some(palette) = &mut this.palette.palette {
                palette.selected = 0;
                palette.scroll.set_offset(gpui::Point::default());
            }
            cx.notify();
        });
        self.close_pickers(window, cx);
        self.close_menus(window, cx);
        let return_focus = window.focused(cx);
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.palette.palette = Some(Palette {
            input,
            selected: 0,
            scroll: gpui::ScrollHandle::new(),
            return_focus,
            _changes: changes,
        });
        cx.notify();
    }

    pub(in crate::workspace) fn close_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(palette) = self.palette.palette.take() {
            match palette.return_focus {
                Some(focus) => window.focus(&focus, cx),
                None => self.focus_active(window, cx),
            }
        }
        cx.notify();
    }

    pub(super) fn palette_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let query = self
            .palette
            .palette
            .as_ref()
            .map(|p| p.input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let has_document = !self.showing_overview(cx) && !self.settings.read(cx).open;
        let mut rows = self.page_rows();
        rows.extend(vec![
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::NEW.label).into(),
                detail: None,
                command: Command::NewTab,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::OPEN.label).into(),
                detail: None,
                command: Command::OpenFiles,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(text::PASTE_TEXT).into(),
                detail: None,
                command: Command::PasteText,
            },
        ]);
        if self.outline_view(cx).is_some() {
            rows.push(Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::OUTLINE.label).into(),
                detail: None,
                command: Command::ToggleOutline,
            });
        }
        if has_document {
            rows.extend([
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::PSEUDONYMIZE.label).into(),
                    detail: None,
                    command: Command::Pseudonymize,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::COPY_FOR_AI.label).into(),
                    detail: None,
                    command: Command::CopyForAi,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::COPY_MARKDOWN.label).into(),
                    detail: None,
                    command: Command::CopyMarkdown,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::SAVE.label).into(),
                    detail: None,
                    command: Command::Save,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::EXPORT_MARKDOWN.label).into(),
                    detail: None,
                    command: Command::ExportMarkdown,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::SIDE_BY_SIDE.label).into(),
                    detail: None,
                    command: Command::BeforeAfter,
                },
                Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(text::WHAT_YOU_DID).into(),
                    detail: None,
                    command: Command::DecisionHistory,
                },
            ]);
            // Notes, and the reply a promoted document came from.
            let (names, notes, source) = self.active_view().map_or((false, false, false), |view| {
                let view = view.read(cx);
                (
                    view.can_show_replacements(),
                    view.can_copy_markdown() && view.notes_available(),
                    view.from_reply.as_ref().is_some_and(|from| !from.gone),
                )
            });
            if names {
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::GO_TO_NAMES.label).into(),
                    detail: None,
                    command: Command::GoToNames,
                });
            }
            if self.replies_view(cx).is_some() {
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::REPLIES.label).into(),
                    detail: None,
                    command: Command::Replies,
                });
            }
            if notes {
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::NOTES.label).into(),
                    detail: None,
                    command: Command::Notes,
                });
            }
            if source {
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::OPEN_SOURCE_REPLY.label).into(),
                    detail: None,
                    command: Command::SourceReply,
                });
            }
            // Format, once something is typed: the empty list stays short.
            if let Some(view) = self.active_view().filter(|_| !query.is_empty()) {
                let view = view.read(cx);
                let editor = view.editor.read(cx);
                if view.can_copy_markdown() && !editor.is_read_only() {
                    let formats = table::FORMAT.iter().copied().flatten();
                    let grid = table::TABLE.iter().copied().flatten();
                    let grid = grid.filter(|_| editor.can_edit_table());
                    let commands = formats.chain([&&table::INSERT_TABLE]).chain(grid);
                    rows.extend(commands.map(|command| {
                        Row {
                            section: text::FORMAT,
                            label: crate::i18n::t(command.label).into(),
                            detail: (editor.is_on(&*command.action()))
                                .then(|| crate::i18n::t(text::FORMAT_ON).into()),
                            command: Command::Format(command),
                        }
                    }));
                }
            }
            // The Original's ⋯ tools, where the document has an Original.
            let original = self.active_view().and_then(|view| {
                let view = view.read(cx);
                let pdf = view.preview.pdf().map(|pdf| pdf.read(cx));
                (pdf.is_some() || view.preview.source().is_some()).then(|| {
                    (
                        pdf.is_some_and(|pdf| pdf.has_outline()),
                        pdf.is_some_and(|pdf| pdf.has_dark_pages()),
                    )
                })
            });
            if let Some((outline, dark)) = original {
                use crate::document::OriginalTool;
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(table::COMPARE_ORIGINAL.label).into(),
                    detail: None,
                    command: Command::CompareOriginal,
                });
                for (tool, command) in [
                    (OriginalTool::Outline, &table::ORIGINAL_OUTLINE),
                    (OriginalTool::FitWidth, &table::ORIGINAL_FIT_WIDTH),
                    (OriginalTool::FitPage, &table::ORIGINAL_FIT_PAGE),
                    (OriginalTool::Paper, &table::ORIGINAL_PAPER),
                ] {
                    if (tool == OriginalTool::Outline && !outline)
                        || (tool == OriginalTool::Paper && !dark)
                    {
                        continue;
                    }
                    rows.push(Row {
                        section: text::ACTIONS,
                        label: crate::i18n::t(command.label).into(),
                        detail: None,
                        command: Command::Original(tool),
                    });
                }
            }
            let panel = self.active_view().is_some_and(|view| {
                let view = view.read(cx);
                view.replacements_open() && view.can_copy_markdown()
            });
            if panel {
                rows.extend([
                    Row {
                        section: text::ACTIONS,
                        label: crate::i18n::t(text::EXPAND_IDENTITIES).into(),
                        detail: None,
                        command: Command::ExpandIdentities,
                    },
                    Row {
                        section: text::ACTIONS,
                        label: crate::i18n::t(text::COLLAPSE_IDENTITIES).into(),
                        detail: None,
                        command: Command::CollapseIdentities,
                    },
                ]);
            }
            let converting = self.active_view().is_some_and(|view| {
                let import = &view.read(cx).import;
                import.busy() && !import.stopping()
            });
            if converting {
                rows.push(Row {
                    section: text::ACTIONS,
                    label: crate::i18n::t(text::CANCEL_CONVERSION).into(),
                    detail: None,
                    command: Command::CancelConversion,
                });
            }
            rows.extend([Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::CLOSE.label).into(),
                detail: None,
                command: Command::Close,
            }]);
        }
        rows.extend([
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::PASTE_AI_REPLY.label).into(),
                detail: None,
                command: Command::RestoreReply,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::PSEUDONYMIZE_CLIPBOARD.label).into(),
                detail: None,
                command: Command::PseudonymizeClipboard,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::OPEN_PROJECT.label).into(),
                detail: None,
                command: Command::OpenProject,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::NEW_PROJECT.label).into(),
                detail: None,
                command: Command::NewProject,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(style::theme_switch_label(self.window.theme_choice.next()))
                    .into(),
                detail: None,
                command: Command::Theme,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::TOGGLE_SIDEBAR.label).into(),
                detail: None,
                command: Command::ToggleSidebar,
            },
            Row {
                section: text::ACTIONS,
                label: crate::i18n::t(table::KEYBOARD_SHORTCUTS.label).into(),
                detail: None,
                command: Command::Shortcuts,
            },
            Row {
                section: text::GO_TO,
                label: crate::i18n::t(table::REVEAL_IN_LIBRARY.label).into(),
                detail: None,
                command: Command::RevealInLibrary,
            },
            Row {
                section: text::GO_TO,
                label: crate::i18n::t(table::HOME.label).into(),
                detail: None,
                command: Command::Home,
            },
            Row {
                section: text::GO_TO,
                label: crate::i18n::t(table::SETTINGS.label).into(),
                detail: None,
                command: Command::Settings,
            },
        ]);
        rows.extend(
            crate::settings::Category::ALL
                .into_iter()
                .map(|category| Row {
                    section: text::GO_TO,
                    label: text::settings_category(crate::i18n::t(category.label())),
                    detail: None,
                    command: Command::SettingsCategory(category),
                }),
        );
        if let Some(view) = self.outline_view(cx) {
            for heading in mdoc_editor::headings(view.read(cx).editor.read(cx).text()) {
                rows.push(Row {
                    section: text::GO_TO_HEADING,
                    label: heading.title,
                    detail: Some(text::heading_level(heading.level)),
                    command: Command::Heading(heading.offset),
                });
            }
        }
        if query.is_empty() {
            return rows;
        }
        self.add_menu_rows(&mut rows, cx);
        rows.retain(|row| {
            let label = row.label.to_lowercase();
            query.split_whitespace().all(|word| label.contains(word))
        });
        // What the query finds in the Vault comes first, then the actions:
        // but not before an action that alone starts with it.
        let mut found = self.vault_rows(&query);
        let starts = |row: &Row| {
            row.section != text::GO_TO_HEADING && row.label.to_lowercase().starts_with(&query)
        };
        if rows.iter().any(starts) && !found.iter().any(starts) {
            rows.sort_by_key(|row| !starts(row));
            std::mem::swap(&mut rows, &mut found);
        }
        found.extend(rows);
        found
    }

    /// What the document's ⋯ menu and the menu bar offer besides `rows`, for
    /// a search: the list without one stays short.
    fn add_menu_rows(&self, rows: &mut Vec<Row>, cx: &mut Context<Self>) {
        let mut add = |label: String, command: Command| {
            let same = |row: &Row| row.label == label && row.section != text::GO_TO_HEADING;
            if !rows.iter().any(same) {
                rows.push(Row {
                    section: text::ACTIONS,
                    label,
                    detail: None,
                    command,
                });
            }
        };
        let mut menu = vec![
            &table::RESTORE_CLIPBOARD,
            &table::FOCUS,
            &table::CHECK_FOR_UPDATES,
            &table::HELP,
        ];
        if let Some(view) = self.shown_view(cx) {
            let tab = self.tabs.active();
            let document = self.tab_document(tab, cx);
            let of = match &document {
                Some(document) => MenuOf::Document(document.clone()),
                None => MenuOf::Tab(tab),
            };
            let more = ObjectMenu {
                of,
                at: Default::default(),
                under_button: true,
                tab: Some(tab),
                single: false,
                button: None,
            };
            let mut items = self.document_menu_list(document.as_ref().ok_or(tab), &more, cx);
            // The one that asks where comes before those that move at once.
            items.sort_by_key(|item| item.id != "more-move");
            for item in items.into_iter().filter(|item| item.enabled) {
                let label = match &*item.id {
                    "more-move" => crate::i18n::t(table::MOVE_TO_PROJECT.label).into(),
                    _ => item.label.to_string(),
                };
                if let Some(icon) = item.icon {
                    add(label, Command::More(icon, item.run));
                }
            }
            menu.extend([
                &table::FIND,
                &table::FIND_AND_REPLACE,
                &table::SHOW_EDIT_VIEW,
                &table::SHOW_PSEUDONYMIZED_VIEW,
                &table::ZOOM_IN,
                &table::ZOOM_OUT,
                &table::ACTUAL_SIZE,
            ]);
            if self.can_move(tab, cx) {
                menu.push(&table::MOVE_TO_NEW_PROJECT);
            }
            let view = view.read(cx);
            if view.lifecycle.source_only() {
                menu.push(&table::CONVERT_TO_MARKDOWN);
            }
            if view.preview.pdf().is_some() || view.preview.source().is_some() {
                menu.push(&table::SHOW_ORIGINAL_VIEW);
            }
            if view.project.link().is_some() {
                menu.extend([
                    &table::ADD_DOCUMENT_TO_PROJECT,
                    &table::RENAME_PROJECT,
                    &table::PROJECT_CATEGORIES,
                    &table::EXPORT_PROJECT,
                    &table::DELETE_PROJECT,
                ]);
            }
        }
        for command in menu {
            add(crate::i18n::t(command.label).into(), Command::Menu(command));
        }
    }

    /// The palette's Documents and Projects for `query`: titles and Project
    /// names from the manifest.
    pub(super) fn vault_rows(&self, query: &str) -> Vec<Row> {
        let Some(vault) = self.vault.vault() else {
            return Vec::new();
        };
        let projects = vault.projects();
        let documents = vault.documents();
        let found = home::search(query, &projects, &documents);
        let names: HashMap<&str, &str> = (projects.iter())
            .map(|project| (project.id.as_str(), project.name.as_str()))
            .collect();
        let mut rows: Vec<Row> = (found.documents.iter())
            .filter_map(|summary| {
                let place = (summary.project.as_deref())
                    .and_then(|id| names.get(id).copied())
                    .unwrap_or(crate::i18n::t(text::UNFILED));
                Some(Row {
                    section: text::DOCUMENTS,
                    label: summary.title.clone(),
                    detail: Some(text::document_detail(
                        place,
                        crate::i18n::t(crate::workspace::sidebar::tree_ui::kind_label(summary)),
                    )),
                    command: Command::Document(VaultId::parse(&summary.id)?),
                })
            })
            .collect();
        rows.extend(found.projects.into_iter().map(|project| {
            let count = (documents.iter())
                .filter(|summary| summary.project.as_deref() == Some(project.id.as_str()))
                .count();
            Row {
                section: text::PROJECTS,
                label: project.name,
                detail: Some(text::documents(count)),
                command: Command::Project(project.id),
            }
        }));
        rows
    }

    pub(in crate::workspace) fn palette_step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let rows = self.palette_rows(cx);
        if let Some(palette) = &mut self.palette.palette
            && !rows.is_empty()
        {
            let selected =
                (palette.selected as isize + delta).rem_euclid(rows.len() as isize) as usize;
            palette.selected = selected;
            // The list's children are its rows and a label before each
            // section.
            let labels = 1
                + (rows[..=selected].windows(2))
                    .filter(|pair| pair[0].section != pair[1].section)
                    .count();
            palette.scroll.scroll_to_item(selected + labels);
            cx.notify();
        }
    }

    pub(in crate::workspace) fn palette_confirm(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.palette_rows(cx);
        let index = self.palette.palette.as_ref().map(|p| p.selected);
        let Some(row) = index.and_then(|i| rows.into_iter().nth(i)) else {
            return;
        };
        self.palette_run(row.command, window, cx);
    }

    /// Close the palette and run `command`.
    pub(super) fn palette_run(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        // Focus may have gone back to the sidebar, outside the handlers of the
        // document, whose own these are.
        if matches!(
            command,
            Command::Pseudonymize
                | Command::GoToNames
                | Command::CopyForAi
                | Command::CopyMarkdown
                | Command::Save
                | Command::ExportMarkdown
                | Command::BeforeAfter
                | Command::CompareOriginal
                | Command::Menu(_)
        ) && let Some(view) = self.shown_view(cx)
        {
            view.update(cx, |view, cx| view.focus_text(window, cx));
        }
        let dispatch =
            |window: &mut Window, cx: &mut Context<Self>, action: Box<dyn gpui::Action>| {
                window.dispatch_action(action, cx)
            };
        match command {
            Command::NewTab => dispatch(window, cx, table::NEW.action()),
            Command::OpenFiles => dispatch(window, cx, table::OPEN.action()),
            Command::PasteText => self.paste_as_new_tab(window, cx),
            Command::Pseudonymize => dispatch(window, cx, table::PSEUDONYMIZE.action()),
            // The menu handler stays disabled until the frame after the
            // palette closes. Open the same destination directly.
            Command::Replies => {
                if let Some(view) = self.replies_view(cx) {
                    view.update(cx, |view, cx| view.show_replies(window, cx));
                }
            }
            Command::GoToNames => dispatch(window, cx, table::GO_TO_NAMES.action()),
            Command::PseudonymizeClipboard => {
                dispatch(window, cx, table::PSEUDONYMIZE_CLIPBOARD.action())
            }
            Command::RestoreReply => dispatch(window, cx, table::PASTE_AI_REPLY.action()),
            Command::CopyForAi => dispatch(window, cx, table::COPY_FOR_AI.action()),
            Command::CopyMarkdown => dispatch(window, cx, table::COPY_MARKDOWN.action()),
            Command::Save => dispatch(window, cx, table::SAVE.action()),
            Command::ExportMarkdown => dispatch(window, cx, table::EXPORT_MARKDOWN.action()),
            Command::Close => dispatch(window, cx, table::CLOSE.action()),
            Command::BeforeAfter => dispatch(window, cx, table::SIDE_BY_SIDE.action()),
            Command::CompareOriginal => dispatch(window, cx, table::COMPARE_ORIGINAL.action()),
            // Straight to the document: focus may have gone back to the
            // sidebar, outside the view's action handlers.
            Command::DecisionHistory => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.open_decision_history(window, cx));
                }
            }
            Command::Notes => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.show_notes(window, cx));
                }
            }
            Command::More(_, run) => window.defer(cx, move |window, cx| run(window, cx)),
            Command::Menu(command) => dispatch(window, cx, command.action()),
            Command::Format(command) => {
                if let Some(view) = self.active_view() {
                    let editor = view.read(cx).editor.read(cx).focus_handle(cx);
                    window.focus(&editor, cx);
                    dispatch(window, cx, command.action());
                }
            }
            Command::SourceReply => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.open_source_reply(cx));
                }
            }
            Command::Original(tool) => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.original_tool(tool, window, cx));
                }
            }
            Command::CancelConversion => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| {
                        view.import.stop();
                        cx.notify();
                    });
                }
            }
            Command::ExpandIdentities | Command::CollapseIdentities => {
                let expand = matches!(command, Command::ExpandIdentities);
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| {
                        if view.replacements_open() {
                            view.set_all_identities_expanded(expand, cx)
                        }
                    });
                }
            }
            Command::ToggleOutline => self.toggle_outline(window, cx),
            Command::RevealInLibrary => dispatch(window, cx, table::REVEAL_IN_LIBRARY.action()),
            Command::ToggleSidebar => dispatch(window, cx, table::TOGGLE_SIDEBAR.action()),
            Command::OpenProject => dispatch(window, cx, table::OPEN_PROJECT.action()),
            Command::NewProject => dispatch(window, cx, table::NEW_PROJECT.action()),
            Command::Home => self.show_home(window, cx),
            // The palette opens Settings; only ⌘, and the menu also leave it.
            Command::Settings => self.show_settings(window, cx),
            Command::SettingsCategory(category) => {
                self.show_settings_category(category, window, cx)
            }
            Command::Shortcuts => dispatch(window, cx, table::KEYBOARD_SHORTCUTS.action()),
            Command::Theme => self.cycle_theme(window, cx),
            // The Markdown editor must be the pane shown: not Before/After,
            // nor Source in a narrow window.
            Command::Heading(offset) => self.go_to_heading(offset, window, cx),
            Command::Document(id) => self.open_vault_document(id, window, cx),
            Command::Project(id) => self.open_project(&id, window, cx),
            Command::Page(action) => self.run_page_action(action, window, cx),
        }
    }

    /// Headless renders: type `query` into the open palette.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn palette_query_for_render(
        &mut self,
        query: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(palette) = &self.palette.palette {
            (palette.input.clone()).update(cx, |input, cx| {
                input.set_value(query.into(), cx);
                input.move_to_end(cx);
            });
        }
        cx.notify();
    }

    /// The palette's rows for the page shown: its header and ⋯ actions.
    pub(super) fn page_rows(&self) -> Vec<Row> {
        let row = |label: &'static str, action| Row {
            section: text::PAGE,
            label: crate::i18n::t(label).into(),
            detail: None,
            command: Command::Page(action),
        };
        if self.reply_page.is_some() {
            return vec![
                row(text::COPY_REPLY, PageAction::CopyReply),
                row(text::PROMOTE_TO_DOCUMENT, PageAction::PromoteReply),
                row(text::DELETE_REPLY, PageAction::DeleteReply),
            ];
        }
        if self.project_ui.page.is_none() {
            return Vec::new();
        }
        vec![
            row(
                table::ADD_DOCUMENT_TO_PROJECT.label,
                PageAction::AddDocument,
            ),
            row(table::RENAME_PROJECT.label, PageAction::RenameProject),
            row(
                table::PROJECT_CATEGORIES.label,
                PageAction::ProjectCategories,
            ),
            row(table::EXPORT_PROJECT.label, PageAction::ExportProject),
            row(table::DELETE_PROJECT.label, PageAction::DeleteProject),
        ]
    }

    pub(in crate::workspace) fn run_page_action(
        &mut self,
        action: PageAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::workspace::projects::project_page::Place;
        // The menu bar reaches past the sheet, which is answered first.
        if self.scan_settings_open() {
            return;
        }
        let reply = self.reply_page.as_ref().map(|page| page.id().to_string());
        // The Project shown, else the active document's.
        let project = (self.project_ui.page.as_ref())
            .map(|page| page.id().to_string())
            .or_else(|| {
                let view = self.active_view().filter(|_| !self.showing_overview(cx))?;
                view.read(cx).project.link().map(|link| link.id.clone())
            });
        match (action, reply, project) {
            (PageAction::CopyReply, Some(_), _) => self.copy_saved_reply(cx),
            (PageAction::PromoteReply, Some(_), _) => self.promote_saved_reply(window, cx),
            (PageAction::DeleteReply, Some(id), _) => self.confirm_delete_reply(&id, window, cx),
            (PageAction::AddDocument, _, Some(id)) => self.add_document_to_project(id, window, cx),
            (PageAction::RenameProject, _, Some(id)) => {
                self.show_project_page(&id, Place::Rename, window, cx)
            }
            (PageAction::ProjectCategories, _, Some(id)) => {
                self.show_project_page(&id, Place::ScanSettings, window, cx)
            }
            (PageAction::ExportProject, _, Some(id)) => self.export_project(id, window, cx),
            (PageAction::DeleteProject, _, Some(id)) => self.delete_project(id, window, cx),
            _ => {}
        }
    }
}
