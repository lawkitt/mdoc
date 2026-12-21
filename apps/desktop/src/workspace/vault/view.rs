//! The Vault's view: the Keychain explainer, before mdoc reads the key in a
//! way that may show the macOS password dialog, with its animated preview
//! of that dialog; the Projects key bar; and the recovery key's nudge, Home
//! panel and field.
use super::keychain_preview::preview;
use super::text;
use super::{OpenWithRecoveryKey, RECOVERY_FIELD};
use crate::i18n::t;
use crate::workspace::Workspace;
use crate::{
    ui,
    ui::style,
    workspace::{
        Close, Import, New, Open, OpenProject, RetryDocument, Settings, SwitchDocument,
        SwitchDocumentBack, ToggleSidebar,
    },
};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

impl Workspace {
    /// The explainer dialog, shown before an action reads the Vault key.
    pub(in crate::workspace) fn keychain_explainer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The welcome's first page is the Keychain step itself.
        if !self.keychain.explainer || self.welcome.is_some() {
            return None;
        }
        self.take_explainer_focus(window, cx);
        let height = window.viewport_size().height;
        let top = if height < px(600.) { 16. } else { 64. };
        let theme = self.window.theme.get();
        let palette = theme.pdf_style();
        let line = |text: &'static str| {
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(palette.header_muted)
                        .child("•"),
                )
                .child(div().min_w_0().child(text))
        };
        Some(
            gpui::deferred(
                ui::sheet_scrim("keychain-overlay", theme, top)
                    .absolute()
                    .inset_0()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .child(
                        ui::sheet_panel(
                            "keychain-explainer",
                            theme,
                            gpui::Role::Dialog,
                            t(text::EXPLAINER_TITLE),
                            &self.keychain.explainer_group,
                            None,
                        )
                        .w(px(crate::ui::tokens::CARD_WIDTH))
                        .max_w_full()
                        .max_h((height - px(top + 16.)).max(px(0.)))
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_3()
                        // A modal: window shortcuts (close tab, open, new
                        // tab…) stop here, so the waiting action finds the
                        // state it was asked for. Quit still works.
                        .on_action(|_: &Close, _, _| {})
                        .on_action(|_: &New, _, _| {})
                        .on_action(|_: &Open, _, _| {})
                        .on_action(|_: &Import, _, _| {})
                        .on_action(|_: &OpenProject, _, _| {})
                        .on_action(|_: &crate::workspace::NewProject, _, _| {})
                        .on_action(|_: &Settings, _, _| {})
                        .on_action(|_: &crate::commands::menus::About, _, _| {})
                        .on_action(|_: &crate::workspace::CheckForUpdates, _, _| {})
                        .on_action(|_: &SwitchDocument, _, _| {})
                        .on_action(|_: &SwitchDocumentBack, _, _| {})
                        .on_action(|_: &ToggleSidebar, _, _| {})
                        .on_action(|_: &RetryDocument, _, _| {})
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                            if e.keystroke.key == "escape" {
                                this.cancel_unlock(window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        // Keep both actions in view even when the explanation wraps.
                        .child(
                            div()
                                .id("keychain-instructions")
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(ui::card_title(t(text::EXPLAINER_TITLE)).flex_shrink_0())
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_BODY,
                                        ))
                                        .child(line(t(text::EXPLAINER_ENCRYPTED)))
                                        .child(line(t(text::EXPLAINER_PASSWORD)))
                                        .child(line(t(text::EXPLAINER_ALWAYS_ALLOW))),
                                )
                                // Below the text and captioned, so the drawing
                                // reads as what comes next, never as the system
                                // dialog itself.
                                .child(
                                    div()
                                        .id("keychain-preview-figure")
                                        .role(gpui::Role::Image)
                                        .aria_label(t(text::PREVIEW_LABEL))
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_2()
                                        .pt_2()
                                        .pb_4()
                                        .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                                        .bg(theme
                                            .palette()
                                            .over(theme.palette().floating, theme.palette().hover))
                                        .child(
                                            div()
                                                .text_size(crate::ui::tokens::text(
                                                    crate::ui::tokens::TEXT_SMALL,
                                                ))
                                                .text_color(palette.header_muted)
                                                .child(t(text::PREVIEW_CAPTION)),
                                        )
                                        .child(preview(theme, cx)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .flex_wrap()
                                .justify_end()
                                .gap_2()
                                .pt_1()
                                .child(
                                    ui::action_control(
                                        "keychain-not-now",
                                        t(crate::ui::text::NOT_NOW),
                                        theme,
                                        true,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "keychain-not-now".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_unlock(window, cx),
                                    )),
                                )
                                .child(
                                    ui::filled_button(
                                        "keychain-continue",
                                        t(text::CONTINUE),
                                        theme,
                                        true,
                                    )
                                    .whitespace_nowrap()
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "keychain-continue".into())
                                    })
                                    .track_focus(&self.keychain.explainer_focus)
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.continue_unlock(window, cx),
                                    )),
                                ),
                        ),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    /// A locked, declined or unavailable Vault: one line, with Unlock or
    /// Try again when the key can still open it.
    pub(in crate::workspace) fn project_key_bar(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (text, action) = self.vault_banner()?;
        let text = crate::i18n::translation(&text)
            .map(gpui::SharedString::from)
            .unwrap_or(text);
        let theme = self.window.theme.get();
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .child(div().flex_1().min_w_0().child(text))
                .children(action.map(|action| {
                    ui::control("unlock-vault", t(action), theme, true)
                        .when(cfg!(test), |v| v.debug_selector(|| "unlock-vault".into()))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.unlock_projects(window, cx)),
                        )
                }))
                .into_any_element(),
        )
    }

    /// Home's line while the documents are locked, with Unlock (#1357,
    /// decision 15).
    pub(in crate::workspace) fn locked_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Locked, or the Keychain said no: one line, and the key's button.
        let denied = self.vault.denied();
        if !self.vault_locked_line()
            && !(denied && self.vault_banner().is_some_and(|(_, b)| b.is_some()))
        {
            return None;
        }
        let theme = self.window.theme.get();
        let p = theme.palette();
        Some(
            div()
                .when(cfg!(test), |v| v.debug_selector(|| "home-locked".into()))
                .flex()
                .items_center()
                .gap_3()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
                .text_color(p.secondary)
                .child(
                    gpui::svg()
                        .data(include_bytes!("../../../resources/ui/lock.svg"))
                        .size(px(ui::tokens::ICON))
                        .flex_shrink_0()
                        .text_color(p.secondary),
                )
                .child(if denied {
                    t(text::NEEDS_KEYCHAIN)
                } else {
                    t(text::LOCKED)
                })
                .child(
                    ui::primary_button(
                        "unlock-vault",
                        if denied {
                            t(text::TRY_AGAIN)
                        } else {
                            t(text::UNLOCK)
                        },
                        theme,
                        true,
                    )
                    .h(px(ui::tokens::CONTROL_HEIGHT))
                    .flex()
                    .items_center()
                    .when(cfg!(test), |v| v.debug_selector(|| "unlock-vault".into()))
                    .on_click(cx.listener(|this, _, window, cx| this.unlock_projects(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// The nudge's card in the bell.
    pub(in crate::workspace) fn recovery_nudge_bar(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.recovery_nudge() {
            return None;
        }
        let theme = self.window.theme.get();
        Some(
            div()
                .id("recovery-nudge")
                .when(cfg!(test), |v| v.debug_selector(|| "recovery-nudge".into()))
                .flex()
                .flex_col()
                .gap_2()
                .px_2()
                .py_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .child(t(text::NUDGE))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(
                            ui::control("recovery-nudge-later", t(text::NOT_NOW), theme, true)
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "recovery-nudge-later".into())
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.dismiss_recovery_nudge(cx)),
                                ),
                        )
                        .child(
                            ui::control(
                                "recovery-nudge-show",
                                t(text::SHOW_RECOVERY_KEY),
                                theme,
                                true,
                            )
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "recovery-nudge-show".into())
                            })
                            .on_click(cx.listener(
                                |this, _, window, cx| this.show_recovery_key_from_nudge(window, cx),
                            )),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Home's drop zone while the Vault was sealed with another key: the
    /// recovery key field and Unlock Vault.
    pub(in crate::workspace) fn recovery_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let field = self.recovery.field.clone();
        div()
            .id("home-recovery")
            .when(cfg!(test), |v| v.debug_selector(|| "home-recovery".into()))
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .px_6()
            .pt_6()
            .pb_5()
            .rounded(px(crate::ui::tokens::RADIUS_CARD))
            .shadow(crate::ui::tokens::frame_shadow(theme))
            .bg(theme.palette().page)
            .child(
                div()
                    .max_w(px(460.))
                    .text_center()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(t(text::RECOVERY_DETAIL)),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(680.))
                    .flex_wrap()
                    .justify_center()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_grow(1.)
                            .flex_basis(px(300.))
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                            .border_1()
                            .border_color(theme.palette().hairline)
                            .font_family(style::markdown_style(theme).mono.family.clone())
                            .key_context(RECOVERY_FIELD)
                            .on_action(cx.listener(|this, _: &OpenWithRecoveryKey, window, cx| {
                                this.open_with_recovery_key(window, cx)
                            }))
                            .children(field),
                    )
                    .child(
                        ui::filled_button(
                            "home-recovery-open",
                            t(text::UNLOCK_VAULT),
                            theme,
                            !self.recovery.opening,
                        )
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "home-recovery-open".into())
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_with_recovery_key(window, cx)
                        })),
                    ),
            )
            .children(self.recovery.error.clone().map(|error| {
                let error = if error == text::WRONG_RECOVERY_KEY {
                    t(text::WRONG_RECOVERY_KEY).to_string()
                } else {
                    error
                };
                div()
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "home-recovery-error".into())
                    })
                    .max_w(px(460.))
                    .text_center()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(theme.palette().destructive)
                    .child(error)
            }))
            .into_any_element()
    }
}
