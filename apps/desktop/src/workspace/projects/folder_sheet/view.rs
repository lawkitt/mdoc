//! The folder sheet's view: a modal dialog listing a dropped folder's
//! files as checkboxes, with Open as New Project (or Add to “X”), Open
//! files and Cancel.

use crate::i18n::{localized, t};
use crate::ui;
use crate::workspace::projects::text;
use crate::workspace::{
    Close, Import, New, Open, OpenPalette, OpenProject, PasteAiResponse, PseudonymizeClipboard,
    RetryDocument, Settings, SwitchDocument, SwitchDocumentBack, ToggleSidebar, Workspace,
    palette::shortcuts_ui::ShowShortcuts, projects::folder_sheet::CAP_NOTE,
};
use gpui::{AnyElement, ClickEvent, Context, Window, div, prelude::*, px};

impl Workspace {
    pub(in crate::workspace) fn folder_sheet_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sheet = self.project_ui.folder_sheets.sheet()?;
        let focus = self.project_ui.folder_sheet_focus.as_ref()?;
        // The sheet keeps focus while it is the top dialog: a document that
        // finishes loading behind it must not take the keyboard.
        if !self.keychain.explainer
            && !window.has_active_prompt()
            && !focus.group.contains_focused(window, cx)
            && let Some(row) = focus.rows.get(sheet.cursor())
            && !row.is_focused(window)
        {
            window.focus(row, cx);
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let hover = theme.palette().hover;
        let rows = sheet.rows().iter().enumerate().map(|(index, row)| {
            let status = row.status.label();
            let spoken = match &status {
                Some(status) => text::row_label(&row.name, status),
                None => row.name.clone(),
            };
            ui::focus_ring(("folder-row", index), theme)
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("folder-row-{index}"))
                })
                .role(gpui::Role::CheckBox)
                .aria_label(spoken)
                .aria_toggled(row.ticked.into())
                .track_focus(&focus.rows[index].clone().tab_stop(index == sheet.cursor()))
                .tab_index(0)
                // One Tab stop for the list: the cursor's row.
                .tab_stop(index == sheet.cursor())
                .flex()
                .items_center()
                .gap_2()
                .min_h(px(crate::ui::tokens::TOOL_HEIGHT))
                .px_2()
                .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(ui::checkbox(ui::Check::of(row.ticked), theme))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(row.name.clone()),
                )
                .children(status.map(|status| {
                    div()
                        .flex_shrink_0()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(status)
                }))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    // Space ticks through the sheet's own keys; Enter is
                    // the primary button.
                    if matches!(event, ClickEvent::Keyboard(_)) {
                        return;
                    }
                    this.toggle_folder_row(index, window, cx);
                }))
        });
        let ticked = sheet.ticked_count();
        let total = sheet.rows().len();
        let count = localized(
            "{ticked} of {total} selected",
            &[("ticked", &ticked), ("total", &total)],
            || text::selected(ticked, total),
        );
        let refused = sheet.refused();
        let note = if refused || sheet.over_cap() {
            text::with_cap_note(&count, t(CAP_NOTE))
        } else {
            count
        };
        let enabled = ticked > 0;
        let primary = sheet.primary_label();
        let list_height = (window.viewport_size().height - px(300.)).clamp(px(120.), px(360.));
        Some(
            gpui::deferred(
                ui::sheet_scrim("folder-sheet-overlay", theme, 64.)
                    .absolute()
                    .inset_0()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .child(
                        ui::sheet_panel(
                            "folder-sheet",
                            theme,
                            gpui::Role::Dialog,
                            localized(
                                "Open folder “{folder}”",
                                &[("folder", &sheet.name())],
                                || text::open_folder(sheet.name()),
                            ),
                            &focus.group,
                            Some("FolderSheet"),
                        )
                        // Window commands wait until the sheet is answered.
                        .on_action(|_: &Close, _, _| {})
                        .on_action(|_: &New, _, _| {})
                        .on_action(|_: &Open, _, _| {})
                        .on_action(|_: &Import, _, _| {})
                        .on_action(|_: &OpenProject, _, _| {})
                        .on_action(|_: &crate::workspace::NewProject, _, _| {})
                        .on_action(|_: &Settings, _, _| {})
                        .on_action(|_: &OpenPalette, _, _| {})
                        .on_action(|_: &ShowShortcuts, _, _| {})
                        .on_action(|_: &crate::commands::menus::About, _, _| {})
                        .on_action(|_: &SwitchDocument, _, _| {})
                        .on_action(|_: &SwitchDocumentBack, _, _| {})
                        .on_action(|_: &ToggleSidebar, _, _| {})
                        .on_action(|_: &RetryDocument, _, _| {})
                        .on_action(|_: &crate::workspace::home::ShowHome, _, _| {})
                        .on_action(|_: &crate::workspace::home::PasteAsNewTab, _, _| {})
                        .on_action(|_: &PasteAiResponse, _, _| {})
                        .on_action(|_: &PseudonymizeClipboard, _, _| {})
                        .on_action(|_: &crate::workspace::RestoreClipboard, _, _| {})
                        .on_action(|_: &crate::workspace::CheckForUpdates, _, _| {})
                        .on_action(|_: &crate::review::PiiApplyAll, _, _| {})
                        .on_key_down(cx.listener(Self::folder_sheet_key))
                        .w(px(480.))
                        .max_w_full()
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(ui::card_title(text::quoted_name(sheet.name())))
                        .children(sheet.skipped().map(|s| ui::card_text(s.to_string(), theme)))
                        .child(
                            div()
                                .id("folder-sheet-list")
                                .role(gpui::Role::List)
                                .aria_label(t(text::FILES))
                                .track_scroll(&focus.scroll)
                                .overflow_y_scroll()
                                .max_h(list_height)
                                .flex()
                                .flex_col()
                                .gap_px()
                                // Room for the focus ring's outside stroke.
                                .p_1()
                                .children(rows),
                        )
                        .child(
                            ui::live_text("folder-sheet-note", note.clone())
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "folder-sheet-note".into())
                                })
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .text_color(if refused {
                                    theme.palette().destructive
                                } else {
                                    p.header_muted
                                })
                                .child(note),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap_2()
                                .pt_1()
                                .child(
                                    ui::action_control(
                                        "folder-cancel",
                                        t(crate::ui::text::CANCEL),
                                        theme,
                                        true,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "folder-cancel".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_folder_sheet(window, cx),
                                    )),
                                )
                                .child(
                                    ui::action_control(
                                        "folder-open-files",
                                        t(text::OPEN_FILES),
                                        theme,
                                        enabled,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "folder-open-files".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.open_folder_files(window, cx),
                                    )),
                                )
                                .child(
                                    ui::primary_button("folder-primary", primary, theme, enabled)
                                        .when(cfg!(test), |v| {
                                            v.debug_selector(|| "folder-primary".into())
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.folder_primary(window, cx)
                                        })),
                                ),
                        ),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
