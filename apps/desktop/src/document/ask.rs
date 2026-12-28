//! Explicit app choices in the document toolbar. Only the compact menu
//! also holds Copy for AI. The window carries out a choice and can ask
//! for a destination Project first on an Unfiled document.
use super::DocumentView;
use crate::commands::table;
use crate::i18n::t;
use crate::ui::MenuPanel;
use crate::ui::tokens;
use crate::{ui, workspace::TabEvent};
use gpui::{App, Context, Window, div, prelude::*, px};
use mdoc_store::settings::AskWith;
use std::{cell::Cell, rc::Rc};

/// The menu and the Unfiled card, while either shows.
pub(crate) struct AskHeader {
    pub(crate) open: bool,
    /// Ask on an Unfiled document: the card for this app shows.
    pub(crate) unfiled: Option<AskWith>,
    /// The shared Project, its id and name, which the card offers first
    /// (#1312).
    pub(crate) shared: Option<(String, String)>,
    /// The open menu or card holds focus, so Tab and Esc work in it.
    focus: gpui::FocusHandle,
    /// When Copy folds into the menu its focus follows it.
    copy_focus: gpui::FocusHandle,
    /// The menu button, which focus returns to.
    more_focus: gpui::FocusHandle,
    /// The button's bounds, so a press on it is left to its toggle.
    bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
}

impl AskHeader {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            unfiled: None,
            shared: None,
            focus: cx.focus_handle(),
            copy_focus: cx.focus_handle(),
            more_focus: cx.focus_handle().tab_stop(true),
            bounds: Default::default(),
        }
    }
}

impl DocumentView {
    /// The last choice while Ask shows: the preview on, a Vault document
    /// with Markdown.
    pub(crate) fn ask_shown(&self) -> Option<AskWith> {
        let ai = self.preferences.borrow().current.as_ref()?.ai_connector;
        let shown = ai.preview
            && self.session.document.vault.is_some()
            && self.can_copy_markdown()
            && !self.lifecycle.source_only();
        shown.then_some(ai.ask)
    }

    /// Copy follows the direct button, without saving an app choice.
    fn ask(&mut self, with: AskWith, window: &mut Window, cx: &mut Context<Self>) {
        self.close_ask(window, cx);
        if with == AskWith::CopyForAi {
            self.copy_for_ai(&crate::review::CopyForAi, window, cx);
        } else {
            cx.emit(TabEvent::Ask {
                with,
                move_to_new: false,
                into: None,
            });
        }
    }

    /// The window found the document Unfiled: the card offers to move it
    /// into the `shared` Project, when one is, or to a new Project and
    /// share that, for `with`'s app.
    pub(crate) fn offer_move(
        &mut self,
        with: AskWith,
        shared: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menus(window, cx);
        self.ask.unfiled = Some(with);
        self.ask.shared = shared;
        window.focus(&self.ask.focus, cx);
        cx.notify();
    }

    /// The Unfiled card's "Move to a new Project and share", or with
    /// `into`, its "Move to “X” and ask" into the shared Project.
    pub(crate) fn move_and_ask(
        &mut self,
        into: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(with) = self.ask.unfiled.take() else {
            return;
        };
        window.focus(&self.ask.more_focus, cx);
        cx.emit(TabEvent::Ask {
            with,
            move_to_new: into.is_none(),
            into,
        });
        cx.notify();
    }

