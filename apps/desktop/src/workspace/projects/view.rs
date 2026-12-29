//! Projects' view: the Open Project list.

use super::text;
use crate::i18n::{Language, localized, phrase, t};
use crate::workspace::Workspace;
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, div, prelude::*, px};
use std::collections::HashSet;

fn list_row_detail(names: usize, documents: usize, open: bool) -> String {
    if Language::active() == Language::default() {
        return text::list_row_detail(names, documents, open);
    }
    let mut parts = vec![
        phrase("{n} names", &[("n", &names)]),
        phrase("{n} documents", &[("n", &documents)]),
    ];
    if open {
        parts.push(t("open").into());
    }
    parts.join(" · ")
}

impl Workspace {
    /// File → Open Project…: every Project, pinned then most recent.
    pub(in crate::workspace) fn project_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.project_ui.list_open || self.keychain.explainer {
            return None;
        }
        let theme = self.window.theme.get();
        let palette = theme.pdf_style();
        let open: HashSet<String> = self
            .tabs
            .iter()
            .filter_map(|t| t.view()?.read(cx).project.link().map(|l| l.id.clone()))
            .collect();
        let rows: Vec<AnyElement> = self
            .projects
            .summaries()
            .into_iter()
            .map(|summary| {
                let open_id = summary.id.clone();
                let delete_id = summary.id.clone();
                let documents = self.project_document_count(&summary.id);
                let names = self.project_name_count(&summary.id);
                div()
                    .id(gpui::SharedString::from(format!(
                        "project-row-{}",
                        summary.id
                    )))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(crate::ui::tokens::RADIUS_ROW))
                    .hover(move |v| v.bg(palette.placeholder_bg))
                    .child(style::project_icon(theme))
                    .child(
                        crate::ui::focus_ring(
                            gpui::SharedString::from(format!("open-project-{}", summary.id)),
                            theme,
                        )
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "open-project-row".into())
                        })
                        // Enter or Space opens it, as a click does.
                        .key_context("UiControl")
                        .tab_index(0)
                        .tab_stop(true)
                        .role(gpui::Role::Button)
                        .aria_label(localized("Open {name}", &[("name", &summary.name)], || {
                            text::open_named(&summary.name)
                        }))
                        .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(summary.name.clone()))
                        .child(
                            div()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(palette.header_muted)
                                .child(list_row_detail(
                                    names,
                                    documents,
                                    open.contains(&summary.id),
                                )),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.open_project(&open_id, window, cx),
                        )),
                    )
                    .child(
                        ui::destructive(
                            ui::control(
                                gpui::SharedString::from(format!("delete-project-{}", summary.id)),
                                t(text::DELETE),
                                theme,
                                true,
                            ),
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.delete_from_project_list(&delete_id, window, cx)
                            },
                        )),
                    )
                    .into_any_element()
            })
            .collect();
        let locked = self.projects_locked();
        let panel = ui::panel("project-list", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "project-list".into()))
            .track_focus(&self.project_ui.project_list_focus)
            .key_context("UiPanel UiMenu")
            .on_action(cx.listener(|this, _: &ui::NextControl, window, cx| {
                ui::cycle(window, cx, Some(&this.project_ui.project_list_focus), false);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &ui::PreviousControl, window, cx| {
                ui::cycle(window, cx, Some(&this.project_ui.project_list_focus), true);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &ui::CloseMenu, window, cx| {
                this.close_project_list(window, cx);
                cx.stop_propagation();
            }))
            .w(px(420.))
            .max_h(px(480.))
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .on_mouse_down_out(
                cx.listener(|this, _, window, cx| this.project_list_clicked_out(window, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_2()
                    .pb_1()
                    .child(div().flex_1().child(t(text::OPEN_PROJECT)))
                    .child(
                        ui::control("close-project-list", "×", theme, true)
                            .aria_label(t(text::CLOSE_PROJECT_LIST))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_project_list(window, cx);
                            })),
                    ),
            )
            .when(rows.is_empty() && !locked, |v| {
                v.child(
                    div()
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "project-list-empty".into())
                        })
                        .px_2()
                        .py_2()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(palette.header_muted)
                        .child(t(text::NO_PROJECTS)),
                )
            })
            .children(rows)
            .when(locked, |v| {
                v.child(
                    div()
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "project-list-locked".into())
                        })
                        .px_2()
                        .py_2()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(palette.header_muted)
                        .child(t(text::LOCKED)),
                )
                .child(
                    ui::control("project-list-unlock", t(text::UNLOCK), theme, true)
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "project-list-unlock".into())
                        })
                        .on_click(
                            cx.listener(|this, _, window, cx| this.unlock_projects(window, cx)),
                        ),
                )
            });
        let placed = div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.))
            .child(panel);
        Some(gpui::deferred(placed).with_priority(2).into_any_element())
    }
}

/// Window commands wait until the sheet `panel` is answered.
pub(super) fn block_window_commands(panel: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    use crate::workspace as w;
    panel
        .on_action(|_: &w::Close, _, _| {})
        .on_action(|_: &w::New, _, _| {})
        .on_action(|_: &w::Open, _, _| {})
        .on_action(|_: &w::Import, _, _| {})
        .on_action(|_: &w::OpenProject, _, _| {})
        .on_action(|_: &w::NewProject, _, _| {})
        .on_action(|_: &w::Settings, _, _| {})
        .on_action(|_: &w::OpenPalette, _, _| {})
        .on_action(|_: &w::palette::shortcuts_ui::ShowShortcuts, _, _| {})
        .on_action(|_: &crate::commands::menus::About, _, _| {})
        .on_action(|_: &w::SwitchDocument, _, _| {})
        .on_action(|_: &w::SwitchDocumentBack, _, _| {})
        .on_action(|_: &w::ToggleSidebar, _, _| {})
        .on_action(|_: &w::RetryDocument, _, _| {})
        .on_action(|_: &w::home::ShowHome, _, _| {})
        .on_action(|_: &w::home::PasteAsNewTab, _, _| {})
        .on_action(|_: &w::PasteAiResponse, _, _| {})
        .on_action(|_: &w::PseudonymizeClipboard, _, _| {})
        .on_action(|_: &w::RestoreClipboard, _, _| {})
        .on_action(|_: &w::CheckForUpdates, _, _| {})
        .on_action(|_: &crate::review::PiiApplyAll, _, _| {})
}
