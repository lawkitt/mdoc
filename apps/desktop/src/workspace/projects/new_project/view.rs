//! New Project's view: the sheet that asks for the name.

use crate::i18n::t;
use crate::ui;
use crate::workspace::Workspace;
use crate::workspace::projects::{
    CancelProjectName, ConfirmProjectName, block_window_commands, text,
};
use gpui::{AnyElement, Context, Focusable, Window, div, prelude::*, px};

impl Workspace {
    pub(in crate::workspace) fn new_project_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sheet = self.project_ui.new_project.as_ref()?;
        // The sheet keeps focus while it is the top dialog: a document that
        // finishes loading behind it must not take the keyboard.
        let field = sheet.input.read(cx).focus_handle(cx);
        if !self.keychain.explainer
            && !window.has_active_prompt()
            && !self
                .project_ui
                .new_project_group
                .contains_focused(window, cx)
        {
            window.focus(&field, cx);
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let named = !sheet.input.read(cx).value().trim().is_empty();
        Some(
            gpui::deferred(
                ui::sheet_scrim("new-project-overlay", theme, 64.)
                    .absolute()
                    .inset_0()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .child(
                        block_window_commands(ui::sheet_panel(
                            "new-project-sheet",
                            theme,
                            gpui::Role::Dialog,
                            t(text::NEW_PROJECT),
                            &self.project_ui.new_project_group,
                            None,
                        ))
                        .on_action(cx.listener(|this, _: &ConfirmProjectName, window, cx| {
                            this.confirm_new_project(window, cx);
                            cx.stop_propagation();
                        }))
                        .on_action(cx.listener(|this, _: &CancelProjectName, window, cx| {
                            this.cancel_new_project(window, cx);
                            cx.stop_propagation();
                        }))
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                            if e.keystroke.key == "escape" && !e.keystroke.modifiers.modified() {
                                this.cancel_new_project(window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .w(px(400.))
                        .max_w_full()
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(ui::card_title(t(text::NEW_PROJECT)))
                        .child(ui::card_text(t(text::NEW_PROJECT_NOTE), theme))
                        .child(
                            div()
                                .border_1()
                                .border_color(p.border)
                                .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                                .p_1()
                                .child(sheet.input.clone()),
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
                                        "new-project-cancel",
                                        t(crate::ui::text::CANCEL),
                                        theme,
                                        true,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "new-project-cancel".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_new_project(window, cx),
                                    )),
                                )
                                .child(
                                    ui::primary_button(
                                        "new-project-create",
                                        t(text::CREATE),
                                        theme,
                                        named,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "new-project-create".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.confirm_new_project(window, cx),
                                    )),
                                ),
                        ),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