    /// Every open menu of the document closes: one is open at a time. What
    /// opens next gives the keyboard back to the text, not to a menu's button.
    pub(crate) fn close_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from_header =
            self.ask.open || self.ask.unfiled.is_some() || self.comparing.open || self.history.open;
        if self.ask.open || self.ask.unfiled.is_some() {
            self.close_ask(window, cx);
        }
        if self.comparing.open {
            self.close_compare_menu(window, cx);
        }
        if self.history.open {
            self.close_decision_history(window, cx);
        }
        if from_header {
            self.focus_text(window, cx);
        }
        self.close_link(window, cx);
        self.close_review_menus(window, cx);
    }

    /// Close the menu or the card, focus back on the menu button.
    pub(crate) fn close_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask.open = false;
        self.ask.unfiled = None;
        window.focus(&self.ask.more_focus, cx);
        cx.notify();
    }

    /// Renders: the menu open, or the Unfiled card for `unfiled`'s app.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn show_ask(
        &mut self,
        unfiled: Option<AskWith>,
        shared: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask.open = unfiled.is_none();
        self.ask.unfiled = unfiled;
        self.ask.shared = shared;
        window.focus(&self.ask.focus, cx);
        cx.notify();
    }

    /// Only a saved app choice gets a tick. The first control keeps
    /// its width while showing the document's existing copy feedback.
    pub(super) fn outbound(
        &self,
        last: Option<AskWith>,
        compact: bool,
        first_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let copied = self.copy_feedback.is_some() && self.copied_for_ai;
        let control = |id: &'static str, enabled, success| {
            let button = ui::control(id, "", theme, enabled)
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .h(px(tokens::CONTROL_HEIGHT - 2.))
                .whitespace_nowrap()
                .font_weight(gpui::FontWeight::MEDIUM)
                .when(success, |v| v.min_w(px(first_width - 4.)));
            ui::copied_look(button, success, p.header_fg, theme)
        };
        let mut group = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .rounded(px(tokens::RADIUS_CONTROL))
            .border_1()
            .border_color(p.border);
        if compact {
            if self.ask.copy_focus.is_focused(window) {
                window.focus(&self.ask.more_focus, cx);
            }
        } else {
            let disabled = self.copy_disabled(cx);
            let label = t(table::COPY_FOR_AI.label);
            let tip = disabled.map_or_else(
                || crate::commands::shortcuts::tip(label, &crate::review::CopyForAi),
                |reason| format!("{label} · {reason}"),
            );
            let shown = t(ui::copy_label(copied, table::COPY_FOR_AI.label));
            let copy = control("header-copy", disabled.is_none(), copied)
                .track_focus(&self.ask.copy_focus.clone().tab_stop(disabled.is_none()))
                .aria_label(if disabled.is_some() {
                    tip.clone()
                } else {
                    shown.to_owned()
                })
                .tooltip(ui::style::tooltip(tip, theme))
                .when(!copied, |v| {
                    v.child(
                        gpui::svg()
                            .data(ui::Icon::Copy.data())
                            .size(px(tokens::ICON))
                            .text_color(p.header_fg),
                    )
                })
                .child(shown)
                .when(cfg!(test), |v| v.debug_selector(|| "primary-share".into()))
                // A click leaves the keyboard in the text.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .when(disabled.is_none(), |v| {
                    v.on_click(cx.listener(|this, _, window, cx| {
                        this.copy_for_ai(&crate::review::CopyForAi, window, cx)
                    }))
                });
            group = group.child(copy);
        }
        let Some(last) = last else { return group };
        let open = self.ask.open || self.ask.unfiled.is_some();
        let label = if compact { "Use with AI" } else { "Ask AI" };
        let success = compact && copied;
        let shown = t(ui::copy_label(success, label));
        let button = control("header-ask", true, success)
            .track_focus(&self.ask.more_focus)
            .aria_label(shown)
            .when(open, |v| v.bg(p.placeholder_bg))
            .child(shown)
            .when(!success, |v| {
                v.child(
                    gpui::svg()
                        .data(ui::Icon::ChevronDown.data())
                        .size(px(tokens::ICON_SMALL))
                        .text_color(p.header_muted),
                )
            })
            .when(cfg!(test), |v| v.debug_selector(|| "header-ask".into()))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.ask.open || this.ask.unfiled.is_some() {
                    this.close_ask(window, cx);
                } else {
                    this.close_menus(window, cx);
                    this.ask.open = true;
                    this.more_open = false;
                    window.focus(&this.ask.focus, cx);
                    cx.notify();
                }
            }));
        let bounds = self.ask.bounds.clone();
        let popup = if self.ask.unfiled.is_some() {
            Some(self.ask_unfiled_card(cx))
        } else if self.ask.open {
            Some(self.ask_menu(last, compact, cx))
        } else {
            None
        };
        group
            .when(!compact, |v| {
                v.child(
                    div()
                        .w(px(tokens::RULE))
                        .h(px(tokens::ICON))
                        .when(!open, |line| line.bg(p.border)),
                )
            })
            .child(
                div()
                    .relative()
                    .child(
                        gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                    .child(button)
                    .children(popup.map(|popup| div().absolute().top_0().right_0().child(popup))),
            )
    }

    /// A panel under the button that holds focus and closes on Esc or a
    /// press outside it.
    fn ask_panel(&self, id: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme.get();
        ui::panel(id, theme)
            .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
            .menu_focus(&self.ask.focus, "UiPanel UiMenu", cx, |this, window, cx| {
                this.close_ask(window, cx);
                cx.stop_propagation();
            })
            .mt(px(32.))
            .p_1()
            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
            .menu_dismiss(cx, |this, event, window, cx| {
                // A press on the menu button is its toggle's.
                if this.ask.bounds.get().contains(&event.position) {
                    return;
                }
                this.ask.open = false;
                this.ask.unfiled = None;
                let panel = this.ask.focus.clone();
                let button = this.ask.more_focus.clone();
                window.defer(cx, move |window, cx| {
                    if panel.contains_focused(window, cx) {
                        window.focus(&button, cx);
                    }
                });
                cx.notify();
            })
    }

    fn anchored(panel: gpui::Stateful<gpui::Div>, cx: &gpui::App) -> gpui::AnyElement {
        ui::popover(
            ui::Placement {
                corner: Some(gpui::Anchor::TopRight),
                position: None,
                margin: Some(px(8.)),
            },
            1,
            panel,
            cx,
        )
        .into_any_element()
    }

    /// Keep Copy out of the menu whenever it has its own button.
    fn ask_menu(&self, last: AskWith, compact: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let mut menu = self.ask_panel("ask-menu", cx);
        for with in crate::ai::ask::CHOICES {
            let id = match with {
                AskWith::Claude => "ask-claude",
                AskWith::ChatGpt => "ask-chatgpt",
                AskWith::CopyForAi => "ask-copy-for-ai",
            };
            let reason = if with == AskWith::CopyForAi {
                if !compact {
                    continue;
                }
                menu = menu.child(ui::menu_divider(theme));
                self.copy_disabled(cx)
            } else {
                None
            };
            menu = menu.child(
                ui::menu_row_because(
                    id,
                    crate::ai::ask::label(with),
                    (with != AskWith::CopyForAi).then_some(with == last),
                    theme,
                    reason.is_none(),
                    reason.map(Into::into),
                )
                .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if reason.is_none() {
                        this.ask(with, window, cx)
                    }
                })),
            );
        }
        Self::anchored(menu, cx)
    }

    /// Ask on an Unfiled document: move it into the shared Project, when
    /// one is, or to a new Project and share that, or not.
    fn ask_unfiled_card(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let with = self.ask.unfiled.unwrap_or_default();
        let title = crate::ai::ask::unfiled_title(with);
        let shared = self.ask.shared.clone();
        let text = match &shared {
            Some((_, name)) => crate::ai::ask::unfiled_shared_text(name),
            None => crate::i18n::t(crate::ai::ask::UNFILED_TEXT).to_string(),
        };
        let card = self
            .ask_panel("ask-unfiled", cx)
            .role(gpui::Role::Group)
            .aria_label(title.clone())
            .w(px(360.))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(ui::card_text(text, theme))
            .child(
                ui::card_actions()
                    .justify_end()
                    .child(
                        ui::action_control(
                            "ask-unfiled-cancel",
                            crate::i18n::t(crate::ui::text::CANCEL),
                            theme,
                            true,
                        )
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "ask-unfiled-cancel".into())
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.close_ask(window, cx))),
                    )
                    .child(
                        match &shared {
                            // The shared Project first; a new one second.
                            Some(_) => ui::action_control(
                                "ask-move-and-share",
                                crate::i18n::t(crate::ai::ask::MOVE_AND_SHARE),
                                theme,
                                true,
                            )
                            .rounded(px(crate::ui::tokens::RADIUS_CONTROL)),
                            None => ui::primary_button(
                                "ask-move-and-share",
                                crate::i18n::t(crate::ai::ask::MOVE_AND_SHARE),
                                theme,
                                true,
                            ),
                        }
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "ask-move-and-share".into())
                        })
                        .on_click(
                            cx.listener(|this, _, window, cx| this.move_and_ask(None, window, cx)),
                        ),
                    )
                    .children(shared.map(|(id, name)| {
                        ui::primary_button(
                            "ask-move-into-shared",
                            crate::ai::ask::move_into_and_ask(&name),
                            theme,
                            true,
                        )
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "ask-move-into-shared".into())
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.move_and_ask(Some(id.clone()), window, cx)
                            },
                        ))
                    })),
            );
        Self::anchored(card, cx)
    }
}
